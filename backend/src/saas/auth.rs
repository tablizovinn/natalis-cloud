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
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Cookie name storing the signed HttpOnly session token.
pub const SESSION_COOKIE_NAME: &str = "natalis_session";
/// Default session lifetime: 30 days.
pub const SESSION_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;
/// Cookie name storing the signed CSRF state nonce for Google OAuth 2.0.
pub const OAUTH_STATE_COOKIE_NAME: &str = "natalis_oauth_state";
/// Lifetime of the Google OAuth 2.0 state cookie (10 minutes).
pub const OAUTH_STATE_TTL_SECONDS: i64 = 600;

/// Curated list of disposable/burner email domains blocked on signup.
const DISPOSABLE_EMAIL_DOMAINS: &[&str] = &[
    "mailinator.com",
    "guerrillamail.com",
    "guerrillamailblock.com",
    "sharklasers.com",
    "grr.la",
    "tempmail.com",
    "temp-mail.org",
    "temp-mail.io",
    "10minutemail.com",
    "10minutemail.net",
    "yopmail.com",
    "yopmail.fr",
    "trashmail.com",
    "trashmail.net",
    "getnada.com",
    "nada.email",
    "dispostable.com",
    "maildrop.cc",
    "mohmal.com",
    "fakeinbox.com",
    "mintemail.com",
    "throwawaymail.com",
    "emailondeck.com",
    "burnermail.io",
    "mailnesia.com",
    "tempmailo.com",
    "minuteinbox.com",
    "guerrillamail.org",
    "guerrillamail.net",
    "guerrillamail.de",
    "spam4.me",
    "mytemp.email",
    "harakirimail.com",
    "mailcatch.com",
    "tempail.com",
    "emailfake.com",
    "crazymailing.com",
    "inboxbear.com",
    "dropmail.me",
    "moakt.com",
    "tmailor.com",
];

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

    /// Issue a signed, domain-separated CSRF state token for Google OAuth 2.0 (`10m` TTL).
    pub fn issue_oauth_state(&self) -> Result<String, AuthError> {
        let mut nonce = [0_u8; 16];
        OsRng.fill_bytes(&mut nonce);
        let exp = Timestamp::now().as_second() + OAUTH_STATE_TTL_SECONDS;
        let payload = format!("{}.{exp}", hex::encode(nonce));
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload.as_bytes());
        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| AuthError::SigningFailed)?;
        mac.update(b"oauth:");
        mac.update(payload_b64.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        Ok(format!("{payload_b64}.{sig_b64}"))
    }

    /// Verify a signed Google OAuth 2.0 CSRF state token in constant time.
    pub fn verify_oauth_state(&self, state: &str) -> Result<(), AuthError> {
        let (payload_b64, sig_b64) = state.split_once('.').ok_or(AuthError::InvalidToken)?;
        if payload_b64.is_empty() || sig_b64.is_empty() || sig_b64.contains('.') {
            return Err(AuthError::InvalidToken);
        }
        let sig_bytes = URL_SAFE_NO_PAD
            .decode(sig_b64)
            .map_err(|_| AuthError::InvalidToken)?;
        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| AuthError::SigningFailed)?;
        mac.update(b"oauth:");
        mac.update(payload_b64.as_bytes());
        let expected = mac.finalize().into_bytes();
        if sig_bytes.len() != expected.len() || expected.ct_eq(&sig_bytes).unwrap_u8() != 1 {
            return Err(AuthError::InvalidToken);
        }
        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| AuthError::InvalidToken)?;
        let payload_str =
            std::str::from_utf8(&payload_bytes).map_err(|_| AuthError::InvalidToken)?;
        let (_, exp_str) = payload_str.split_once('.').ok_or(AuthError::InvalidToken)?;
        let exp: i64 = exp_str.parse().map_err(|_| AuthError::InvalidToken)?;
        if exp <= Timestamp::now().as_second() {
            return Err(AuthError::InvalidToken);
        }
        Ok(())
    }

    /// Build the `HttpOnly`, `SameSite=Lax` cookie storing the OAuth CSRF state nonce.
    #[must_use]
    pub fn build_oauth_state_cookie(&self, state: &str) -> String {
        let secure = if self.cookie_secure { "; Secure" } else { "" };
        format!(
            "{OAUTH_STATE_COOKIE_NAME}={state}; HttpOnly; Path=/api/v1/auth/google; SameSite=Lax; Max-Age={OAUTH_STATE_TTL_SECONDS}{secure}"
        )
    }

    /// Build a clearing cookie header value for the OAuth CSRF state nonce.
    #[must_use]
    pub fn build_clear_oauth_state_cookie(&self) -> String {
        let secure = if self.cookie_secure { "; Secure" } else { "" };
        format!(
            "{OAUTH_STATE_COOKIE_NAME}=; HttpOnly; Path=/api/v1/auth/google; SameSite=Lax; Max-Age=0{secure}"
        )
    }

    /// Compute a keyed HMAC-SHA256 hex digest of a canonical email for zero-PII quota carryover.
    #[must_use]
    pub fn hmac_canonical_email(&self, canonical_email: &str) -> String {
        let Ok(mut mac) = HmacSha256::new_from_slice(&self.secret) else {
            return hex::encode(Sha256::digest(canonical_email.as_bytes()));
        };
        mac.update(b"quota:");
        mac.update(canonical_email.trim().to_ascii_lowercase().as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }
}

/// Extract a named cookie value from the HTTP `Cookie` header.
#[must_use]
pub fn extract_cookie_value(headers: &HeaderMap, cookie_name: &str) -> Option<String> {
    let cookie_hdr = headers
        .get(axum::http::header::COOKIE)
        .and_then(|v| v.to_str().ok())?;
    let prefix = format!("{cookie_name}=");
    for part in cookie_hdr.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&prefix)
            && !val.is_empty()
        {
            return Some(val.to_string());
        }
    }
    None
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

    extract_cookie_value(headers, SESSION_COOKIE_NAME)
}

/// Normalize an email into its anti-alias canonical form:
/// - Strips `+tag` suffixes from the local part across all domains.
/// - For Gmail (`gmail.com` / `googlemail.com`), strips dots `.` and maps `googlemail.com` -> `gmail.com`.
#[must_use]
pub fn canonicalize_email(normalized_email: &str) -> String {
    let clean = normalized_email.trim().to_ascii_lowercase();
    let Some((local, domain)) = clean.split_once('@') else {
        return clean;
    };
    let without_plus = local.split_once('+').map_or(local, |(base, _)| base);
    if domain == "gmail.com" || domain == "googlemail.com" {
        let no_dots: String = without_plus.chars().filter(|c| *c != '.').collect();
        return format!("{no_dots}@gmail.com");
    }
    format!("{without_plus}@{domain}")
}

/// Return `true` when the normalized email belongs to a known disposable/burner provider.
#[must_use]
pub fn is_disposable_email_domain(normalized_email: &str) -> bool {
    let clean = normalized_email.trim().to_ascii_lowercase();
    let Some((_, domain)) = clean.split_once('@') else {
        return false;
    };
    DISPOSABLE_EMAIL_DOMAINS
        .iter()
        .any(|blocked| domain == *blocked || domain.ends_with(&format!(".{blocked}")))
}

/// Generate a cryptographically random 6-digit numeric email verification code (`100000..=999999`).
#[must_use]
pub fn generate_verification_code() -> String {
    let mut bytes = [0_u8; 4];
    OsRng.fill_bytes(&mut bytes);
    let raw = u32::from_le_bytes(bytes);
    let code = (raw % 900_000) + 100_000;
    format!("{code:06}")
}

/// Hash a 6-digit email verification code bound to `user_id`.
#[must_use]
pub fn hash_verification_code(user_id: Uuid, code: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("verify:{user_id}:{}", code.trim()).as_bytes());
    hex::encode(hasher.finalize())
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

    #[test]
    fn email_canonicalization_blocks_gmail_dot_and_plus_aliases() {
        assert_eq!(canonicalize_email("j.doe+test@gmail.com"), "jdoe@gmail.com");
        assert_eq!(
            canonicalize_email("j.d.o.e+spam@googlemail.com"),
            "jdoe@gmail.com"
        );
        assert_eq!(
            canonicalize_email("alex.smith+alt@example.com"),
            "alex.smith@example.com"
        );
    }

    #[test]
    fn disposable_domains_and_subdomains_are_detected() {
        assert!(is_disposable_email_domain("abc@mailinator.com"));
        assert!(is_disposable_email_domain("abc@sub.yopmail.com"));
        assert!(!is_disposable_email_domain("abc@gmail.com"));
        assert!(!is_disposable_email_domain("abc@proton.me"));
    }

    #[test]
    fn oauth_state_round_trip_and_code_format() -> Result<(), AuthError> {
        let svc = AuthService::new(b"0123456789abcdef0123456789abcdef".to_vec(), false)?;
        let state = svc.issue_oauth_state()?;
        svc.verify_oauth_state(&state)?;
        assert!(svc.verify_oauth_state(&format!("{state}x")).is_err());

        let uid = Uuid::new_v4();
        let code = generate_verification_code();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(
            hash_verification_code(uid, &code),
            hash_verification_code(uid, &format!(" {code} "))
        );
        assert_ne!(
            hash_verification_code(uid, &code),
            hash_verification_code(Uuid::new_v4(), &code)
        );
        Ok(())
    }
}
