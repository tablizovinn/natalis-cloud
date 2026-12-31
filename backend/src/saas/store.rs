// SPDX-License-Identifier: AGPL-3.0-or-later

//! PostgreSQL persistence for SaaS users, monthly usage quotas, cloud chart vault,
//! and LLM reading cache (Phase 2A).

use crate::interpreter::AiTier;
use crate::interpreter::prompts::ReadingStyle;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

/// Email verification OTP lifetime (15 minutes).
pub const VERIFICATION_CODE_TTL_SECONDS: i64 = 15 * 60;
/// Maximum wrong guesses allowed before an OTP is locked out until resent.
pub const VERIFICATION_MAX_ATTEMPTS: i32 = 5;
/// Minimum cooldown between resending verification emails (60 seconds).
pub const VERIFICATION_RESEND_COOLDOWN_SECONDS: i64 = 60;

/// Outcome of validating a 6-digit email verification code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyCodeOutcome {
    Verified,
    InvalidCode { attempts_left: i32 },
    Expired,
    TooManyAttempts,
    NotFound,
}

/// Free-tier monthly AI Digest preview limit (Natal Section 1 only).
pub const FREE_MONTHLY_PREVIEWS: i32 = 1;
/// Free-tier monthly "Ask About This Chart" message limit.
pub const FREE_MONTHLY_ASKS: i32 = 2;
/// Free-tier maximum charts stored in the cloud vault.
pub const FREE_MAX_VAULT_CHARTS: i64 = 2;
/// Pro-tier monthly Deep Dive report soft-abuse cap.
pub const PRO_MONTHLY_REPORTS: i32 = 60;
/// Pro-tier monthly "Ask About This Chart" message limit.
pub const PRO_MONTHLY_ASKS: i32 = 200;

/// Domain errors for SaaS storage and quota checks.
#[derive(Debug, Error)]
pub enum SaasError {
    #[error("An account with that email already exists.")]
    EmailAlreadyExists,

    #[error("Pro subscription or Chart Pass credit required for this reading.")]
    ProRequired(String),

    #[error("Monthly quota exceeded: {0}")]
    QuotaExceeded(String),

    #[error(
        "Free vault limit reached ({FREE_MAX_VAULT_CHARTS} saved charts). Upgrade to Pro for unlimited cloud charts."
    )]
    VaultLimitReached,

    #[error("Saved chart not found.")]
    ChartNotFound,

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Internal user row loaded from PostgreSQL.
#[derive(Debug, Clone)]
pub struct UserRecord {
    pub id: Uuid,
    pub email: String,
    pub password_hash: Option<String>,
    pub display_name: String,
    pub tier: String,
    pub report_credits: i32,
    pub ask_credits: i32,
    pub email_verified: bool,
}

impl UserRecord {
    #[must_use]
    pub fn is_pro(&self) -> bool {
        self.tier == "pro"
    }

    #[must_use]
    pub fn to_public(&self) -> PublicUser {
        PublicUser {
            id: self.id,
            email: self.email.clone(),
            display_name: self.display_name.clone(),
            tier: self.tier.clone(),
            report_credits: self.report_credits,
            ask_credits: self.ask_credits,
            email_verified: self.email_verified,
        }
    }
}

/// Safe public user representation (never includes `password_hash`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicUser {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub tier: String,
    pub report_credits: i32,
    pub ask_credits: i32,
    pub email_verified: bool,
}

/// Current-month usage counters for a user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSnapshot {
    pub period_ym: String,
    pub free_previews_used: i32,
    pub pro_reports_used: i32,
    pub ask_messages_used: i32,
}

/// Effective tier limits exposed to the client UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierLimits {
    pub monthly_previews: i32,
    pub monthly_reports: i32,
    pub monthly_asks: i32,
    pub max_vault_charts: Option<i64>,
}

impl TierLimits {
    #[must_use]
    pub fn for_tier(tier: &str) -> Self {
        if tier == "pro" {
            Self {
                monthly_previews: 0,
                monthly_reports: PRO_MONTHLY_REPORTS,
                monthly_asks: PRO_MONTHLY_ASKS,
                max_vault_charts: None,
            }
        } else {
            Self {
                monthly_previews: FREE_MONTHLY_PREVIEWS,
                monthly_reports: 0,
                monthly_asks: FREE_MONTHLY_ASKS,
                max_vault_charts: Some(FREE_MAX_VAULT_CHARTS),
            }
        }
    }
}

/// Saved chart record stored in the user's cloud vault.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedChartRecord {
    pub id: Uuid,
    pub label: String,
    pub birth_input: Value,
    pub created_at: String,
    pub updated_at: String,
}

/// One cached reading section stored in `reading_cache.sections`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedSection {
    pub index: u8,
    pub id: String,
    pub title: String,
    pub text: String,
}

/// Cached multi-section reading fetched from PostgreSQL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedReading {
    pub cache_key: String,
    pub engine: String,
    pub model: String,
    pub sections: Vec<CachedSection>,
}

/// Authorization outcome determining which LLM model tier to invoke and which counter to charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiAccessDecision {
    pub tier_to_route: AiTier,
    pub consume_credit: bool,
    pub is_free_preview: bool,
}

/// Current UTC billing period string (`YYYY-MM`).
#[must_use]
pub fn current_period_ym() -> String {
    let dt = jiff::tz::TimeZone::UTC.to_datetime(Timestamp::now());
    format!("{:04}-{:02}", dt.year(), dt.month())
}

/// Insert a new email/password user account on the Free tier, applying any monthly quota carryover.
pub async fn create_user(
    pool: &PgPool,
    email: &str,
    canonical_email: &str,
    password_hash: &str,
    display_name: &str,
    email_verified: bool,
    email_hmac: &str,
) -> Result<UserRecord, SaasError> {
    let id = Uuid::new_v4();
    let mut tx = pool.begin().await?;
    let res = sqlx::query(
        "INSERT INTO users \
         (id, email, canonical_email, password_hash, display_name, tier, email_verified, terms_accepted_at) \
         VALUES ($1, $2, $3, $4, $5, 'free', $6, NOW()) \
         RETURNING id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified",
    )
    .bind(id)
    .bind(email)
    .bind(canonical_email)
    .bind(password_hash)
    .bind(display_name.trim())
    .bind(email_verified)
    .fetch_one(&mut *tx)
    .await;

    let user = match res {
        Ok(row) => row_to_user(&row),
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
            return Err(SaasError::EmailAlreadyExists);
        }
        Err(other) => return Err(SaasError::Database(other)),
    };

    apply_quota_carryover_tx(&mut tx, user.id, email_hmac).await?;
    tx.commit().await?;
    Ok(user)
}

/// Find, link, or create a verified Google OAuth 2.0 user atomically (applying quota carryover on create).
pub async fn upsert_google_user(
    pool: &PgPool,
    google_sub: &str,
    email: &str,
    canonical_email: &str,
    display_name: &str,
    email_hmac: &str,
) -> Result<UserRecord, SaasError> {
    let mut tx = pool.begin().await?;

    // 1. Existing user linked by google_sub.
    if let Some(row) = sqlx::query(
        "SELECT id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified \
         FROM users WHERE google_sub = $1",
    )
    .bind(google_sub)
    .fetch_optional(&mut *tx)
    .await?
    {
        let existing = row_to_user(&row);
        let updated = sqlx::query(
            "UPDATE users SET \
                 email_verified = TRUE, \
                 display_name = CASE WHEN display_name = '' THEN $2 ELSE display_name END, \
                 updated_at = NOW() \
             WHERE id = $1 \
             RETURNING id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified",
        )
        .bind(existing.id)
        .bind(display_name.trim())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(row_to_user(&updated));
    }

    // 2. Existing user with matching canonical email -> link google_sub and mark verified.
    if let Some(row) = sqlx::query(
        "SELECT id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified \
         FROM users WHERE canonical_email = $1 OR email = $2 \
         LIMIT 1",
    )
    .bind(canonical_email)
    .bind(email)
    .fetch_optional(&mut *tx)
    .await?
    {
        let existing = row_to_user(&row);
        let updated = sqlx::query(
            "UPDATE users SET \
                 google_sub = $2, \
                 email_verified = TRUE, \
                 display_name = CASE WHEN display_name = '' THEN $3 ELSE display_name END, \
                 updated_at = NOW() \
             WHERE id = $1 \
             RETURNING id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified",
        )
        .bind(existing.id)
        .bind(google_sub)
        .bind(display_name.trim())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(row_to_user(&updated));
    }

    // 3. Brand-new Google user -> create verified account + apply monthly quota carryover.
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO users \
         (id, email, canonical_email, password_hash, google_sub, display_name, tier, email_verified, terms_accepted_at) \
         VALUES ($1, $2, $3, NULL, $4, $5, 'free', TRUE, NOW()) \
         RETURNING id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified",
    )
    .bind(id)
    .bind(email)
    .bind(canonical_email)
    .bind(google_sub)
    .bind(display_name.trim())
    .fetch_one(&mut *tx)
    .await?;

    let user = row_to_user(&inserted);
    apply_quota_carryover_tx(&mut tx, user.id, email_hmac).await?;
    tx.commit().await?;
    Ok(user)
}

async fn apply_quota_carryover_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    email_hmac: &str,
) -> Result<(), sqlx::Error> {
    let period = current_period_ym();
    let row = sqlx::query(
        "SELECT free_previews_used, ask_messages_used \
         FROM quota_carryover \
         WHERE email_hmac = $1 AND period_ym = $2",
    )
    .bind(email_hmac)
    .bind(&period)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some(r) = row {
        let previews: i32 = r.get("free_previews_used");
        let asks: i32 = r.get("ask_messages_used");
        if previews > 0 || asks > 0 {
            sqlx::query(
                "INSERT INTO usage_ledger (user_id, period_ym, free_previews_used, ask_messages_used) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (user_id, period_ym) DO UPDATE SET \
                     free_previews_used = GREATEST(usage_ledger.free_previews_used, EXCLUDED.free_previews_used), \
                     ask_messages_used = GREATEST(usage_ledger.ask_messages_used, EXCLUDED.ask_messages_used), \
                     updated_at = NOW()",
            )
            .bind(user_id)
            .bind(&period)
            .bind(previews)
            .bind(asks)
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}

/// Permanently delete a user account while preserving only zero-PII monthly free-quota usage counters.
pub async fn delete_user(pool: &PgPool, user_id: Uuid, email_hmac: &str) -> Result<(), SaasError> {
    let period = current_period_ym();
    let mut tx = pool.begin().await?;

    if let Some(row) = sqlx::query(
        "SELECT free_previews_used, ask_messages_used \
         FROM usage_ledger \
         WHERE user_id = $1 AND period_ym = $2",
    )
    .bind(user_id)
    .bind(&period)
    .fetch_optional(&mut *tx)
    .await?
    {
        let previews: i32 = row.get("free_previews_used");
        let asks: i32 = row.get("ask_messages_used");
        if previews > 0 || asks > 0 {
            sqlx::query(
                "INSERT INTO quota_carryover (email_hmac, period_ym, free_previews_used, ask_messages_used) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (email_hmac, period_ym) DO UPDATE SET \
                     free_previews_used = GREATEST(quota_carryover.free_previews_used, EXCLUDED.free_previews_used), \
                     ask_messages_used = GREATEST(quota_carryover.ask_messages_used, EXCLUDED.ask_messages_used), \
                     updated_at = NOW()",
            )
            .bind(email_hmac)
            .bind(&period)
            .bind(previews)
            .bind(asks)
            .execute(&mut *tx)
            .await?;
        }
    }

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Upsert a fresh hashed 6-digit email verification code for `user_id`.
pub async fn store_verification_code(
    pool: &PgPool,
    user_id: Uuid,
    code_hash: &str,
    ttl_seconds: i64,
) -> Result<(), SaasError> {
    sqlx::query(
        "INSERT INTO email_verification_codes (user_id, code_hash, attempts, expires_at, last_sent_at) \
         VALUES ($1, $2, 0, NOW() + make_interval(secs => $3::double precision), NOW()) \
         ON CONFLICT (user_id) DO UPDATE SET \
             code_hash = EXCLUDED.code_hash, \
             attempts = 0, \
             expires_at = EXCLUDED.expires_at, \
             last_sent_at = NOW()",
    )
    .bind(user_id)
    .bind(code_hash)
    .bind(ttl_seconds as f64)
    .execute(pool)
    .await?;
    Ok(())
}

/// Return remaining resend cooldown seconds (`0` if allowed to send now).
pub async fn verification_resend_cooldown_remaining(
    pool: &PgPool,
    user_id: Uuid,
    cooldown_secs: i64,
) -> Result<i64, SaasError> {
    let row = sqlx::query(
        "SELECT GREATEST(0, CEIL($2::double precision - EXTRACT(EPOCH FROM (NOW() - last_sent_at))))::BIGINT AS remaining \
         FROM email_verification_codes \
         WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(cooldown_secs as f64)
    .fetch_optional(pool)
    .await?;

    Ok(row.map_or(0, |r| r.get::<i64, _>("remaining")))
}

/// Validate a hashed 6-digit email verification code in constant time and mark the user verified.
pub async fn verify_user_email_code(
    pool: &PgPool,
    user_id: Uuid,
    code_hash: &str,
) -> Result<VerifyCodeOutcome, SaasError> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query(
        "SELECT code_hash, attempts, (expires_at < NOW()) AS expired \
         FROM email_verification_codes \
         WHERE user_id = $1 \
         FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        tx.commit().await?;
        return Ok(VerifyCodeOutcome::NotFound);
    };

    let stored_hash: String = row.get("code_hash");
    let attempts: i32 = row.get("attempts");
    let expired: bool = row.get("expired");

    if attempts >= VERIFICATION_MAX_ATTEMPTS {
        tx.commit().await?;
        return Ok(VerifyCodeOutcome::TooManyAttempts);
    }
    if expired {
        tx.commit().await?;
        return Ok(VerifyCodeOutcome::Expired);
    }

    let matches = stored_hash.len() == code_hash.len()
        && bool::from(stored_hash.as_bytes().ct_eq(code_hash.as_bytes()));

    if matches {
        sqlx::query("UPDATE users SET email_verified = TRUE, updated_at = NOW() WHERE id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM email_verification_codes WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(VerifyCodeOutcome::Verified);
    }

    let new_attempts = attempts + 1;
    sqlx::query("UPDATE email_verification_codes SET attempts = $2 WHERE user_id = $1")
        .bind(user_id)
        .bind(new_attempts)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    if new_attempts >= VERIFICATION_MAX_ATTEMPTS {
        Ok(VerifyCodeOutcome::TooManyAttempts)
    } else {
        Ok(VerifyCodeOutcome::InvalidCode {
            attempts_left: VERIFICATION_MAX_ATTEMPTS - new_attempts,
        })
    }
}

/// Look up a user by normalized email.
pub async fn find_user_by_email(
    pool: &PgPool,
    email: &str,
) -> Result<Option<UserRecord>, SaasError> {
    let row = sqlx::query(
        "SELECT id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified \
         FROM users WHERE email = $1",
    )
    .bind(email)
    .fetch_optional(pool)
    .await?;
    Ok(row.as_ref().map(row_to_user))
}

/// Look up a user by UUID.
pub async fn find_user_by_id(pool: &PgPool, id: Uuid) -> Result<Option<UserRecord>, SaasError> {
    let row = sqlx::query(
        "SELECT id, email, password_hash, display_name, tier, report_credits, ask_credits, email_verified \
         FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.as_ref().map(row_to_user))
}

fn row_to_user(row: &sqlx::postgres::PgRow) -> UserRecord {
    UserRecord {
        id: row.get("id"),
        email: row.get("email"),
        password_hash: row.get("password_hash"),
        display_name: row.get("display_name"),
        tier: row.get("tier"),
        report_credits: row.get("report_credits"),
        ask_credits: row.get("ask_credits"),
        email_verified: row.get("email_verified"),
    }
}

/// Fetch or initialize the current-month usage ledger row for `user_id`.
pub async fn get_or_create_usage(
    pool: &PgPool,
    user_id: Uuid,
    period_ym: &str,
) -> Result<UsageSnapshot, SaasError> {
    sqlx::query(
        "INSERT INTO usage_ledger (user_id, period_ym) \
         VALUES ($1, $2) ON CONFLICT (user_id, period_ym) DO NOTHING",
    )
    .bind(user_id)
    .bind(period_ym)
    .execute(pool)
    .await?;

    let row = sqlx::query(
        "SELECT period_ym, free_previews_used, pro_reports_used, ask_messages_used \
         FROM usage_ledger WHERE user_id = $1 AND period_ym = $2",
    )
    .bind(user_id)
    .bind(period_ym)
    .fetch_one(pool)
    .await?;

    Ok(UsageSnapshot {
        period_ym: row.get("period_ym"),
        free_previews_used: row.get("free_previews_used"),
        pro_reports_used: row.get("pro_reports_used"),
        ask_messages_used: row.get("ask_messages_used"),
    })
}

/// Check entitlement and quota for a chart reading request (does NOT mutate usage counters).
pub async fn authorize_ai_reading(
    pool: &PgPool,
    user: &UserRecord,
    period_ym: &str,
    engine: &str,
    style: ReadingStyle,
    section_index: Option<u8>,
) -> Result<AiAccessDecision, SaasError> {
    let usage = get_or_create_usage(pool, user.id, period_ym).await?;

    if user.is_pro() {
        if usage.pro_reports_used >= PRO_MONTHLY_REPORTS {
            return Err(SaasError::QuotaExceeded(format!(
                "You have used all {PRO_MONTHLY_REPORTS} Pro readings for {period_ym}."
            )));
        }
        return Ok(AiAccessDecision {
            tier_to_route: AiTier::Pro,
            consume_credit: false,
            is_free_preview: false,
        });
    }

    let is_free_digest_preview =
        engine == "natal" && style == ReadingStyle::Digest && section_index == Some(1);

    if is_free_digest_preview {
        if usage.free_previews_used < FREE_MONTHLY_PREVIEWS {
            return Ok(AiAccessDecision {
                tier_to_route: AiTier::Free,
                consume_credit: false,
                is_free_preview: true,
            });
        }
        if user.report_credits > 0 {
            return Ok(AiAccessDecision {
                tier_to_route: AiTier::Pro,
                consume_credit: true,
                is_free_preview: false,
            });
        }
        return Err(SaasError::QuotaExceeded(format!(
            "Free tier includes {FREE_MONTHLY_PREVIEWS} AI Digest preview per month. \
             Upgrade to Natalis Pro or buy a Chart Pass to continue."
        )));
    }

    if user.report_credits > 0 {
        return Ok(AiAccessDecision {
            tier_to_route: AiTier::Pro,
            consume_credit: true,
            is_free_preview: false,
        });
    }

    Err(SaasError::ProRequired(format!(
        "Full Deep Dive and {engine} AI readings require Natalis Pro or a Chart Pass credit."
    )))
}

/// Check entitlement and quota for an "Ask About This Chart" request (does NOT mutate counters).
pub async fn authorize_ai_ask(
    pool: &PgPool,
    user: &UserRecord,
    period_ym: &str,
) -> Result<AiAccessDecision, SaasError> {
    let usage = get_or_create_usage(pool, user.id, period_ym).await?;

    if user.is_pro() {
        if usage.ask_messages_used >= PRO_MONTHLY_ASKS {
            return Err(SaasError::QuotaExceeded(format!(
                "You have used all {PRO_MONTHLY_ASKS} Pro Q&A messages for {period_ym}."
            )));
        }
        return Ok(AiAccessDecision {
            tier_to_route: AiTier::Pro,
            consume_credit: false,
            is_free_preview: false,
        });
    }

    if usage.ask_messages_used < FREE_MONTHLY_ASKS {
        return Ok(AiAccessDecision {
            tier_to_route: AiTier::Free,
            consume_credit: false,
            is_free_preview: false,
        });
    }

    if user.ask_credits > 0 {
        return Ok(AiAccessDecision {
            tier_to_route: AiTier::Pro,
            consume_credit: true,
            is_free_preview: false,
        });
    }

    Err(SaasError::QuotaExceeded(format!(
        "Free tier includes {FREE_MONTHLY_ASKS} AI Q&A questions per month. \
         Upgrade to Natalis Pro or buy a Chart Pass to continue."
    )))
}

/// Persist usage increment after a non-cached upstream AI reading stream opens cleanly.
pub async fn record_reading_usage(
    pool: &PgPool,
    user_id: Uuid,
    period_ym: &str,
    decision: AiAccessDecision,
) -> Result<(), SaasError> {
    if decision.consume_credit {
        sqlx::query(
            "UPDATE users SET report_credits = GREATEST(report_credits - 1, 0), updated_at = NOW() \
             WHERE id = $1",
        )
        .bind(user_id)
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO usage_ledger (user_id, period_ym, pro_reports_used, updated_at) \
             VALUES ($1, $2, 1, NOW()) \
             ON CONFLICT (user_id, period_ym) \
             DO UPDATE SET pro_reports_used = usage_ledger.pro_reports_used + 1, updated_at = NOW()",
        )
        .bind(user_id)
        .bind(period_ym)
        .execute(pool)
        .await?;
    } else if decision.is_free_preview {
        sqlx::query(
            "INSERT INTO usage_ledger (user_id, period_ym, free_previews_used, updated_at) \
             VALUES ($1, $2, 1, NOW()) \
             ON CONFLICT (user_id, period_ym) \
             DO UPDATE SET free_previews_used = usage_ledger.free_previews_used + 1, updated_at = NOW()",
        )
        .bind(user_id)
        .bind(period_ym)
        .execute(pool)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO usage_ledger (user_id, period_ym, pro_reports_used, updated_at) \
             VALUES ($1, $2, 1, NOW()) \
             ON CONFLICT (user_id, period_ym) \
             DO UPDATE SET pro_reports_used = usage_ledger.pro_reports_used + 1, updated_at = NOW()",
        )
        .bind(user_id)
        .bind(period_ym)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Persist usage increment after an upstream Q&A stream opens cleanly.
pub async fn record_ask_usage(
    pool: &PgPool,
    user_id: Uuid,
    period_ym: &str,
    decision: AiAccessDecision,
) -> Result<(), SaasError> {
    if decision.consume_credit {
        sqlx::query(
            "UPDATE users SET ask_credits = GREATEST(ask_credits - 1, 0), updated_at = NOW() \
             WHERE id = $1",
        )
        .bind(user_id)
        .execute(pool)
        .await?;
    }
    sqlx::query(
        "INSERT INTO usage_ledger (user_id, period_ym, ask_messages_used, updated_at) \
         VALUES ($1, $2, 1, NOW()) \
         ON CONFLICT (user_id, period_ym) \
         DO UPDATE SET ask_messages_used = usage_ledger.ask_messages_used + 1, updated_at = NOW()",
    )
    .bind(user_id)
    .bind(period_ym)
    .execute(pool)
    .await?;
    Ok(())
}

/// List all charts saved by `user_id`, most recently updated first.
pub async fn list_saved_charts(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<SavedChartRecord>, SaasError> {
    let rows = sqlx::query(
        "SELECT id, label, birth_input, created_at::TEXT AS created_at, updated_at::TEXT AS updated_at \
         FROM saved_charts WHERE user_id = $1 ORDER BY updated_at DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| SavedChartRecord {
            id: r.get("id"),
            label: r.get("label"),
            birth_input: r.get("birth_input"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

/// Count saved charts for `user_id`.
pub async fn count_saved_charts(pool: &PgPool, user_id: Uuid) -> Result<i64, SaasError> {
    let row = sqlx::query("SELECT COUNT(*)::BIGINT AS total FROM saved_charts WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(row.get("total"))
}

/// Save a chart into the user's cloud vault, enforcing the Free tier cap (`FREE_MAX_VAULT_CHARTS`)
/// atomically inside a transaction with a per-user `FOR UPDATE` row lock to prevent concurrent bypasses.
pub async fn create_saved_chart(
    pool: &PgPool,
    user: &UserRecord,
    label: &str,
    birth_input: &Value,
) -> Result<SavedChartRecord, SaasError> {
    let mut tx = pool.begin().await?;

    let user_row = sqlx::query("SELECT tier FROM users WHERE id = $1 FOR UPDATE")
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?;

    let tier: String = match user_row {
        Some(row) => row.get("tier"),
        None => user.tier.clone(),
    };

    if tier != "pro" {
        let count_row =
            sqlx::query("SELECT COUNT(*)::BIGINT AS total FROM saved_charts WHERE user_id = $1")
                .bind(user.id)
                .fetch_one(&mut *tx)
                .await?;
        let count: i64 = count_row.get("total");
        if count >= FREE_MAX_VAULT_CHARTS {
            return Err(SaasError::VaultLimitReached);
        }
    }

    let id = Uuid::new_v4();
    let row = sqlx::query(
        "INSERT INTO saved_charts (id, user_id, label, birth_input) \
         VALUES ($1, $2, $3, $4) \
         RETURNING id, label, birth_input, created_at::TEXT AS created_at, updated_at::TEXT AS updated_at",
    )
    .bind(id)
    .bind(user.id)
    .bind(label.trim())
    .bind(birth_input)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(SavedChartRecord {
        id: row.get("id"),
        label: row.get("label"),
        birth_input: row.get("birth_input"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

/// Delete a saved chart owned by `user_id`.
pub async fn delete_saved_chart(
    pool: &PgPool,
    user_id: Uuid,
    chart_id: Uuid,
) -> Result<(), SaasError> {
    let res = sqlx::query("DELETE FROM saved_charts WHERE id = $1 AND user_id = $2")
        .bind(chart_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(SaasError::ChartNotFound);
    }
    Ok(())
}

/// Compute a deterministic SHA-256 reading cache key from `(engine, model, canonical_payload)`.
#[must_use]
pub fn compute_reading_cache_key(engine: &str, model: &str, canonical_payload: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"natalis-reading-cache-v2:");
    hasher.update(engine.as_bytes());
    hasher.update(b":");
    hasher.update(model.as_bytes());
    hasher.update(b":");
    let serialized = serde_json::to_string(canonical_payload).unwrap_or_default();
    hasher.update(serialized.as_bytes());
    hex::encode(hasher.finalize())
}

/// Retrieve a cached reading and increment `hit_count` if found.
pub async fn get_cached_reading(
    pool: &PgPool,
    cache_key: &str,
) -> Result<Option<CachedReading>, SaasError> {
    let row = sqlx::query(
        "UPDATE reading_cache \
         SET hit_count = hit_count + 1, last_accessed_at = NOW() \
         WHERE cache_key = $1 \
         RETURNING cache_key, engine, model, sections",
    )
    .bind(cache_key)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let sections_val: Value = row.get("sections");
    let sections: Vec<CachedSection> = serde_json::from_value(sections_val).unwrap_or_default();
    if sections.is_empty() {
        return Ok(None);
    }

    Ok(Some(CachedReading {
        cache_key: row.get("cache_key"),
        engine: row.get("engine"),
        model: row.get("model"),
        sections,
    }))
}

/// Insert or refresh a completed reading inside `reading_cache`.
pub async fn save_cached_reading(
    pool: &PgPool,
    cache_key: &str,
    engine: &str,
    model: &str,
    sections: &[CachedSection],
) -> Result<(), SaasError> {
    let sections_val = serde_json::to_value(sections).unwrap_or_else(|_| Value::Array(Vec::new()));
    sqlx::query(
        "INSERT INTO reading_cache (cache_key, engine, model, sections) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (cache_key) DO UPDATE \
         SET model = EXCLUDED.model, sections = EXCLUDED.sections, last_accessed_at = NOW()",
    )
    .bind(cache_key)
    .bind(engine)
    .bind(model)
    .bind(sections_val)
    .execute(pool)
    .await?;
    Ok(())
}
