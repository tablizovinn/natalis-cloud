// SPDX-License-Identifier: AGPL-3.0-or-later

//! Argon2id password hashing and signed HMAC-SHA256 stateless session tokens.
//!
//! Security invariants:
//! - Uses `argon2::Argon2::default()` with OS-random salt for password hashes.
//! - Verifies HMAC-SHA256 signatures in constant time via `subtle::ConstantTimeEq`.
//! - Never logs or leaks raw passwords or session signing secrets in `Debug`.

use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::http::HeaderMap;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use jiff::Timestamp;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Cookie name storing the signed HttpOnly session token.
pub const SESSION_COOKIE_NAME: &str = "natalis_session";
/// Default session lifetime: 30 days.
pub const SESSION_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// Errors emitted by authentication helpers.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Invalid email address.")]
    InvalidEmail,

    #[error("Password must be between 8 and 128 characters.")]
    InvalidPassword,

    #[error("Password hashing failed.")]
    HashFailed,

    #[error("Invalid or expired session token.")]
    InvalidToken,

    #[error("Token signing failed.")]
    SigningFailed,
}

/// Verified claims inside a signed session token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionClaims {
    pub sub: Uuid,
    pub email: String,
    pub iat: i64,
    pub exp: i64,
}

/// Stateless HMAC-SHA256 session token signer and verifier.
#[derive(Clone)]
pub struct AuthService {
    secret: Vec<u8>,
    cookie_secure: bool,
}

impl std::fmt::Debug for AuthService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthService")
            .field("secret", &"[REDACTED]")
            .field("cookie_secure", &self.cookie_secure)
            .finish()
    }
}

impl AuthService {
    /// Construct an `AuthService` from a signing secret (`>= 16` bytes recommended).
    pub fn new(secret: impl Into<Vec<u8>>, cookie_secure: bool) -> Result<Self, AuthError> {
        let bytes = secret.into();
        if bytes.len() < 16 {
            return Err(AuthError::SigningFailed);
        }
        Ok(Self {
            secret: bytes,
            cookie_secure,
        })
    }

    /// Generate an ephemeral random signing secret (used in local dev/tests when `JWT_SECRET` is unset).
    #[must_use]
    pub fn ephemeral_random(cookie_secure: bool) -> Self {
        let mut buf = vec![0_u8; 32];
        OsRng.fill_bytes(&mut buf);
        Self {
            secret: buf,
            cookie_secure,
        }
    }

    /// Issue a signed session token valid for 30 days.
    pub fn issue_token(&self, user_id: Uuid, email: &str) -> Result<String, AuthError> {
        let now = Timestamp::now().as_second();
        let claims = SessionClaims {
            sub: user_id,
            email: email.to_string(),
            iat: now,
            exp: now + SESSION_TTL_SECONDS,
        };
        let payload_json = serde_json::to_vec(&claims).map_err(|_| AuthError::SigningFailed)?;
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);

        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| AuthError::SigningFailed)?;
        mac.update(payload_b64.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());

        Ok(format!("{payload_b64}.{sig_b64}"))
    }

    /// Verify token signature (constant-time) and expiration.
    pub fn verify_token(&self, token: &str) -> Result<SessionClaims, AuthError> {
        let (payload_b64, sig_b64) = token.split_once('.').ok_or(AuthError::InvalidToken)?;
        if payload_b64.is_empty() || sig_b64.is_empty() || sig_b64.contains('.') {
            return Err(AuthError::InvalidToken);
        }

        let sig_bytes = URL_SAFE_NO_PAD
            .decode(sig_b64)
            .map_err(|_| AuthError::InvalidToken)?;

        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| AuthError::SigningFailed)?;
        mac.update(payload_b64.as_bytes());
        let expected = mac.finalize().into_bytes();

        if sig_bytes.len() != expected.len() || expected.ct_eq(&sig_bytes).unwrap_u8() != 1 {
            return Err(AuthError::InvalidToken);
        }

        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| AuthError::InvalidToken)?;
        let claims: SessionClaims =
            serde_json::from_slice(&payload_bytes).map_err(|_| AuthError::InvalidToken)?;

        let now = Timestamp::now().as_second();
        if claims.exp <= now {
            return Err(AuthError::InvalidToken);
        }

        Ok(claims)
    }

    /// Build an `HttpOnly`, `SameSite=Lax` session cookie header value.
    #[must_use]
    pub fn build_session_cookie(&self, token: &str) -> String {
        let secure = if self.cookie_secure { "; Secure" } else { "" };
        format!(
            "{SESSION_COOKIE_NAME}={token}; HttpOnly; Path=/; SameSite=Lax; Max-Age={SESSION_TTL_SECONDS}{secure}"
        )
    }

    /// Build a clearing cookie header value for logout.
    #[must_use]
    pub fn build_clear_cookie(&self) -> String {
        let secure = if self.cookie_secure { "; Secure" } else { "" };
        format!("{SESSION_COOKIE_NAME}=; HttpOnly; Path=/; SameSite=Lax; Max-Age=0{secure}")
    }

    /// Issue a domain-separated HMAC-SHA256 unsubscribe token for automated alert emails.
    ///
    /// Uses an `"unsub:"` prefix so session tokens and unsubscribe tokens can never be interchanged.
    pub fn issue_unsubscribe_token(&self, user_id: Uuid) -> Result<String, AuthError> {
        let id_str = user_id.to_string();
        let payload_b64 = URL_SAFE_NO_PAD.encode(id_str.as_bytes());
        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| AuthError::SigningFailed)?;
        mac.update(b"unsub:");
        mac.update(payload_b64.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        Ok(format!("{payload_b64}.{sig_b64}"))
    }

    /// Verify a domain-separated email unsubscribe token in constant time.
    pub fn verify_unsubscribe_token(&self, token: &str) -> Result<Uuid, AuthError> {
        let (payload_b64, sig_b64) = token.split_once('.').ok_or(AuthError::InvalidToken)?;
        if payload_b64.is_empty() || sig_b64.is_empty() || sig_b64.contains('.') {
            return Err(AuthError::InvalidToken);
        }

        let sig_bytes = URL_SAFE_NO_PAD
            .decode(sig_b64)
            .map_err(|_| AuthError::InvalidToken)?;

        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| AuthError::SigningFailed)?;
        mac.update(b"unsub:");
        mac.update(payload_b64.as_bytes());
        let expected = mac.finalize().into_bytes();

        if sig_bytes.len() != expected.len() || expected.ct_eq(&sig_bytes).unwrap_u8() != 1 {
            return Err(AuthError::InvalidToken);
        }

        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| AuthError::InvalidToken)?;
        let id_str = std::str::from_utf8(&payload_bytes).map_err(|_| AuthError::InvalidToken)?;
        Uuid::parse_str(id_str).map_err(|_| AuthError::InvalidToken)
    }
}

/// Extract a session token from `Authorization: Bearer <token>` or the `natalis_session` cookie.
#[must_use]
pub fn extract_token_from_headers(headers: &HeaderMap) -> Option<String> {
    if let Some(auth_val) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(token) = auth_val.strip_prefix("Bearer ").map(str::trim)
        && !token.is_empty()
    {
        return Some(token.to_string());
    }

    if let Some(cookie_hdr) = headers
        .get(axum::http::header::COOKIE)
        .and_then(|v| v.to_str().ok())
    {
        for part in cookie_hdr.split(';') {
            let trimmed = part.trim();
            if let Some(val) = trimmed.strip_prefix(&format!("{SESSION_COOKIE_NAME}="))
                && !val.is_empty()
            {
                return Some(val.to_string());
            }
        }
    }

    None
}

/// Normalize and validate an email address.
pub fn normalize_email(raw: &str) -> Result<String, AuthError> {
    let email = raw.trim().to_ascii_lowercase();
    if email.len() < 5 || email.len() > 254 || email.contains(char::is_whitespace) {
        return Err(AuthError::InvalidEmail);
    }
    let Some((local, domain)) = email.split_once('@') else {
        return Err(AuthError::InvalidEmail);
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') || !domain.contains('.') {
        return Err(AuthError::InvalidEmail);
    }
    Ok(email)
}

/// Validate raw password length bounds (`8..=128` Unicode scalar values).
pub fn validate_password(password: &str) -> Result<(), AuthError> {
    let len = password.chars().count();
    if !(8..=128).contains(&len) {
        return Err(AuthError::InvalidPassword);
    }
    Ok(())
}

/// Hash a password with Argon2id and an OS-random salt.
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| AuthError::HashFailed)
}

/// Verify a plaintext password against a stored Argon2id PHC hash string.
#[must_use]
pub fn verify_password(password: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_and_verify_round_trip() -> Result<(), AuthError> {
        let hash = hash_password("correct-horse-battery-staple")?;
        assert!(verify_password("correct-horse-battery-staple", &hash));
        assert!(!verify_password("wrong-password", &hash));
        Ok(())
    }

    #[test]
    fn token_issue_verify_and_tamper_rejection() -> Result<(), AuthError> {
        let svc = AuthService::new(b"0123456789abcdef0123456789abcdef".to_vec(), false)?;
        let uid = Uuid::new_v4();
        let tok = svc.issue_token(uid, "maya@example.com")?;
        let claims = svc.verify_token(&tok)?;
        assert_eq!(claims.sub, uid);
        assert_eq!(claims.email, "maya@example.com");

        let tampered = format!("{tok}x");
        assert!(svc.verify_token(&tampered).is_err());

        let dbg = format!("{svc:?}");
        assert!(dbg.contains("[REDACTED]"));
        Ok(())
    }

    #[test]
    fn unsubscribe_token_round_trip_and_domain_separation() -> Result<(), AuthError> {
        let svc = AuthService::new(b"0123456789abcdef0123456789abcdef".to_vec(), false)?;
        let uid = Uuid::new_v4();
        let unsub_tok = svc.issue_unsubscribe_token(uid)?;
        assert_eq!(svc.verify_unsubscribe_token(&unsub_tok)?, uid);

        let tampered = format!("{unsub_tok}x");
        assert!(svc.verify_unsubscribe_token(&tampered).is_err());

        // Session tokens must never verify as unsubscribe tokens (or vice versa).
        let session_tok = svc.issue_token(uid, "maya@example.com")?;
        assert!(svc.verify_unsubscribe_token(&session_tok).is_err());
        assert!(svc.verify_token(&unsub_tok).is_err());
        Ok(())
    }

    #[test]
    fn email_normalization_and_validation() {
        assert_eq!(
            normalize_email("  Maya@Example.COM ").ok().as_deref(),
            Some("maya@example.com")
        );
        assert!(normalize_email("not-an-email").is_err());
        assert!(normalize_email("a@b").is_err());
        assert!(validate_password("short").is_err());
        assert!(validate_password("longenough").is_ok());
    }
}
