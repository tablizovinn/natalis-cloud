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
use thiserror::Error;
use uuid::Uuid;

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

/// Insert a new email/password user account on the Free tier.
pub async fn create_user(
    pool: &PgPool,
    email: &str,
    password_hash: &str,
    display_name: &str,
) -> Result<UserRecord, SaasError> {
    let id = Uuid::new_v4();
    let res = sqlx::query(
        "INSERT INTO users (id, email, password_hash, display_name, tier, terms_accepted_at) \
         VALUES ($1, $2, $3, $4, 'free', NOW()) \
         RETURNING id, email, password_hash, display_name, tier, report_credits, ask_credits",
    )
    .bind(id)
    .bind(email)
    .bind(password_hash)
    .bind(display_name.trim())
    .fetch_one(pool)
    .await;

    match res {
        Ok(row) => Ok(row_to_user(&row)),
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
            Err(SaasError::EmailAlreadyExists)
        }
        Err(other) => Err(SaasError::Database(other)),
    }
}

/// Permanently delete a user account (cascading vault charts, usage ledger, subscriptions, and alert prefs).
pub async fn delete_user(pool: &PgPool, user_id: Uuid) -> Result<(), SaasError> {
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Look up a user by normalized email.
pub async fn find_user_by_email(
    pool: &PgPool,
    email: &str,
) -> Result<Option<UserRecord>, SaasError> {
    let row = sqlx::query(
        "SELECT id, email, password_hash, display_name, tier, report_credits, ask_credits \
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
        "SELECT id, email, password_hash, display_name, tier, report_credits, ask_credits \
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
    hasher.update(b"natalis-reading-cache-v1:");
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
