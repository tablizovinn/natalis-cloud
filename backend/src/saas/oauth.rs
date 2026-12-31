// SPDX-License-Identifier: AGPL-3.0-or-later

//! Google OAuth 2.0 ("Continue with Google") authorization & profile exchange.
//!
//! Uses Google's OpenID Connect authorization code flow with `openid email profile` scope
//! and rejects accounts where `email_verified` is not explicitly `true`.

use serde::Deserialize;
use std::fmt;
use thiserror::Error;

pub const DEFAULT_GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const DEFAULT_GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const DEFAULT_GOOGLE_USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";

/// Runtime configuration for Google OAuth 2.0 sign-in.
#[derive(Clone)]
pub struct GoogleOAuthConfig {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
    pub auth_url: String,
    pub token_url: String,
    pub userinfo_url: String,
}

impl Default for GoogleOAuthConfig {
    fn default() -> Self {
        Self {
            client_id: None,
            client_secret: None,
            redirect_uri: None,
            auth_url: DEFAULT_GOOGLE_AUTH_URL.to_string(),
            token_url: DEFAULT_GOOGLE_TOKEN_URL.to_string(),
            userinfo_url: DEFAULT_GOOGLE_USERINFO_URL.to_string(),
        }
    }
}

impl GoogleOAuthConfig {
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.client_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            && self
                .client_secret
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            && self
                .redirect_uri
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

impl fmt::Debug for GoogleOAuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleOAuthConfig")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .field("redirect_uri", &self.redirect_uri)
            .field("auth_url", &self.auth_url)
            .field("token_url", &self.token_url)
            .field("userinfo_url", &self.userinfo_url)
            .finish()
    }
}

/// Verified profile claims fetched from Google's OpenID Connect userinfo endpoint.
#[derive(Debug, Clone)]
pub struct GoogleUserProfile {
    pub sub: String,
    pub email: String,
    pub email_verified: bool,
    pub name: String,
}

#[derive(Debug, Error)]
pub enum GoogleOAuthError {
    #[error("Google Sign-In is not configured on this server.")]
    NotConfigured,

    #[error("Google OAuth upstream error: {0}")]
    Upstream(String),

    #[error("Google account email is not verified.")]
    UnverifiedEmail,

    #[error("Invalid Google profile response: {0}")]
    InvalidProfile(String),
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct UserInfoResponse {
    sub: Option<String>,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
}

/// Build Google's OAuth 2.0 authorization URL with CSRF `state` token.
pub fn build_google_authorize_url(
    config: &GoogleOAuthConfig,
    state: &str,
) -> Result<String, GoogleOAuthError> {
    if !config.is_enabled() {
        return Err(GoogleOAuthError::NotConfigured);
    }
    let client_id = config.client_id.as_deref().unwrap_or_default().trim();
    let redirect_uri = config.redirect_uri.as_deref().unwrap_or_default().trim();
    let params = [
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", "openid email profile"),
        ("state", state),
        ("prompt", "select_account"),
    ];
    let query = params
        .iter()
        .map(|(k, v)| format!("{}={}", k, percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let sep = if config.auth_url.contains('?') {
        '&'
    } else {
        '?'
    };
    Ok(format!("{}{sep}{query}", config.auth_url.trim()))
}

/// Exchange an authorization `code` for an access token and fetch the verified Google profile.
pub async fn exchange_google_code_for_profile(
    http: &reqwest::Client,
    config: &GoogleOAuthConfig,
    code: &str,
) -> Result<GoogleUserProfile, GoogleOAuthError> {
    if !config.is_enabled() {
        return Err(GoogleOAuthError::NotConfigured);
    }
    let client_id = config.client_id.as_deref().unwrap_or_default().trim();
    let client_secret = config.client_secret.as_deref().unwrap_or_default().trim();
    let redirect_uri = config.redirect_uri.as_deref().unwrap_or_default().trim();

    let token_resp = http
        .post(&config.token_url)
        .form(&[
            ("code", code.trim()),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await
        .map_err(|e| GoogleOAuthError::Upstream(format!("token exchange failed: {e}")))?;

    if !token_resp.status().is_success() {
        return Err(GoogleOAuthError::Upstream(format!(
            "token endpoint returned HTTP {}",
            token_resp.status()
        )));
    }

    let token_body: TokenResponse = token_resp
        .json()
        .await
        .map_err(|e| GoogleOAuthError::Upstream(format!("invalid token JSON: {e}")))?;
    let access_token = token_body
        .access_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GoogleOAuthError::Upstream("missing access_token".to_string()))?;

    let info_resp = http
        .get(&config.userinfo_url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| GoogleOAuthError::Upstream(format!("userinfo fetch failed: {e}")))?;

    if !info_resp.status().is_success() {
        return Err(GoogleOAuthError::Upstream(format!(
            "userinfo endpoint returned HTTP {}",
            info_resp.status()
        )));
    }

    let info: UserInfoResponse = info_resp
        .json()
        .await
        .map_err(|e| GoogleOAuthError::InvalidProfile(format!("invalid JSON: {e}")))?;

    let sub = info
        .sub
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GoogleOAuthError::InvalidProfile("missing sub".to_string()))?;
    let email = info
        .email
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GoogleOAuthError::InvalidProfile("missing email".to_string()))?;
    let email_verified = info.email_verified.unwrap_or(false);
    if !email_verified {
        return Err(GoogleOAuthError::UnverifiedEmail);
    }

    Ok(GoogleUserProfile {
        sub,
        email,
        email_verified,
        name: info.name.unwrap_or_default().trim().to_string(),
    })
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let keep = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~'
        );
        if keep {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push_str(&hex::encode_upper([byte]));
        }
    }
    out
}
