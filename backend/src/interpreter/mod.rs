// SPDX-License-Identifier: AGPL-3.0-or-later

//! LLM interpretation orchestrator supporting both Cloud OpenAI-compatible APIs (e.g.
//! OpenRouter with Free/Pro tier model routing) and optional local `llama-server` mode (FR-008).
//!
//! Architecture & safety invariants:
//! - **Zero Fallback Policy:** Never substitutes static, generic, or canned prose. If the
//!   configured LLM provider is unconfigured, offline, unreachable, or returns a non-2xx status
//!   (after an optional single retry onto `LLM_MODEL_FALLBACK` on `429`/`5xx`), returns
//!   [`InterpreterError::UpstreamUnavailable`] / [`InterpreterError::UpstreamHttpError`]
//!   (mapped to HTTP `503 Service Unavailable`).
//! - **Concurrency Control:** Guards upstream calls with a bounded `tokio::sync::Semaphore`
//!   (clamped `1..=2` in local GPU mode to protect VRAM, `1..=64` in cloud mode).
//! - **RAII Permit Safety:** Dropped/aborted SSE clients automatically release both the
//!   semaphore permit and active/queued atomic counters.
//! - **Secret Redaction:** `LlmConfig::fmt` and logs never emit `api_key`.

pub mod ask;
pub mod prompts;

use crate::astrology::NatalChart;
use crate::astrology::composite::CompositeChart;
use crate::astrology::progressions::ProgressedChart;
use crate::astrology::solar_return::SolarReturnChart;
use crate::astrology::synastry::SynastryChart;
use crate::astrology::transits::TransitChart;
use crate::interpreter::ask::PreparedAsk;
use crate::interpreter::prompts::{
    InterpretSection, ReadingOptions, SectionPrompt, build_all_section_prompts_with_options,
    build_composite_section_prompts, build_progression_section_prompts,
    build_section_prompt_with_options, build_solar_return_section_prompts,
    build_synastry_section_prompts, build_transit_section_prompts,
};
use axum::response::sse::Event;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio_stream::wrappers::ReceiverStream;
use tracing::{error, info, warn};

/// Maximum GPU concurrency permitted in local mode to protect the 16 GB GPU from VRAM OOM.
pub const MAX_ALLOWED_GPU_CONCURRENCY: usize = 2;
/// Maximum concurrent streams permitted in cloud API mode.
pub const MAX_ALLOWED_CLOUD_CONCURRENCY: usize = 64;
/// Default OpenAI-compatible cloud endpoint (OpenRouter).
pub const DEFAULT_OPENROUTER_API_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
/// Default low-cost fast model for Free-tier previews.
pub const DEFAULT_FREE_MODEL: &str = "deepseek/deepseek-v4.1-flash";
/// Default high-quality writer model for paid Pro-tier readings.
pub const DEFAULT_PRO_MODEL: &str = "anthropic/claude-haiku-5.5";

/// LLM backend mode: hosted OpenAI-compatible cloud API vs. local `llama-server`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProviderMode {
    #[default]
    Cloud,
    Local,
}

impl LlmProviderMode {
    /// Parse `LLM_PROVIDER` (`"cloud"` or `"local"`, case-insensitive).
    pub fn from_env_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cloud" => Ok(Self::Cloud),
            "local" => Ok(Self::Local),
            other => Err(format!(
                "invalid LLM_PROVIDER '{other}': expected 'cloud' or 'local'"
            )),
        }
    }

    /// Stable lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cloud => "cloud",
            Self::Local => "local",
        }
    }
}

/// Subscription tier controlling model routing between economical Free previews and Pro readings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiTier {
    Free,
    #[default]
    Pro,
}

/// Complete LLM client configuration supporting OpenRouter/cloud APIs and local `llama-server`.
#[derive(Clone)]
pub struct LlmConfig {
    pub provider_mode: LlmProviderMode,
    pub api_url: String,
    pub api_key: Option<String>,
    pub free_model: String,
    pub pro_model: String,
    pub fallback_model: Option<String>,
    pub max_concurrency: usize,
    pub site_url: Option<String>,
    pub app_name: Option<String>,
    pub send_cache_prompt: bool,
    pub disable_reasoning: bool,
}

impl std::fmt::Debug for LlmConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmConfig")
            .field("provider_mode", &self.provider_mode)
            .field("api_url", &self.api_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("free_model", &self.free_model)
            .field("pro_model", &self.pro_model)
            .field("fallback_model", &self.fallback_model)
            .field("max_concurrency", &self.max_concurrency)
            .field("site_url", &self.site_url)
            .field("app_name", &self.app_name)
            .field("send_cache_prompt", &self.send_cache_prompt)
            .field("disable_reasoning", &self.disable_reasoning)
            .finish()
    }
}

impl LlmConfig {
    /// Construct configuration for a local loopback `llama-server` instance.
    #[must_use]
    pub fn local(api_url: String, model_name: String, max_concurrency: usize) -> Self {
        Self {
            provider_mode: LlmProviderMode::Local,
            api_url,
            api_key: None,
            free_model: model_name.clone(),
            pro_model: model_name,
            fallback_model: None,
            max_concurrency,
            site_url: None,
            app_name: None,
            send_cache_prompt: true,
            disable_reasoning: false,
        }
    }

    /// Construct configuration for a hosted OpenAI-compatible cloud API (e.g. OpenRouter).
    #[must_use]
    pub fn cloud(
        api_url: String,
        api_key: Option<String>,
        free_model: String,
        pro_model: String,
        fallback_model: Option<String>,
        max_concurrency: usize,
    ) -> Self {
        Self {
            provider_mode: LlmProviderMode::Cloud,
            api_url,
            api_key,
            free_model,
            pro_model,
            fallback_model,
            max_concurrency,
            site_url: None,
            app_name: Some("Natalis".to_string()),
            send_cache_prompt: false,
            disable_reasoning: true,
        }
    }
}

/// Completed text of one streamed section passed to the optional reading cache collector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamedSection {
    pub index: u8,
    pub id: String,
    pub title: String,
    pub text: String,
}

/// Snapshot of current local GPU interpretation queue status (exposed via `/api/v1/health`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueSnapshot {
    pub max_concurrency: usize,
    pub active: usize,
    pub queued: usize,
}

/// Lifetime LLM upstream reliability counters since process boot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmTelemetrySnapshot {
    pub requests_ok: u64,
    pub upstream_429: u64,
    pub upstream_5xx: u64,
    pub fallback_retries: u64,
    pub network_errors: u64,
    pub last_error: Option<String>,
}

/// Live OpenRouter API key consumption & limit status from `GET /api/v1/key`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRouterKeyProbe {
    pub reachable: bool,
    pub http_status: Option<u16>,
    pub latency_ms: u64,
    pub label: Option<String>,
    pub usage_total_usd: Option<f64>,
    pub usage_daily_usd: Option<f64>,
    pub usage_weekly_usd: Option<f64>,
    pub usage_monthly_usd: Option<f64>,
    pub limit_usd: Option<f64>,
    pub limit_remaining_usd: Option<f64>,
    pub is_free_tier: Option<bool>,
    pub disabled: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenRouterKeyEnvelope {
    data: OpenRouterKeyData,
}

#[derive(Debug, Default, Deserialize)]
struct OpenRouterKeyData {
    label: Option<String>,
    limit: Option<f64>,
    limit_remaining: Option<f64>,
    usage: Option<f64>,
    usage_daily: Option<f64>,
    usage_weekly: Option<f64>,
    usage_monthly: Option<f64>,
    is_free_tier: Option<bool>,
    disabled: Option<bool>,
}

/// Errors returned before an SSE stream begins (always mapped to HTTP `503` — zero fallbacks).
#[derive(Debug, Error)]
pub enum InterpreterError {
    #[error("LLM provider is offline or unreachable at {endpoint}: {reason}")]
    UpstreamUnavailable { endpoint: String, reason: String },

    #[error("LLM provider returned HTTP {status} from {endpoint}: {body}")]
    UpstreamHttpError {
        endpoint: String,
        status: u16,
        body: String,
    },

    #[error("LLM concurrency semaphore closed")]
    SemaphoreClosed,
}

/// Thread-safe orchestrator managing cloud/local LLM streaming requests and concurrency.
#[derive(Clone)]
pub struct LlmInterpreter {
    provider_mode: LlmProviderMode,
    llm_api_url: String,
    api_key: Option<String>,
    free_model: String,
    pro_model: String,
    fallback_model: Option<String>,
    site_url: Option<String>,
    app_name: Option<String>,
    send_cache_prompt: bool,
    disable_reasoning: bool,
    http_client: reqwest::Client,
    semaphore: Arc<Semaphore>,
    max_concurrency: usize,
    active_streams: Arc<AtomicUsize>,
    queued_streams: Arc<AtomicUsize>,
    requests_ok: Arc<AtomicU64>,
    upstream_429: Arc<AtomicU64>,
    upstream_5xx: Arc<AtomicU64>,
    fallback_retries: Arc<AtomicU64>,
    network_errors: Arc<AtomicU64>,
    last_error: Arc<std::sync::Mutex<Option<String>>>,
}

impl LlmInterpreter {
    /// Construct a local loopback LLM interpreter bounded to `max_concurrency` (`1..=2`).
    #[must_use]
    pub fn new(
        llm_api_url: String,
        model_name: String,
        http_client: reqwest::Client,
        max_concurrency: usize,
    ) -> Self {
        Self::from_config(
            LlmConfig::local(llm_api_url, model_name, max_concurrency),
            http_client,
        )
    }

    /// Construct an LLM interpreter from an explicit [`LlmConfig`] (Cloud or Local mode).
    #[must_use]
    pub fn from_config(config: LlmConfig, http_client: reqwest::Client) -> Self {
        let cap = match config.provider_mode {
            LlmProviderMode::Local => MAX_ALLOWED_GPU_CONCURRENCY,
            LlmProviderMode::Cloud => MAX_ALLOWED_CLOUD_CONCURRENCY,
        };
        let clamped = config.max_concurrency.clamp(1, cap);
        Self {
            provider_mode: config.provider_mode,
            llm_api_url: config.api_url,
            api_key: config.api_key.filter(|k| !k.trim().is_empty()),
            free_model: config.free_model,
            pro_model: config.pro_model,
            fallback_model: config.fallback_model.filter(|m| !m.trim().is_empty()),
            site_url: config.site_url.filter(|u| !u.trim().is_empty()),
            app_name: config.app_name.filter(|n| !n.trim().is_empty()),
            send_cache_prompt: config.send_cache_prompt,
            disable_reasoning: config.disable_reasoning,
            http_client,
            semaphore: Arc::new(Semaphore::new(clamped)),
            max_concurrency: clamped,
            active_streams: Arc::new(AtomicUsize::new(0)),
            queued_streams: Arc::new(AtomicUsize::new(0)),
            requests_ok: Arc::new(AtomicU64::new(0)),
            upstream_429: Arc::new(AtomicU64::new(0)),
            upstream_5xx: Arc::new(AtomicU64::new(0)),
            fallback_retries: Arc::new(AtomicU64::new(0)),
            network_errors: Arc::new(AtomicU64::new(0)),
            last_error: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Return the active provider mode (`Cloud` or `Local`).
    #[must_use]
    pub const fn provider_mode(&self) -> LlmProviderMode {
        self.provider_mode
    }

    /// Return the model identifier routed for `tier`.
    #[must_use]
    pub fn model_for_tier(&self, tier: AiTier) -> &str {
        match tier {
            AiTier::Free => &self.free_model,
            AiTier::Pro => &self.pro_model,
        }
    }

    /// Return the optional fallback model used on transient upstream `429`/`5xx` failures.
    #[must_use]
    pub fn fallback_model(&self) -> Option<&str> {
        self.fallback_model.as_deref()
    }

    /// Return whether an API key is configured (without exposing the secret value).
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        self.api_key.is_some()
    }

    /// Return the configured OpenAI-compatible chat completions URL.
    #[must_use]
    pub fn api_url(&self) -> &str {
        &self.llm_api_url
    }

    /// Derive the local `llama-server` `/health` endpoint URL from `LLM_API_URL`.
    #[must_use]
    pub fn health_url(&self) -> String {
        derive_llm_health_url(&self.llm_api_url)
    }

    /// Return live concurrency and queue counters.
    #[must_use]
    pub fn queue_snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            max_concurrency: self.max_concurrency,
            active: self.active_streams.load(Ordering::Relaxed),
            queued: self.queued_streams.load(Ordering::Relaxed),
        }
    }

    /// Return lifetime LLM upstream reliability counters since boot.
    #[must_use]
    pub fn telemetry_snapshot(&self) -> LlmTelemetrySnapshot {
        let last_error = self.last_error.lock().ok().and_then(|g| g.clone());
        LlmTelemetrySnapshot {
            requests_ok: self.requests_ok.load(Ordering::Relaxed),
            upstream_429: self.upstream_429.load(Ordering::Relaxed),
            upstream_5xx: self.upstream_5xx.load(Ordering::Relaxed),
            fallback_retries: self.fallback_retries.load(Ordering::Relaxed),
            network_errors: self.network_errors.load(Ordering::Relaxed),
            last_error,
        }
    }

    fn record_last_error(&self, msg: String) {
        let clipped: String = msg
            .chars()
            .map(|c| {
                if c == '\n' || c == '\r' || c == '\t' {
                    ' '
                } else {
                    c
                }
            })
            .take(140)
            .collect();
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = Some(clipped);
        }
    }

    /// Return the OpenRouter `/api/v1/key` URL when running in cloud mode against OpenRouter.
    #[must_use]
    pub fn openrouter_key_url(&self) -> Option<String> {
        if self.provider_mode != LlmProviderMode::Cloud {
            return None;
        }
        if self
            .llm_api_url
            .to_ascii_lowercase()
            .contains("openrouter.ai")
        {
            Some("https://openrouter.ai/api/v1/key".to_string())
        } else {
            None
        }
    }

    /// Probe OpenRouter `GET /api/v1/key` to retrieve real USD usage and remaining key budget.
    /// Returns `None` when not configured for OpenRouter cloud mode.
    pub async fn probe_openrouter_key(&self) -> Option<OpenRouterKeyProbe> {
        let url = self.openrouter_key_url()?;
        let Some(ref key) = self.api_key else {
            return Some(OpenRouterKeyProbe {
                reachable: false,
                http_status: None,
                latency_ms: 0,
                label: None,
                usage_total_usd: None,
                usage_daily_usd: None,
                usage_weekly_usd: None,
                usage_monthly_usd: None,
                limit_usd: None,
                limit_remaining_usd: None,
                is_free_tier: None,
                disabled: None,
                error: Some("LLM_API_KEY not configured".to_string()),
            });
        };

        let started = Instant::now();
        let resp = self
            .http_client
            .get(&url)
            .bearer_auth(key)
            .timeout(Duration::from_secs(5))
            .send()
            .await;
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        let resp = match resp {
            Ok(r) => r,
            Err(err) => {
                return Some(OpenRouterKeyProbe {
                    reachable: false,
                    http_status: None,
                    latency_ms,
                    label: None,
                    usage_total_usd: None,
                    usage_daily_usd: None,
                    usage_weekly_usd: None,
                    usage_monthly_usd: None,
                    limit_usd: None,
                    limit_remaining_usd: None,
                    is_free_tier: None,
                    disabled: None,
                    error: Some(err.to_string()),
                });
            }
        };

        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            return Some(OpenRouterKeyProbe {
                reachable: false,
                http_status: Some(status),
                latency_ms,
                label: None,
                usage_total_usd: None,
                usage_daily_usd: None,
                usage_weekly_usd: None,
                usage_monthly_usd: None,
                limit_usd: None,
                limit_remaining_usd: None,
                is_free_tier: None,
                disabled: None,
                error: Some(format!("OpenRouter returned HTTP {status}")),
            });
        }

        match resp.json::<OpenRouterKeyEnvelope>().await {
            Ok(envelope) => {
                let d = envelope.data;
                Some(OpenRouterKeyProbe {
                    reachable: true,
                    http_status: Some(status),
                    latency_ms,
                    label: d.label,
                    usage_total_usd: d.usage,
                    usage_daily_usd: d.usage_daily,
                    usage_weekly_usd: d.usage_weekly,
                    usage_monthly_usd: d.usage_monthly,
                    limit_usd: d.limit,
                    limit_remaining_usd: d.limit_remaining,
                    is_free_tier: d.is_free_tier,
                    disabled: d.disabled,
                    error: None,
                })
            }
            Err(err) => Some(OpenRouterKeyProbe {
                reachable: false,
                http_status: Some(status),
                latency_ms,
                label: None,
                usage_total_usd: None,
                usage_daily_usd: None,
                usage_weekly_usd: None,
                usage_monthly_usd: None,
                limit_usd: None,
                limit_remaining_usd: None,
                is_free_tier: None,
                disabled: None,
                error: Some(format!("Failed to parse OpenRouter key payload: {err}")),
            }),
        }
    }

    /// Readiness check: validates cloud configuration (`LLM_API_URL` + `LLM_API_KEY`) without
    /// hitting a non-existent `/health` endpoint, or probes local `llama-server`'s `/health`.
    pub async fn probe_health(&self) -> Result<String, InterpreterError> {
        if self.provider_mode == LlmProviderMode::Cloud {
            if self.llm_api_url.trim().is_empty() {
                return Err(InterpreterError::UpstreamUnavailable {
                    endpoint: String::new(),
                    reason: "LLM_API_URL is not configured for cloud provider mode".to_string(),
                });
            }
            if self.api_key.is_none() {
                return Err(InterpreterError::UpstreamUnavailable {
                    endpoint: self.llm_api_url.clone(),
                    reason: "LLM_API_KEY is not configured for cloud provider mode".to_string(),
                });
            }
            return Ok(format!(
                "cloud ready (free={}, pro={})",
                self.free_model, self.pro_model
            ));
        }

        let url = self.health_url();
        let resp = self
            .http_client
            .get(&url)
            .timeout(Duration::from_millis(800))
            .send()
            .await
            .map_err(|e| InterpreterError::UpstreamUnavailable {
                endpoint: url.clone(),
                reason: e.to_string(),
            })?;

        if resp.status().is_success() {
            Ok(format!("reachable at {url}"))
        } else {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            Err(InterpreterError::UpstreamHttpError {
                endpoint: url,
                status,
                body,
            })
        }
    }

    /// Start the 4-section SSE interpretation stream for a natal `chart` with default options.
    pub async fn start_interpretation_stream(
        &self,
        chart: NatalChart,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_interpretation_stream_with_options(chart, ReadingOptions::default(), None)
            .await
    }

    /// Start a natal SSE interpretation stream honoring explicit `style`/`tone` options and
    /// optional single-section regeneration (`section_index: Some(1..=4)`), defaulting to Pro tier.
    pub async fn start_interpretation_stream_with_options(
        &self,
        chart: NatalChart,
        options: ReadingOptions,
        section_index: Option<u8>,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_interpretation_stream_for_tier(chart, options, section_index, AiTier::Pro)
            .await
    }

    /// Start a natal SSE interpretation stream routed to `tier`'s configured model.
    pub async fn start_interpretation_stream_for_tier(
        &self,
        chart: NatalChart,
        options: ReadingOptions,
        section_index: Option<u8>,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        let section_prompts = match section_index {
            Some(idx) => {
                let sec = InterpretSection::from_index(idx).ok_or_else(|| {
                    InterpreterError::UpstreamHttpError {
                        endpoint: "local".to_string(),
                        status: 422,
                        body: format!("invalid section_index {idx}"),
                    }
                })?;
                vec![build_section_prompt_with_options(&chart, sec, options)]
            }
            None => build_all_section_prompts_with_options(&chart, options),
        };
        self.start_prompts_stream(section_prompts, self.model_for_tier(tier).to_string(), None)
            .await
    }

    /// Start the 3-section SSE interpretation stream for a deterministic `transit` chart.
    pub async fn start_transit_interpretation_stream(
        &self,
        transit: TransitChart,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_transit_interpretation_stream_for_tier(transit, AiTier::Pro)
            .await
    }

    /// Start the 3-section transit SSE stream routed to `tier`'s configured model.
    pub async fn start_transit_interpretation_stream_for_tier(
        &self,
        transit: TransitChart,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        let section_prompts = build_transit_section_prompts(&transit);
        self.start_prompts_stream(section_prompts, self.model_for_tier(tier).to_string(), None)
            .await
    }

    /// Start the 4-section SSE interpretation stream for a deterministic `synastry` chart.
    pub async fn start_synastry_interpretation_stream(
        &self,
        synastry: SynastryChart,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_synastry_interpretation_stream_for_tier(synastry, AiTier::Pro)
            .await
    }

    /// Start the 4-section synastry SSE stream routed to `tier`'s configured model.
    pub async fn start_synastry_interpretation_stream_for_tier(
        &self,
        synastry: SynastryChart,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        let section_prompts = build_synastry_section_prompts(&synastry);
        self.start_prompts_stream(section_prompts, self.model_for_tier(tier).to_string(), None)
            .await
    }

    /// Start the 3-section SSE interpretation stream for a deterministic Secondary `progression` chart.
    pub async fn start_progression_interpretation_stream(
        &self,
        progression: ProgressedChart,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_progression_interpretation_stream_for_tier(progression, AiTier::Pro)
            .await
    }

    /// Start the 3-section progressions SSE stream routed to `tier`'s configured model.
    pub async fn start_progression_interpretation_stream_for_tier(
        &self,
        progression: ProgressedChart,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        let section_prompts = build_progression_section_prompts(&progression);
        self.start_prompts_stream(section_prompts, self.model_for_tier(tier).to_string(), None)
            .await
    }

    /// Start the 3-section SSE interpretation stream for a deterministic `solar_return` chart.
    pub async fn start_solar_return_interpretation_stream(
        &self,
        solar_return: SolarReturnChart,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_solar_return_interpretation_stream_for_tier(solar_return, AiTier::Pro)
            .await
    }

    /// Start the 3-section solar return SSE stream routed to `tier`'s configured model.
    pub async fn start_solar_return_interpretation_stream_for_tier(
        &self,
        solar_return: SolarReturnChart,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        let section_prompts = build_solar_return_section_prompts(&solar_return);
        self.start_prompts_stream(section_prompts, self.model_for_tier(tier).to_string(), None)
            .await
    }

    /// Start the 3-section SSE interpretation stream for a deterministic `composite` chart.
    pub async fn start_composite_interpretation_stream(
        &self,
        composite: CompositeChart,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_composite_interpretation_stream_for_tier(composite, AiTier::Pro)
            .await
    }

    /// Start the 3-section composite SSE stream routed to `tier`'s configured model.
    pub async fn start_composite_interpretation_stream_for_tier(
        &self,
        composite: CompositeChart,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        let section_prompts = build_composite_section_prompts(&composite);
        self.start_prompts_stream(section_prompts, self.model_for_tier(tier).to_string(), None)
            .await
    }

    /// Start a grounded single-turn SSE Q&A stream routed to the default Pro tier model.
    pub async fn start_ask_stream(
        &self,
        prepared: PreparedAsk,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_ask_stream_for_tier(prepared, AiTier::Pro).await
    }

    /// Start a grounded single-turn SSE Q&A stream routed to `tier`'s configured model.
    ///
    /// Strict zero-fallback guarantee: verifies provider readiness and (when a concurrency slot
    /// is immediately free) confirms HTTP `200` from the upstream LLM before committing an SSE response.
    pub async fn start_ask_stream_for_tier(
        &self,
        prepared: PreparedAsk,
        tier: AiTier,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.probe_health().await?;

        let req_body = ChatCompletionRequest {
            model: self.model_for_tier(tier).to_string(),
            stream: true,
            temperature: Some(0.55),
            top_p: (self.provider_mode == LlmProviderMode::Local).then_some(0.9),
            max_tokens: prepared.max_tokens,
            cache_prompt: self.send_cache_prompt.then_some(true),
            reasoning: self
                .disable_reasoning
                .then_some(ReasoningConfig { enabled: false }),
            messages: prepared.messages,
        };

        let immediate_start = match Arc::clone(&self.semaphore).try_acquire_owned() {
            Ok(permit) => {
                let guard = ActivePermitGuard::new(permit, Arc::clone(&self.active_streams));
                let resp = self.open_chat_stream(&req_body).await?;
                Some((guard, resp))
            }
            Err(_) => None,
        };

        let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
        let interpreter = self.clone();

        tokio::spawn(async move {
            interpreter
                .drive_ask_sse_pipeline(tx, req_body, immediate_start)
                .await;
        });

        Ok(ReceiverStream::new(rx))
    }

    /// Stream pre-built section prompts for `tier`, optionally emitting all completed sections
    /// onto `cache_tx` when the full pipeline finishes without error or disconnect.
    pub async fn start_prompts_stream_for_tier(
        &self,
        section_prompts: Vec<SectionPrompt>,
        tier: AiTier,
        cache_tx: Option<tokio::sync::oneshot::Sender<Vec<StreamedSection>>>,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        self.start_prompts_stream(
            section_prompts,
            self.model_for_tier(tier).to_string(),
            cache_tx,
        )
        .await
    }

    /// Shared pre-flight + semaphore-guarded SSE streaming pipeline (zero fallbacks).
    async fn start_prompts_stream(
        &self,
        section_prompts: Vec<SectionPrompt>,
        model: String,
        cache_tx: Option<tokio::sync::oneshot::Sender<Vec<StreamedSection>>>,
    ) -> Result<ReceiverStream<Result<Event, Infallible>>, InterpreterError> {
        // Step 1: Verify provider readiness before committing to an SSE response.
        self.probe_health().await?;

        let first_prompt = section_prompts.first().cloned();

        // Step 2: Try acquiring a concurrency slot immediately without blocking.
        let immediate_start = match Arc::clone(&self.semaphore).try_acquire_owned() {
            Ok(permit) => {
                let guard = ActivePermitGuard::new(permit, Arc::clone(&self.active_streams));
                // Verify Section 1 upstream chat-completions stream opens with 200 OK BEFORE
                // returning HTTP 200 SSE to the client!
                let first_resp = if let Some(ref p) = first_prompt {
                    Some(self.open_section_stream(p, &model).await?)
                } else {
                    None
                };
                Some((guard, first_resp))
            }
            Err(_) => None,
        };

        let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
        let interpreter = self.clone();

        tokio::spawn(async move {
            interpreter
                .drive_sse_pipeline(tx, section_prompts, model, immediate_start, cache_tx)
                .await;
        });

        Ok(ReceiverStream::new(rx))
    }

    async fn open_section_stream(
        &self,
        prompt: &SectionPrompt,
        model: &str,
    ) -> Result<reqwest::Response, InterpreterError> {
        let messages = vec![
            ChatMessage {
                role: "system",
                content: prompt.system.clone(),
            },
            ChatMessage {
                role: "user",
                content: prompt.user.clone(),
            },
        ];
        self.open_messages_stream(messages, model, prompt.max_tokens, prompt.cache_prompt)
            .await
    }

    async fn open_messages_stream(
        &self,
        messages: Vec<ChatMessage>,
        model: &str,
        max_tokens: u32,
        cache_prompt: bool,
    ) -> Result<reqwest::Response, InterpreterError> {
        let req_body = ChatCompletionRequest {
            model: model.to_string(),
            stream: true,
            temperature: Some(0.7),
            top_p: (self.provider_mode == LlmProviderMode::Local).then_some(0.9),
            max_tokens,
            cache_prompt: self.send_cache_prompt.then_some(cache_prompt),
            reasoning: self
                .disable_reasoning
                .then_some(ReasoningConfig { enabled: false }),
            messages,
        };

        self.open_chat_stream(&req_body).await
    }

    async fn open_chat_stream(
        &self,
        req_body: &ChatCompletionRequest,
    ) -> Result<reqwest::Response, InterpreterError> {
        let mut active_body = req_body.clone();
        match self.send_chat_request(&active_body).await {
            Ok(resp) => Ok(resp),
            Err(InterpreterError::UpstreamHttpError {
                status: 400, body, ..
            }) if active_body.reasoning.is_some()
                && body.to_ascii_lowercase().contains("reasoning") =>
            {
                warn!(
                    model = %active_body.model,
                    "provider rejected reasoning=false with HTTP 400; retrying without reasoning override"
                );
                active_body.reasoning = None;
                self.send_chat_request(&active_body).await
            }
            Err(InterpreterError::UpstreamHttpError {
                status: 400, body, ..
            }) if active_body.temperature.is_some()
                && body.to_ascii_lowercase().contains("temperature") =>
            {
                warn!(
                    model = %active_body.model,
                    "provider rejected temperature override with HTTP 400; retrying without temperature"
                );
                active_body.temperature = None;
                self.send_chat_request(&active_body).await
            }
            Err(InterpreterError::UpstreamHttpError { status, body, .. })
                if (status == 429 || status >= 500) =>
            {
                if let Some(ref fallback) = self.fallback_model
                    && fallback != &active_body.model
                {
                    self.fallback_retries.fetch_add(1, Ordering::Relaxed);
                    warn!(
                        primary_model = %active_body.model,
                        fallback_model = %fallback,
                        upstream_status = status,
                        "retrying LLM stream with configured fallback model"
                    );
                    let mut fallback_body = active_body;
                    fallback_body.model = fallback.clone();
                    self.send_chat_request(&fallback_body).await
                } else {
                    Err(InterpreterError::UpstreamHttpError {
                        endpoint: self.llm_api_url.clone(),
                        status,
                        body,
                    })
                }
            }
            Err(err) => Err(err),
        }
    }

    async fn send_chat_request(
        &self,
        req_body: &ChatCompletionRequest,
    ) -> Result<reqwest::Response, InterpreterError> {
        let mut request = self.http_client.post(&self.llm_api_url).json(req_body);

        if let Some(ref key) = self.api_key {
            request = request.bearer_auth(key);
        }
        if let Some(ref site_url) = self.site_url {
            request = request.header("HTTP-Referer", site_url);
        }
        if let Some(ref app_name) = self.app_name {
            request = request.header("X-Title", app_name);
        }

        let resp = match request.send().await {
            Ok(resp) => resp,
            Err(e) => {
                self.network_errors.fetch_add(1, Ordering::Relaxed);
                self.record_last_error(format!("network: {e}"));
                return Err(InterpreterError::UpstreamUnavailable {
                    endpoint: self.llm_api_url.clone(),
                    reason: e.to_string(),
                });
            }
        };

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            if status == 429 {
                self.upstream_429.fetch_add(1, Ordering::Relaxed);
                self.record_last_error(format!("HTTP 429 from {}", req_body.model));
            } else if status >= 500 {
                self.upstream_5xx.fetch_add(1, Ordering::Relaxed);
                self.record_last_error(format!("HTTP {status} from {}", req_body.model));
            }
            return Err(InterpreterError::UpstreamHttpError {
                endpoint: self.llm_api_url.clone(),
                status,
                body,
            });
        }

        self.requests_ok.fetch_add(1, Ordering::Relaxed);
        Ok(resp)
    }

    async fn acquire_gpu_permit_with_telemetry(
        &self,
        tx: &mpsc::Sender<Result<Event, Infallible>>,
    ) -> Option<ActivePermitGuard> {
        let queued_guard = QueuedCounterGuard::new(Arc::clone(&self.queued_streams));
        let in_use = self
            .max_concurrency
            .saturating_sub(self.semaphore.available_permits());
        let active_now = self.active_streams.load(Ordering::Relaxed).max(in_use);
        let initial_pos = queued_guard.position() + active_now;
        let initial_evt = serde_json::json!({
            "status": "queued",
            "position": initial_pos,
            "ahead": initial_pos.saturating_sub(1),
            "max_concurrency": self.max_concurrency,
        });
        if send_event(tx, "queue", &initial_evt).await.is_err() {
            return None;
        }

        let acquire_fut = Arc::clone(&self.semaphore).acquire_owned();
        tokio::pin!(acquire_fut);

        let mut ticker = tokio::time::interval(Duration::from_secs(2));
        ticker.tick().await;

        let permit = loop {
            tokio::select! {
                biased;
                () = tx.closed() => {
                    info!("SSE client disconnected while queued for GPU");
                    return None;
                }
                res = &mut acquire_fut => match res {
                    Ok(p) => break p,
                    Err(_) => {
                        let _ = send_error_event(tx, "llm_queue_closed", "GPU queue closed").await;
                        return None;
                    }
                },
                _ = ticker.tick() => {
                    let busy = self
                        .max_concurrency
                        .saturating_sub(self.semaphore.available_permits());
                    let active = self.active_streams.load(Ordering::Relaxed).max(busy);
                    let pos = queued_guard.position() + active;
                    let evt = serde_json::json!({
                        "status": "queued",
                        "position": pos,
                        "ahead": pos.saturating_sub(1),
                        "max_concurrency": self.max_concurrency,
                    });
                    if send_event(tx, "queue", &evt).await.is_err() {
                        return None;
                    }
                }
            }
        };
        drop(queued_guard);

        let guard = ActivePermitGuard::new(permit, Arc::clone(&self.active_streams));
        let started_evt = serde_json::json!({
            "status": "started",
            "position": 0,
            "ahead": 0,
            "max_concurrency": self.max_concurrency,
        });
        if send_event(tx, "queue", &started_evt).await.is_err() {
            return None;
        }
        Some(guard)
    }

    async fn drive_ask_sse_pipeline(
        self,
        tx: mpsc::Sender<Result<Event, Infallible>>,
        req_body: ChatCompletionRequest,
        immediate: Option<(ActivePermitGuard, reqwest::Response)>,
    ) {
        let (_active_guard, resp) = if let Some((guard, resp)) = immediate {
            let started_evt = serde_json::json!({
                "status": "started",
                "position": 0,
                "ahead": 0,
                "max_concurrency": self.max_concurrency,
            });
            if send_event(&tx, "queue", &started_evt).await.is_err() {
                return;
            }
            (guard, resp)
        } else {
            let Some(guard) = self.acquire_gpu_permit_with_telemetry(&tx).await else {
                return;
            };
            let resp = tokio::select! {
                biased;
                () = tx.closed() => {
                    info!("SSE client disconnected while awaiting LLM Q&A stream headers");
                    return;
                }
                res = self.open_chat_stream(&req_body) => match res {
                    Ok(r) => r,
                    Err(err) => {
                        error!("LLM Q&A stream failed to start: {err}");
                        let _ = send_error_event(&tx, "llm_stream_error", &err.to_string()).await;
                        return;
                    }
                }
            };
            (guard, resp)
        };

        let mut dummy_buf = String::new();
        match forward_openai_sse(resp, "qa", &tx, &mut dummy_buf).await {
            Ok(res) if res.chunks_emitted == 0 => {
                warn!("LLM Q&A stream ended with 0 visible content tokens");
                let _ = send_error_event(
                    &tx,
                    "llm_empty_response",
                    "LLM stream ended without emitting visible content tokens (hidden reasoning tokens or provider cap).",
                )
                .await;
            }
            Ok(res) => {
                let done_payload = serde_json::json!({
                    "total_chunks_emitted": res.chunks_emitted,
                });
                let _ = send_event(&tx, "done", &done_payload).await;
            }
            Err(StreamForwardError::ClientDisconnected) => {
                info!("SSE client disconnected mid-stream during Q&A");
            }
            Err(StreamForwardError::Upstream(msg)) => {
                warn!("LLM upstream stream error during Q&A: {msg}");
                let _ = send_error_event(&tx, "llm_stream_error", &msg).await;
            }
        }
    }

    async fn drive_sse_pipeline(
        self,
        tx: mpsc::Sender<Result<Event, Infallible>>,
        prompts: Vec<SectionPrompt>,
        model: String,
        immediate: Option<(ActivePermitGuard, Option<reqwest::Response>)>,
        cache_tx: Option<tokio::sync::oneshot::Sender<Vec<StreamedSection>>>,
    ) {
        // Emit pipeline metadata first so the client can render all section skeletons.
        let meta = serde_json::json!({
            "sections": prompts.iter().map(|p| serde_json::json!({
                "index": p.index,
                "id": p.id,
                "title": p.title,
            })).collect::<Vec<_>>(),
        });
        if send_event(&tx, "meta", &meta).await.is_err() {
            return;
        }

        let (_active_guard, mut first_response) = if let Some((guard, resp)) = immediate {
            let started_evt = serde_json::json!({
                "status": "started",
                "position": 0,
                "ahead": 0,
                "max_concurrency": self.max_concurrency,
            });
            if send_event(&tx, "queue", &started_evt).await.is_err() {
                return;
            }
            (guard, resp)
        } else {
            let Some(guard) = self.acquire_gpu_permit_with_telemetry(&tx).await else {
                return;
            };
            (guard, None)
        };

        let mut total_chunks_emitted = 0_u64;
        let mut sections_completed = 0_u8;
        let mut any_section_truncated = false;
        let mut collected: Option<Vec<StreamedSection>> = cache_tx.as_ref().map(|_| Vec::new());

        for (idx, prompt) in prompts.iter().enumerate() {
            let section_start = serde_json::json!({
                "index": prompt.index,
                "id": prompt.id,
                "title": prompt.title,
            });
            if send_event(&tx, "section_start", &section_start)
                .await
                .is_err()
            {
                return;
            }

            let resp = if idx == 0 {
                match first_response.take() {
                    Some(r) => r,
                    None => tokio::select! {
                        biased;
                        () = tx.closed() => {
                            info!("SSE client disconnected while awaiting section 1 stream");
                            return;
                        }
                        res = self.open_section_stream(prompt, &model) => match res {
                            Ok(r) => r,
                            Err(err) => {
                                error!("LLM section 1 failed to start: {err}");
                                let _ =
                                    send_error_event(&tx, "llm_stream_error", &err.to_string()).await;
                                return;
                            }
                        }
                    },
                }
            } else {
                tokio::select! {
                    biased;
                    () = tx.closed() => {
                        info!("SSE client disconnected while awaiting section {} stream", prompt.index);
                        return;
                    }
                    res = self.open_section_stream(prompt, &model) => match res {
                        Ok(r) => r,
                        Err(err) => {
                            error!("LLM section {} failed to start: {err}", prompt.index);
                            let _ = send_error_event(&tx, "llm_stream_error", &err.to_string()).await;
                            return;
                        }
                    }
                }
            };

            let mut section_text = String::new();
            let mut section_emitted = 0_u64;
            let mut finish_reason: Option<String>;

            match forward_openai_sse(resp, prompt.id, &tx, &mut section_text).await {
                Ok(res) if res.chunks_emitted == 0 => {
                    warn!(
                        section = prompt.id,
                        "LLM section stream ended with 0 visible content tokens"
                    );
                    let _ = send_error_event(
                        &tx,
                        "llm_empty_response",
                        "LLM stream ended without emitting visible content tokens (hidden reasoning tokens or provider cap).",
                    )
                    .await;
                    return;
                }
                Ok(res) => {
                    section_emitted += res.chunks_emitted;
                    finish_reason = res.finish_reason;
                }
                Err(StreamForwardError::ClientDisconnected) => {
                    info!("SSE client disconnected mid-stream during {}", prompt.id);
                    return;
                }
                Err(StreamForwardError::Upstream(msg)) => {
                    warn!("LLM upstream stream error during {}: {msg}", prompt.id);
                    let _ = send_error_event(&tx, "llm_stream_error", &msg).await;
                    return;
                }
            }

            // Seamlessly continue if the upstream model stopped at its token ceiling.
            let mut continuations = 0_u8;
            while finish_reason.as_deref() == Some("length")
                && continuations < MAX_LENGTH_CONTINUATIONS
                && !section_text.is_empty()
            {
                continuations += 1;
                warn!(
                    section = prompt.id,
                    attempt = continuations,
                    "section truncated by length; issuing automatic continuation"
                );
                let cont_messages = vec![
                    ChatMessage {
                        role: "system",
                        content: prompt.system.clone(),
                    },
                    ChatMessage {
                        role: "user",
                        content: prompt.user.clone(),
                    },
                    ChatMessage {
                        role: "assistant",
                        content: section_text.clone(),
                    },
                    ChatMessage {
                        role: "user",
                        content: "Continue seamlessly from the exact character where your previous output stopped to finish this section cleanly with a complete concluding sentence. Do not repeat any text already written.".to_string(),
                    },
                ];
                let cont_resp = tokio::select! {
                    biased;
                    () = tx.closed() => {
                        info!("SSE client disconnected while awaiting continuation for {}", prompt.id);
                        return;
                    }
                    res = self.open_messages_stream(cont_messages, &model, 2_500, false) => match res {
                        Ok(r) => r,
                        Err(err) => {
                            warn!(section = prompt.id, "continuation failed to open: {err}");
                            break;
                        }
                    }
                };
                match forward_openai_sse(cont_resp, prompt.id, &tx, &mut section_text).await {
                    Ok(res) => {
                        section_emitted += res.chunks_emitted;
                        finish_reason = res.finish_reason;
                        if res.chunks_emitted == 0 {
                            break;
                        }
                    }
                    Err(StreamForwardError::ClientDisconnected) => {
                        info!(
                            "SSE client disconnected mid-continuation during {}",
                            prompt.id
                        );
                        return;
                    }
                    Err(StreamForwardError::Upstream(msg)) => {
                        warn!("continuation upstream error during {}: {msg}", prompt.id);
                        break;
                    }
                }
            }

            if finish_reason.as_deref() == Some("length") {
                any_section_truncated = true;
            }

            total_chunks_emitted += section_emitted;
            sections_completed += 1;
            if let Some(list) = collected.as_mut() {
                list.push(StreamedSection {
                    index: prompt.index,
                    id: prompt.id.to_string(),
                    title: prompt.title.to_string(),
                    text: section_text,
                });
            }
            let section_done = serde_json::json!({
                "index": prompt.index,
                "id": prompt.id,
                "chunks_emitted": section_emitted,
            });
            if send_event(&tx, "section_done", &section_done)
                .await
                .is_err()
            {
                return;
            }
        }

        if !any_section_truncated && let (Some(sender), Some(sections)) = (cache_tx, collected) {
            let _ = sender.send(sections);
        }

        let done_payload = serde_json::json!({
            "sections_completed": sections_completed,
            "total_chunks_emitted": total_chunks_emitted,
        });
        let _ = send_event(&tx, "done", &done_payload).await;
    }
}

const MAX_LENGTH_CONTINUATIONS: u8 = 2;

struct StreamForwardResult {
    chunks_emitted: u64,
    finish_reason: Option<String>,
}

enum StreamForwardError {
    ClientDisconnected,
    Upstream(String),
}

/// Read an OpenAI-compatible `text/event-stream` response, buffering raw bytes per SSE line
/// so multi-byte UTF-8 sequences split across TCP chunks never corrupt, and tracking `finish_reason`.
async fn forward_openai_sse(
    resp: reqwest::Response,
    section_id: &str,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    collect: &mut String,
) -> Result<StreamForwardResult, StreamForwardError> {
    let mut byte_stream = resp.bytes_stream();
    let mut byte_buf: Vec<u8> = Vec::new();
    let mut emitted = 0_u64;
    let mut finish_reason: Option<String> = None;

    loop {
        let chunk_opt = tokio::select! {
            biased;
            () = tx.closed() => {
                return Err(StreamForwardError::ClientDisconnected);
            }
            next = byte_stream.next() => next,
        };
        let Some(chunk_res) = chunk_opt else {
            break;
        };
        let bytes = chunk_res.map_err(|e| StreamForwardError::Upstream(e.to_string()))?;
        byte_buf.extend_from_slice(&bytes);

        while let Some(nl) = byte_buf.iter().position(|b| *b == b'\n') {
            let line_bytes: Vec<u8> = byte_buf.drain(..=nl).collect();
            let line_str = String::from_utf8_lossy(&line_bytes);
            let line = line_str.trim_end_matches(['\r', '\n']);

            if let Some(payload) = line.strip_prefix("data:") {
                let data = payload.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }
                let (token_opt, reason_opt) = extract_delta_chunk(data)?;
                if let Some(reason) = reason_opt
                    && !reason.is_empty()
                {
                    finish_reason = Some(reason);
                }
                if let Some(token_text) = token_opt
                    && !token_text.is_empty()
                {
                    let evt = serde_json::json!({
                        "section": section_id,
                        "text": token_text,
                    });
                    if send_event(tx, "token", &evt).await.is_err() {
                        return Err(StreamForwardError::ClientDisconnected);
                    }
                    collect.push_str(&token_text);
                    emitted += 1;
                }
            }
        }
    }

    // Flush any trailing line without a final newline.
    let trailing_str = String::from_utf8_lossy(&byte_buf);
    let trailing = trailing_str.trim();
    if let Some(payload) = trailing.strip_prefix("data:") {
        let data = payload.trim();
        if !data.is_empty() && data != "[DONE]" {
            let (token_opt, reason_opt) = extract_delta_chunk(data)?;
            if let Some(reason) = reason_opt
                && !reason.is_empty()
            {
                finish_reason = Some(reason);
            }
            if let Some(token_text) = token_opt
                && !token_text.is_empty()
            {
                let evt = serde_json::json!({
                    "section": section_id,
                    "text": token_text,
                });
                if send_event(tx, "token", &evt).await.is_err() {
                    return Err(StreamForwardError::ClientDisconnected);
                }
                collect.push_str(&token_text);
                emitted += 1;
            }
        }
    }

    Ok(StreamForwardResult {
        chunks_emitted: emitted,
        finish_reason,
    })
}

fn extract_delta_chunk(
    json_str: &str,
) -> Result<(Option<String>, Option<String>), StreamForwardError> {
    let parsed: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| StreamForwardError::Upstream(format!("malformed LLM SSE JSON: {e}")))?;

    if let Some(err_obj) = parsed.get("error") {
        return Err(StreamForwardError::Upstream(format!(
            "LLM server returned error payload: {err_obj}"
        )));
    }

    let choice0 = parsed.get("choices").and_then(|c| c.get(0));
    let content = choice0
        .and_then(|c0| c0.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);
    let finish_reason = choice0
        .and_then(|c0| c0.get("finish_reason"))
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);

    Ok((content, finish_reason))
}

async fn send_event(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    event_name: &str,
    payload: &serde_json::Value,
) -> Result<(), ()> {
    let data = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let event = Event::default().event(event_name).data(data);
    tx.send(Ok(event)).await.map_err(|_| ())
}

async fn send_error_event(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    code: &str,
    message: &str,
) -> Result<(), ()> {
    let payload = serde_json::json!({
        "code": code,
        "message": message,
    });
    send_event(tx, "error", &payload).await
}

/// Convert `http://127.0.0.1:8080/v1/chat/completions` -> `http://127.0.0.1:8080/health`.
#[must_use]
pub fn derive_llm_health_url(llm_api_url: &str) -> String {
    if let Some(idx) = llm_api_url.find("/v1/") {
        format!("{}/health", &llm_api_url[..idx])
    } else {
        format!("{}/health", llm_api_url.trim_end_matches('/'))
    }
}

#[derive(Debug, Clone, Serialize)]
struct ReasoningConfig {
    enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
struct ChatCompletionRequest {
    model: String,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_p: Option<f32>,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_prompt: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ReasoningConfig>,
    messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

/// RAII guard holding an active GPU semaphore permit and maintaining `active_streams`.
struct ActivePermitGuard {
    _permit: OwnedSemaphorePermit,
    active: Arc<AtomicUsize>,
}

impl ActivePermitGuard {
    fn new(permit: OwnedSemaphorePermit, active: Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::SeqCst);
        Self {
            _permit: permit,
            active,
        }
    }
}

impl Drop for ActivePermitGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// RAII guard tracking how many requests are waiting for a GPU permit.
struct QueuedCounterGuard {
    queued: Arc<AtomicUsize>,
    pos: usize,
}

impl QueuedCounterGuard {
    fn new(queued: Arc<AtomicUsize>) -> Self {
        let pos = queued.fetch_add(1, Ordering::SeqCst) + 1;
        Self { queued, pos }
    }

    const fn position(&self) -> usize {
        self.pos
    }
}

impl Drop for QueuedCounterGuard {
    fn drop(&mut self) {
        self.queued.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod telemetry_tests {
    use super::*;

    #[test]
    fn openrouter_key_url_matches_cloud_openrouter_only() {
        let client = reqwest::Client::new();
        let or_interp = LlmInterpreter::from_config(
            LlmConfig::cloud(
                DEFAULT_OPENROUTER_API_URL.to_string(),
                Some("sk-test".to_string()),
                DEFAULT_FREE_MODEL.to_string(),
                DEFAULT_PRO_MODEL.to_string(),
                None,
                4,
            ),
            client.clone(),
        );
        assert_eq!(
            or_interp.openrouter_key_url().as_deref(),
            Some("https://openrouter.ai/api/v1/key")
        );

        let local_interp = LlmInterpreter::new(
            "http://127.0.0.1:8080/v1/chat/completions".to_string(),
            "local".to_string(),
            client.clone(),
            1,
        );
        assert!(local_interp.openrouter_key_url().is_none());

        let other_cloud = LlmInterpreter::from_config(
            LlmConfig::cloud(
                "https://api.example.com/v1/chat/completions".to_string(),
                Some("sk-test".to_string()),
                "m1".to_string(),
                "m2".to_string(),
                None,
                4,
            ),
            client,
        );
        assert!(other_cloud.openrouter_key_url().is_none());
    }

    #[test]
    fn parses_openrouter_key_payload_with_null_and_numeric_limits() {
        let raw_null_limit = r#"{
            "data": {
                "label": "Natalis Prod",
                "limit": null,
                "limit_remaining": null,
                "usage": 1.2345,
                "usage_daily": 0.12,
                "usage_weekly": 0.56,
                "usage_monthly": 1.23,
                "is_free_tier": false,
                "disabled": false
            }
        }"#;
        let env1: OpenRouterKeyEnvelope = match serde_json::from_str(raw_null_limit) {
            Ok(v) => v,
            Err(e) => panic!("failed to parse null-limit payload: {e}"),
        };
        assert_eq!(env1.data.label.as_deref(), Some("Natalis Prod"));
        assert!(env1.data.limit.is_none());
        assert!(env1.data.limit_remaining.is_none());
        assert_eq!(env1.data.disabled, Some(false));
        assert!(env1.data.usage.is_some_and(|v| (v - 1.2345).abs() < 1e-6));

        let raw_capped = r#"{
            "data": {
                "label": "Natalis Staging",
                "limit": 10.0,
                "limit_remaining": 8.75,
                "usage": 1.25
            }
        }"#;
        let env2: OpenRouterKeyEnvelope = match serde_json::from_str(raw_capped) {
            Ok(v) => v,
            Err(e) => panic!("failed to parse capped payload: {e}"),
        };
        assert!(
            env2.data
                .limit_remaining
                .is_some_and(|v| (v - 8.75).abs() < 1e-6)
        );
    }
}
