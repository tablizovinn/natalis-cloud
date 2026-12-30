// SPDX-License-Identifier: AGPL-3.0-or-later

//! Cloudflare Turnstile server-side verification for bot protection on free signups.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::IpAddr;
use thiserror::Error;

pub const DEFAULT_TURNSTILE_VERIFY_URL: &str =
    "https://challenges.cloudflare.com/turnstile/v0/siteverify";

/// Turnstile configuration loaded from environment variables.
///
/// `secret_key` is strictly redacted in [`fmt::Debug`] output.
#[derive(Clone)]
pub struct TurnstileConfig {
    pub site_key: Option<String>,
    pub secret_key: Option<String>,
    pub verify_url: String,
}

impl Default for TurnstileConfig {
    fn default() -> Self {
        Self {
            site_key: None,
            secret_key: None,
            verify_url: DEFAULT_TURNSTILE_VERIFY_URL.to_string(),
        }
    }
}

impl fmt::Debug for TurnstileConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnstileConfig")
            .field("site_key", &self.site_key)
            .field(
                "secret_key",
                &self.secret_key.as_ref().map(|_| "<redacted>"),
            )
            .field("verify_url", &self.verify_url)
            .finish()
    }
}

impl TurnstileConfig {
    /// Returns `true` when `secret_key` is present and non-blank.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.secret_key
            .as_deref()
            .is_some_and(|k| !k.trim().is_empty())
    }

    /// Public site key exposed to the browser (returns `None` if disabled or blank).
    #[must_use]
    pub fn public_site_key(&self) -> Option<String> {
        if !self.is_enabled() {
            return None;
        }
        self.site_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    }
}

#[derive(Debug, Error)]
pub enum TurnstileError {
    #[error("Human verification token is missing.")]
    MissingToken,
    #[error("Human verification failed: {0:?}")]
    Rejected(Vec<String>),
    #[error("Unable to contact human verification service: {0}")]
    Upstream(String),
}

#[derive(Debug, Serialize)]
struct SiteverifyRequest<'a> {
    secret: &'a str,
    response: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    remoteip: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SiteverifyResponse {
    success: bool,
    #[serde(default, rename = "error-codes")]
    error_codes: Vec<String>,
}

/// Verify a Cloudflare Turnstile token against `cfg.verify_url`.
///
/// When Turnstile is disabled (`cfg.secret_key` unset/blank), returns `Ok(())` immediately.
pub async fn verify_turnstile_token(
    http: &reqwest::Client,
    cfg: &TurnstileConfig,
    token: Option<&str>,
    remote_ip: Option<IpAddr>,
) -> Result<(), TurnstileError> {
    if !cfg.is_enabled() {
        return Ok(());
    }

    let secret = cfg
        .secret_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(TurnstileError::MissingToken)?;

    let response = token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(TurnstileError::MissingToken)?;

    let payload = SiteverifyRequest {
        secret,
        response,
        remoteip: remote_ip.map(|ip| ip.to_string()),
    };

    let resp = http
        .post(&cfg.verify_url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| TurnstileError::Upstream(e.to_string()))?;

    if !resp.status().is_success() {
        return Err(TurnstileError::Upstream(format!("HTTP {}", resp.status())));
    }

    let parsed: SiteverifyResponse = resp
        .json()
        .await
        .map_err(|e| TurnstileError::Upstream(e.to_string()))?;

    if parsed.success {
        Ok(())
    } else {
        Err(TurnstileError::Rejected(parsed.error_codes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_redacts_secret_key() {
        let cfg = TurnstileConfig {
            site_key: Some("0x4AAAAAA-public".to_string()),
            secret_key: Some("0x4AAAAAA-super-secret".to_string()),
            verify_url: DEFAULT_TURNSTILE_VERIFY_URL.to_string(),
        };
        let rendered = format!("{cfg:?}");
        assert!(rendered.contains("<redacted>"));
        assert!(!rendered.contains("0x4AAAAAA-super-secret"));
        assert!(rendered.contains("0x4AAAAAA-public"));
    }

    #[tokio::test]
    async fn disabled_config_passes_through_without_token() {
        let cfg = TurnstileConfig::default();
        assert!(!cfg.is_enabled());
        assert_eq!(cfg.public_site_key(), None);
        let http = reqwest::Client::new();
        assert!(
            verify_turnstile_token(&http, &cfg, None, None)
                .await
                .is_ok()
        );
    }
}
