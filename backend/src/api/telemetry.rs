// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lightweight in-memory API telemetry & OpenRouter key probe caching for `/api/v1/admin/health`.
//!
//! Safety invariants:
//! - Uses lock-free `AtomicU64` counters on the hot request path (zero DB writes per request).
//! - Records only HTTP method, URL path (never query strings), status code, and short sanitized
//!   error summaries—never API keys, tokens, emails, birth data, or request bodies.
//! - Never holds a `std::sync::MutexGuard` across `.await`.

use crate::interpreter::OpenRouterKeyProbe;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MAX_RECENT_ERRORS: usize = 12;
const MAX_ERROR_SUMMARY_CHARS: usize = 140;

#[derive(Debug, Clone, Serialize)]
pub struct TelemetryErrorEntry {
    pub timestamp_utc: String,
    pub service: String,
    pub code: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiTelemetrySnapshot {
    pub uptime_seconds: u64,
    pub total_requests: u64,
    pub status_2xx_3xx: u64,
    pub status_4xx: u64,
    pub status_5xx: u64,
    pub error_rate_5xx_pct: f64,
    pub avg_latency_ms: f64,
    pub email_sent: u64,
    pub email_failed: u64,
    pub photon_calls: u64,
    pub photon_errors: u64,
    pub recent_errors: Vec<TelemetryErrorEntry>,
}

struct OpenRouterKeyCacheEntry {
    fetched_at: Instant,
    probe: OpenRouterKeyProbe,
}

pub struct ApiTelemetry {
    started_at: Instant,
    total_requests: AtomicU64,
    status_2xx_3xx: AtomicU64,
    status_4xx: AtomicU64,
    status_5xx: AtomicU64,
    total_latency_us: AtomicU64,
    email_sent: AtomicU64,
    email_failed: AtomicU64,
    photon_calls: AtomicU64,
    photon_errors: AtomicU64,
    recent_errors: std::sync::Mutex<VecDeque<TelemetryErrorEntry>>,
    openrouter_cache: tokio::sync::Mutex<Option<OpenRouterKeyCacheEntry>>,
}

impl Default for ApiTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiTelemetry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            total_requests: AtomicU64::new(0),
            status_2xx_3xx: AtomicU64::new(0),
            status_4xx: AtomicU64::new(0),
            status_5xx: AtomicU64::new(0),
            total_latency_us: AtomicU64::new(0),
            email_sent: AtomicU64::new(0),
            email_failed: AtomicU64::new(0),
            photon_calls: AtomicU64::new(0),
            photon_errors: AtomicU64::new(0),
            recent_errors: std::sync::Mutex::new(VecDeque::with_capacity(MAX_RECENT_ERRORS)),
            openrouter_cache: tokio::sync::Mutex::new(None),
        }
    }

    pub fn record_http(&self, method: &str, path: &str, status: u16, elapsed_us: u64) {
        self.total_requests.fetch_add(1, Ordering::Relaxed);
        self.total_latency_us
            .fetch_add(elapsed_us, Ordering::Relaxed);

        if status >= 500 {
            self.status_5xx.fetch_add(1, Ordering::Relaxed);
            self.record_error("api", format!("http_{status}"), format!("{method} {path}"));
        } else if status >= 400 {
            self.status_4xx.fetch_add(1, Ordering::Relaxed);
        } else {
            self.status_2xx_3xx.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn record_error(&self, service: &str, code: impl Into<String>, summary: impl Into<String>) {
        let entry = TelemetryErrorEntry {
            timestamp_utc: utc_now_rfc3339(),
            service: service.to_string(),
            code: sanitize_summary(&code.into(), 48),
            summary: sanitize_summary(&summary.into(), MAX_ERROR_SUMMARY_CHARS),
        };
        if let Ok(mut guard) = self.recent_errors.lock() {
            guard.push_front(entry);
            while guard.len() > MAX_RECENT_ERRORS {
                guard.pop_back();
            }
        }
    }

    pub fn record_email(&self, ok: bool, err: Option<&str>) {
        if ok {
            self.email_sent.fetch_add(1, Ordering::Relaxed);
        } else {
            self.email_failed.fetch_add(1, Ordering::Relaxed);
            let msg = err.unwrap_or("email delivery failed");
            self.record_error("email", "resend_failed", msg);
        }
    }

    pub fn record_photon(&self, ok: bool, err: Option<&str>) {
        self.photon_calls.fetch_add(1, Ordering::Relaxed);
        if !ok {
            self.photon_errors.fetch_add(1, Ordering::Relaxed);
            let msg = err.unwrap_or("photon geocoder returned no hits or error");
            self.record_error("geocoder", "photon_error", msg);
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> ApiTelemetrySnapshot {
        let total = self.total_requests.load(Ordering::Relaxed);
        let s2 = self.status_2xx_3xx.load(Ordering::Relaxed);
        let s4 = self.status_4xx.load(Ordering::Relaxed);
        let s5 = self.status_5xx.load(Ordering::Relaxed);
        let total_us = self.total_latency_us.load(Ordering::Relaxed);

        let error_rate_5xx_pct = if total > 0 {
            (((s5 as f64) / (total as f64)) * 10_000.0).round() / 100.0
        } else {
            0.0
        };
        let avg_latency_ms = if total > 0 {
            (((total_us as f64) / (total as f64) / 1000.0) * 10.0).round() / 10.0
        } else {
            0.0
        };

        let recent_errors = self
            .recent_errors
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default();

        ApiTelemetrySnapshot {
            uptime_seconds: self.started_at.elapsed().as_secs(),
            total_requests: total,
            status_2xx_3xx: s2,
            status_4xx: s4,
            status_5xx: s5,
            error_rate_5xx_pct,
            avg_latency_ms,
            email_sent: self.email_sent.load(Ordering::Relaxed),
            email_failed: self.email_failed.load(Ordering::Relaxed),
            photon_calls: self.photon_calls.load(Ordering::Relaxed),
            photon_errors: self.photon_errors.load(Ordering::Relaxed),
            recent_errors,
        }
    }

    pub async fn get_cached_openrouter(&self, ttl: Duration) -> Option<OpenRouterKeyProbe> {
        let guard = self.openrouter_cache.lock().await;
        guard.as_ref().and_then(|entry| {
            if entry.fetched_at.elapsed() < ttl {
                Some(entry.probe.clone())
            } else {
                None
            }
        })
    }

    pub async fn set_cached_openrouter(&self, probe: OpenRouterKeyProbe) {
        let mut guard = self.openrouter_cache.lock().await;
        *guard = Some(OpenRouterKeyCacheEntry {
            fetched_at: Instant::now(),
            probe,
        });
    }
}

/// Axum middleware recording lightweight counters & latency for `/api/*` requests.
/// Never records query strings or request bodies.
pub async fn telemetry_middleware(
    State(telemetry): State<Arc<ApiTelemetry>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    if !path.starts_with("/api/") {
        return next.run(request).await;
    }

    let method = request.method().as_str().to_string();
    let started = Instant::now();
    let response = next.run(request).await;
    let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    telemetry.record_http(&method, &path, response.status().as_u16(), elapsed_us);
    response
}

#[must_use]
pub fn utc_now_rfc3339() -> String {
    jiff::Timestamp::now().to_string()
}

fn sanitize_summary(raw: &str, max_chars: usize) -> String {
    let flattened: String = raw
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = flattened.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_counters_and_error_rate() {
        let t = ApiTelemetry::new();
        t.record_http("GET", "/api/v1/health", 200, 10_000);
        t.record_http("GET", "/api/v1/missing", 404, 5_000);
        t.record_http("POST", "/api/v1/charts/natal", 500, 45_000);
        t.record_http("GET", "/api/v1/health", 200, 20_000);

        let snap = t.snapshot();
        assert_eq!(snap.total_requests, 4);
        assert_eq!(snap.status_2xx_3xx, 2);
        assert_eq!(snap.status_4xx, 1);
        assert_eq!(snap.status_5xx, 1);
        assert!((snap.error_rate_5xx_pct - 25.0).abs() < 0.01);
        assert!((snap.avg_latency_ms - 20.0).abs() < 0.1);
        assert_eq!(snap.recent_errors.len(), 1);
        assert_eq!(snap.recent_errors[0].service, "api");
        assert_eq!(snap.recent_errors[0].code, "http_500");
        assert_eq!(snap.recent_errors[0].summary, "POST /api/v1/charts/natal");
    }

    #[test]
    fn ring_buffer_caps_at_twelve_newest_first() {
        let t = ApiTelemetry::new();
        for i in 0..16 {
            t.record_error("llm", format!("err_{i}"), format!("line\n{i}"));
        }
        let snap = t.snapshot();
        assert_eq!(snap.recent_errors.len(), MAX_RECENT_ERRORS);
        assert_eq!(snap.recent_errors[0].code, "err_15");
        assert_eq!(snap.recent_errors[0].summary, "line 15");
        assert_eq!(snap.recent_errors[11].code, "err_4");
    }

    #[test]
    fn tracks_email_and_photon_counters() {
        let t = ApiTelemetry::new();
        t.record_email(true, None);
        t.record_email(false, Some("HTTP 429: rate limit"));
        t.record_photon(true, None);
        t.record_photon(false, Some("timeout"));

        let snap = t.snapshot();
        assert_eq!(snap.email_sent, 1);
        assert_eq!(snap.email_failed, 1);
        assert_eq!(snap.photon_calls, 2);
        assert_eq!(snap.photon_errors, 1);
        assert_eq!(snap.recent_errors.len(), 2);
    }

    #[test]
    fn sanitizes_long_multiline_errors() {
        let long = "a\n".repeat(200);
        let out = sanitize_summary(&long, 40);
        assert!(!out.contains('\n'));
        assert!(out.chars().count() <= 40);
        assert!(out.ends_with('…'));
    }
}
