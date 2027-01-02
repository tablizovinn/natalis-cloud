// SPDX-License-Identifier: AGPL-3.0-or-later

//! Founder Admin Dashboard & zero-PII analytics endpoints:
//! - `POST /api/v1/analytics/event`            — Allowlisted anonymous client event counter
//! - `GET  /api/v1/admin/overview`             — KPI totals, MRR vs AI spend, funnel, 14d activity
//! - `GET  /api/v1/admin/users`                — Safe user & subscription search
//! - `POST /api/v1/admin/users/{id}/action`    — Comp Pro, revoke, credits, quota reset, verify
//! - `GET  /api/v1/admin/billing-events`       — Recent billing webhooks & subscriptions audit log

use crate::api::billing::BillingRuntime;
use crate::api::saas::{AuthRuntime, require_user};
use crate::api::telemetry::{ApiTelemetry, TelemetryErrorEntry, utc_now_rfc3339};
use crate::api::{ApiError, AppState};
use crate::interpreter::{LlmTelemetrySnapshot, OpenRouterKeyProbe, QueueSnapshot};
use crate::saas::analytics::{is_allowed_client_event, record_daily_event};
use crate::saas::billing::{CHART_PASS_ASK_CREDITS, CHART_PASS_REPORT_CREDITS};
use crate::saas::store::{UserRecord, current_period_ym};
use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::info;
use uuid::Uuid;

const VOLUME_BUDGET_MB: f64 = 500.0;
const DB_WARN_DISK_MB: f64 = 350.0;
const DB_FAIL_DISK_MB: f64 = 430.0;
const DB_WARN_WAL_MB: f64 = 120.0;
const DB_WARN_PING_MS: u64 = 250;
const OPENROUTER_WARN_REMAINING_USD: f64 = 2.0;
const OPENROUTER_CACHE_TTL_SECS: u64 = 15;
const BYTES_PER_MB: f64 = 1024.0 * 1024.0;

// Conservative per-call cost estimates for unit economics visibility (USD).
const EST_FREE_PREVIEW_COST_USD: f64 = 0.0015;
const EST_PRO_REPORT_COST_USD: f64 = 0.0070;
const EST_ASK_MESSAGE_COST_USD: f64 = 0.0015;
const PRO_MONTHLY_PRICE_USD: f64 = 9.99;
const PRO_YEARLY_MRR_USD: f64 = 79.0 / 12.0;

#[derive(Debug, Deserialize)]
pub struct ClientAnalyticsEventRequest {
    pub event: String,
}

#[derive(Debug, Serialize)]
pub struct AdminOverviewResponse {
    pub environment: &'static str,
    pub period_ym: String,
    pub users: AdminUsersStats,
    pub billing: AdminBillingStats,
    pub ai: AdminAiStats,
    pub platform: AdminPlatformStats,
    pub funnel_30d: BTreeMap<String, i64>,
    pub daily_series_14d: Vec<AdminDailyPoint>,
    pub config: AdminConfigStatus,
}

#[derive(Debug, Serialize)]
pub struct AdminUsersStats {
    pub total: i64,
    pub verified: i64,
    pub unverified: i64,
    pub pro_tier: i64,
    pub free_tier: i64,
    pub new_today: i64,
    pub new_7d: i64,
    pub new_30d: i64,
}

#[derive(Debug, Serialize)]
pub struct AdminBillingStats {
    pub active_monthly: i64,
    pub active_yearly: i64,
    pub comp_pro: i64,
    pub cancelled_active: i64,
    pub past_due: i64,
    pub expired: i64,
    pub chart_passes_total: i64,
    pub estimated_mrr_usd: f64,
}

#[derive(Debug, Serialize)]
pub struct AdminAiStats {
    pub free_previews_month: i64,
    pub pro_reports_month: i64,
    pub ask_messages_month: i64,
    pub cached_readings_total: i64,
    pub estimated_ai_cost_usd: f64,
    pub estimated_net_margin_usd: f64,
}

#[derive(Debug, Serialize)]
pub struct AdminPlatformStats {
    pub saved_charts_total: i64,
    pub transit_alerts_enabled: i64,
}

#[derive(Debug, Serialize)]
pub struct AdminDailyPoint {
    pub day: String,
    pub charts: i64,
    pub ai_calls: i64,
    pub signups: i64,
    pub checkouts: i64,
}

#[derive(Debug, Serialize)]
pub struct AdminConfigStatus {
    pub billing_configured: bool,
    pub billing_environment: String,
    pub turnstile_enabled: bool,
    pub google_oauth_enabled: bool,
    pub email_verification_required: bool,
    pub alerts_email_configured: bool,
    pub robots_noindex: bool,
}

#[derive(Debug, Deserialize)]
pub struct AdminUsersQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct AdminUserRow {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub tier: String,
    pub email_verified: bool,
    pub report_credits: i32,
    pub ask_credits: i32,
    pub free_previews_used: i32,
    pub pro_reports_used: i32,
    pub ask_messages_used: i32,
    pub vault_count: i64,
    pub sub_provider: Option<String>,
    pub sub_plan: Option<String>,
    pub sub_status: Option<String>,
    pub sub_period_end: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct AdminUsersResponse {
    pub period_ym: String,
    pub users: Vec<AdminUserRow>,
}

#[derive(Debug, Deserialize)]
pub struct AdminUserActionRequest {
    pub action: String,
}

#[derive(Debug, Serialize)]
pub struct AdminUserActionResponse {
    pub ok: bool,
    pub action: String,
    pub detail: String,
}

#[derive(Debug, Deserialize)]
pub struct AdminBillingEventsQuery {
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct AdminBillingEventRow {
    pub event_key: String,
    pub provider: String,
    pub event_name: String,
    pub user_email: Option<String>,
    pub processed_at: String,
}

#[derive(Debug, Serialize)]
pub struct AdminSubscriptionRow {
    pub id: Uuid,
    pub user_email: String,
    pub provider: String,
    pub external_subscription_id: String,
    pub plan: String,
    pub status: String,
    pub current_period_end: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct AdminBillingEventsResponse {
    pub events: Vec<AdminBillingEventRow>,
    pub subscriptions: Vec<AdminSubscriptionRow>,
}

/// Strictly require an authenticated, verified account present in `ADMIN_EMAILS`.
async fn require_admin(
    state: &AppState,
    auth_rt: &AuthRuntime,
    headers: &HeaderMap,
) -> Result<UserRecord, ApiError> {
    let user = require_user(state, auth_rt, headers).await?;
    if !auth_rt.is_admin_user(&user) {
        return Err(ApiError::forbidden(
            "admin_required",
            "Administrator access is required for this resource.",
        ));
    }
    Ok(user)
}

/// `POST /api/v1/analytics/event` — Record strictly allowlisted anonymous client events.
pub async fn record_client_event_handler(
    State(state): State<AppState>,
    Json(payload): Json<ClientAnalyticsEventRequest>,
) -> Result<StatusCode, ApiError> {
    if !is_allowed_client_event(&payload.event) {
        return Err(ApiError::unprocessable(
            "invalid_analytics_event",
            "Unsupported analytics event key.",
            None,
        ));
    }
    record_daily_event(&state.pool, payload.event.trim()).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/admin/overview` — Founder KPIs, MRR vs AI cost, funnel, and 14-day series.
pub async fn admin_overview_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(billing_rt): Extension<BillingRuntime>,
    headers: HeaderMap,
) -> Result<Json<AdminOverviewResponse>, ApiError> {
    let _admin = require_admin(&state, &auth_rt, &headers).await?;
    let period_ym = current_period_ym();

    let user_row = sqlx::query(
        r#"
        SELECT
            COUNT(*)::BIGINT AS total,
            COUNT(*) FILTER (WHERE email_verified)::BIGINT AS verified,
            COUNT(*) FILTER (WHERE NOT email_verified)::BIGINT AS unverified,
            COUNT(*) FILTER (WHERE tier = 'pro')::BIGINT AS pro_tier,
            COUNT(*) FILTER (WHERE tier <> 'pro')::BIGINT AS free_tier,
            COUNT(*) FILTER (WHERE created_at >= CURRENT_DATE)::BIGINT AS new_today,
            COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '7 days')::BIGINT AS new_7d,
            COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '30 days')::BIGINT AS new_30d
        FROM users
        "#,
    )
    .fetch_one(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let sub_row = sqlx::query(
        r#"
        SELECT
            COUNT(*) FILTER (WHERE status IN ('active', 'on_trial') AND plan = 'pro_monthly' AND provider <> 'comp')::BIGINT AS active_monthly,
            COUNT(*) FILTER (WHERE status IN ('active', 'on_trial') AND plan = 'pro_yearly' AND provider <> 'comp')::BIGINT AS active_yearly,
            COUNT(*) FILTER (WHERE status IN ('active', 'on_trial') AND provider = 'comp')::BIGINT AS comp_pro,
            COUNT(*) FILTER (WHERE status = 'cancelled')::BIGINT AS cancelled_active,
            COUNT(*) FILTER (WHERE status = 'past_due')::BIGINT AS past_due,
            COUNT(*) FILTER (WHERE status = 'expired')::BIGINT AS expired
        FROM subscriptions
        "#,
    )
    .fetch_one(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let chart_passes_total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::BIGINT FROM billing_events WHERE event_key LIKE '%:chart_pass:%'",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let active_monthly: i64 = sub_row.get("active_monthly");
    let active_yearly: i64 = sub_row.get("active_yearly");
    let estimated_mrr_usd = ((active_monthly as f64) * PRO_MONTHLY_PRICE_USD
        + (active_yearly as f64) * PRO_YEARLY_MRR_USD)
        * 100.0;
    let estimated_mrr_usd = estimated_mrr_usd.round() / 100.0;

    let usage_row = sqlx::query(
        r#"
        SELECT
            COALESCE(SUM(free_previews_used), 0)::BIGINT AS free_previews,
            COALESCE(SUM(pro_reports_used), 0)::BIGINT AS pro_reports,
            COALESCE(SUM(ask_messages_used), 0)::BIGINT AS ask_messages
        FROM usage_ledger
        WHERE period_ym = $1
        "#,
    )
    .bind(&period_ym)
    .fetch_one(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let free_previews_month: i64 = usage_row.get("free_previews");
    let pro_reports_month: i64 = usage_row.get("pro_reports");
    let ask_messages_month: i64 = usage_row.get("ask_messages");
    let cached_readings_total: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM reading_cache")
            .fetch_one(&state.pool)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let estimated_ai_cost_usd = (free_previews_month as f64) * EST_FREE_PREVIEW_COST_USD
        + (pro_reports_month as f64) * EST_PRO_REPORT_COST_USD
        + (ask_messages_month as f64) * EST_ASK_MESSAGE_COST_USD;
    let estimated_ai_cost_usd = (estimated_ai_cost_usd * 10_000.0).round() / 10_000.0;
    let estimated_net_margin_usd =
        ((estimated_mrr_usd - estimated_ai_cost_usd) * 100.0).round() / 100.0;

    let saved_charts_total: i64 = sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM saved_charts")
        .fetch_one(&state.pool)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;
    let transit_alerts_enabled: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM transit_alert_prefs WHERE enabled = TRUE")
            .fetch_one(&state.pool)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let funnel_rows = sqlx::query(
        r#"
        SELECT event_key, COALESCE(SUM(count), 0)::BIGINT AS total
        FROM daily_analytics
        WHERE day >= CURRENT_DATE - INTERVAL '30 days'
        GROUP BY event_key
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let mut funnel_30d = BTreeMap::new();
    for r in funnel_rows {
        let key: String = r.get("event_key");
        let total: i64 = r.get("total");
        funnel_30d.insert(key, total);
    }

    let series_rows = sqlx::query(
        r#"
        SELECT
            day::TEXT AS day,
            COALESCE(SUM(count) FILTER (WHERE event_key LIKE 'chart:%'), 0)::BIGINT AS charts,
            COALESCE(SUM(count) FILTER (WHERE event_key LIKE 'ai:%'), 0)::BIGINT AS ai_calls,
            COALESCE(SUM(count) FILTER (WHERE event_key IN ('auth:signup_email', 'auth:login_google')), 0)::BIGINT AS signups,
            COALESCE(SUM(count) FILTER (WHERE event_key = 'billing:checkout_started'), 0)::BIGINT AS checkouts
        FROM daily_analytics
        WHERE day >= CURRENT_DATE - INTERVAL '14 days'
        GROUP BY day
        ORDER BY day DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let daily_series_14d = series_rows
        .into_iter()
        .map(|r| AdminDailyPoint {
            day: r.get("day"),
            charts: r.get("charts"),
            ai_calls: r.get("ai_calls"),
            signups: r.get("signups"),
            checkouts: r.get("checkouts"),
        })
        .collect();

    let billing_environment = if billing_rt.config.effective_provider() == "gumroad" {
        "gumroad".to_string()
    } else {
        format!(
            "dodo:{}",
            billing_rt.config.environment.as_deref().unwrap_or("auto")
        )
    };

    Ok(Json(AdminOverviewResponse {
        environment: if auth_rt.robots_noindex {
            "staging"
        } else {
            "production"
        },
        period_ym,
        users: AdminUsersStats {
            total: user_row.get("total"),
            verified: user_row.get("verified"),
            unverified: user_row.get("unverified"),
            pro_tier: user_row.get("pro_tier"),
            free_tier: user_row.get("free_tier"),
            new_today: user_row.get("new_today"),
            new_7d: user_row.get("new_7d"),
            new_30d: user_row.get("new_30d"),
        },
        billing: AdminBillingStats {
            active_monthly,
            active_yearly,
            comp_pro: sub_row.get("comp_pro"),
            cancelled_active: sub_row.get("cancelled_active"),
            past_due: sub_row.get("past_due"),
            expired: sub_row.get("expired"),
            chart_passes_total,
            estimated_mrr_usd,
        },
        ai: AdminAiStats {
            free_previews_month,
            pro_reports_month,
            ask_messages_month,
            cached_readings_total,
            estimated_ai_cost_usd,
            estimated_net_margin_usd,
        },
        platform: AdminPlatformStats {
            saved_charts_total,
            transit_alerts_enabled,
        },
        funnel_30d,
        daily_series_14d,
        config: AdminConfigStatus {
            billing_configured: billing_rt.config.is_checkout_configured(),
            billing_environment,
            turnstile_enabled: auth_rt.turnstile.is_enabled(),
            google_oauth_enabled: auth_rt.google_oauth.is_enabled(),
            email_verification_required: auth_rt.email_verification_required,
            alerts_email_configured: auth_rt.alerts.is_email_configured(),
            robots_noindex: auth_rt.robots_noindex,
        },
    }))
}

/// `GET /api/v1/admin/users?q=&limit=50` — Search users with usage, vault, and subscription status.
pub async fn admin_users_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Query(params): Query<AdminUsersQuery>,
) -> Result<Json<AdminUsersResponse>, ApiError> {
    let _admin = require_admin(&state, &auth_rt, &headers).await?;
    let period_ym = current_period_ym();
    let limit = params.limit.unwrap_or(50).clamp(1, 200);
    let pattern = format!("%{}%", params.q.trim());

    let rows = sqlx::query(
        r#"
        SELECT
            u.id,
            u.email,
            u.display_name,
            u.tier,
            u.email_verified,
            u.report_credits,
            u.ask_credits,
            COALESCE(um.free_previews_used, 0) AS free_previews_used,
            COALESCE(um.pro_reports_used, 0) AS pro_reports_used,
            COALESCE(um.ask_messages_used, 0) AS ask_messages_used,
            (SELECT COUNT(*)::BIGINT FROM saved_charts sc WHERE sc.user_id = u.id) AS vault_count,
            ls.provider AS sub_provider,
            ls.plan AS sub_plan,
            ls.status AS sub_status,
            ls.current_period_end::TEXT AS sub_period_end,
            u.created_at::TEXT AS created_at
        FROM users u
        LEFT JOIN usage_ledger um ON um.user_id = u.id AND um.period_ym = $1
        LEFT JOIN LATERAL (
            SELECT provider, plan, status, current_period_end
            FROM subscriptions s
            WHERE s.user_id = u.id
            ORDER BY CASE WHEN s.status IN ('active', 'on_trial', 'cancelled') THEN 0 ELSE 1 END ASC,
                     s.updated_at DESC
            LIMIT 1
        ) ls ON TRUE
        WHERE ($2 = '%%' OR u.email ILIKE $2 OR u.display_name ILIKE $2)
        ORDER BY u.created_at DESC
        LIMIT $3
        "#,
    )
    .bind(&period_ym)
    .bind(&pattern)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let users = rows
        .into_iter()
        .map(|r| AdminUserRow {
            id: r.get("id"),
            email: r.get("email"),
            display_name: r.get("display_name"),
            tier: r.get("tier"),
            email_verified: r.get("email_verified"),
            report_credits: r.get("report_credits"),
            ask_credits: r.get("ask_credits"),
            free_previews_used: r.get("free_previews_used"),
            pro_reports_used: r.get("pro_reports_used"),
            ask_messages_used: r.get("ask_messages_used"),
            vault_count: r.get("vault_count"),
            sub_provider: r.get("sub_provider"),
            sub_plan: r.get("sub_plan"),
            sub_status: r.get("sub_status"),
            sub_period_end: r.get("sub_period_end"),
            created_at: r.get("created_at"),
        })
        .collect();

    Ok(Json(AdminUsersResponse { period_ym, users }))
}

/// `POST /api/v1/admin/users/{id}/action` — Safe founder support & test-cleanup actions.
pub async fn admin_user_action_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Path(target_id): Path<Uuid>,
    Json(payload): Json<AdminUserActionRequest>,
) -> Result<Json<AdminUserActionResponse>, ApiError> {
    let admin = require_admin(&state, &auth_rt, &headers).await?;
    let action = payload.action.trim();
    let period_ym = current_period_ym();

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
        .bind(target_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;
    if !exists {
        return Err(ApiError::not_found("user_not_found", "User not found."));
    }

    let detail = match action {
        "grant_comp_pro" => {
            let ext_sub_id = format!("comp_{target_id}");
            sqlx::query(
                "INSERT INTO subscriptions \
                 (id, user_id, provider, external_subscription_id, external_customer_id, plan, status, current_period_end, customer_portal_url) \
                 VALUES ($1, $2, 'comp', $3, '', 'comp_pro', 'active', NOW() + INTERVAL '1 year', '') \
                 ON CONFLICT (external_subscription_id) DO UPDATE SET \
                     provider = 'comp', \
                     status = 'active', \
                     current_period_end = NOW() + INTERVAL '1 year', \
                     updated_at = NOW()",
            )
            .bind(Uuid::new_v4())
            .bind(target_id)
            .bind(&ext_sub_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            sqlx::query("UPDATE users SET tier = 'pro', updated_at = NOW() WHERE id = $1")
                .bind(target_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            "Granted 1-year Comp Pro access.".to_string()
        }
        "revoke_pro" => {
            sqlx::query(
                "UPDATE subscriptions SET status = 'expired', updated_at = NOW() \
                 WHERE user_id = $1 AND status IN ('active', 'on_trial', 'cancelled', 'past_due')",
            )
            .bind(target_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            sqlx::query("UPDATE users SET tier = 'free', updated_at = NOW() WHERE id = $1")
                .bind(target_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            "Revoked Pro access and expired active subscription records.".to_string()
        }
        "add_chart_pass" => {
            sqlx::query(
                "UPDATE users SET \
                     report_credits = report_credits + $2, \
                     ask_credits = ask_credits + $3, \
                     updated_at = NOW() \
                 WHERE id = $1",
            )
            .bind(target_id)
            .bind(CHART_PASS_REPORT_CREDITS)
            .bind(CHART_PASS_ASK_CREDITS)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            format!(
                "Added +{CHART_PASS_REPORT_CREDITS} reports and +{CHART_PASS_ASK_CREDITS} Q&A credits."
            )
        }
        "reset_credits" => {
            sqlx::query(
                "UPDATE users SET report_credits = 0, ask_credits = 0, updated_at = NOW() WHERE id = $1",
            )
            .bind(target_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            "Reset Chart Pass credits to 0.".to_string()
        }
        "reset_monthly_usage" => {
            sqlx::query("DELETE FROM usage_ledger WHERE user_id = $1 AND period_ym = $2")
                .bind(target_id)
                .bind(&period_ym)
                .execute(&mut *tx)
                .await
                .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            format!("Reset monthly usage counters for {period_ym}.")
        }
        "mark_verified" => {
            sqlx::query("UPDATE users SET email_verified = TRUE, updated_at = NOW() WHERE id = $1")
                .bind(target_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

            "Marked email as verified.".to_string()
        }
        _ => {
            return Err(ApiError::unprocessable(
                "invalid_admin_action",
                format!("Unsupported admin action '{action}'."),
                None,
            ));
        }
    };

    tx.commit()
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    info!(
        admin = %admin.email,
        target_user_id = %target_id,
        action = %action,
        "admin action applied"
    );

    Ok(Json(AdminUserActionResponse {
        ok: true,
        action: action.to_string(),
        detail,
    }))
}

/// `GET /api/v1/admin/billing-events?limit=50` — Recent billing events and subscriptions ledger.
pub async fn admin_billing_events_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Query(params): Query<AdminBillingEventsQuery>,
) -> Result<Json<AdminBillingEventsResponse>, ApiError> {
    let _admin = require_admin(&state, &auth_rt, &headers).await?;
    let limit = params.limit.unwrap_or(50).clamp(1, 200);

    let event_rows = sqlx::query(
        r#"
        SELECT
            be.event_key,
            be.provider,
            be.event_name,
            u.email AS user_email,
            be.processed_at::TEXT AS processed_at
        FROM billing_events be
        LEFT JOIN users u ON u.id = be.user_id
        ORDER BY be.processed_at DESC
        LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let events = event_rows
        .into_iter()
        .map(|r| AdminBillingEventRow {
            event_key: r.get("event_key"),
            provider: r.get("provider"),
            event_name: r.get("event_name"),
            user_email: r.get("user_email"),
            processed_at: r.get("processed_at"),
        })
        .collect();

    let sub_rows = sqlx::query(
        r#"
        SELECT
            s.id,
            u.email AS user_email,
            s.provider,
            s.external_subscription_id,
            s.plan,
            s.status,
            s.current_period_end::TEXT AS current_period_end,
            s.updated_at::TEXT AS updated_at
        FROM subscriptions s
        JOIN users u ON u.id = s.user_id
        ORDER BY s.updated_at DESC
        LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let subscriptions = sub_rows
        .into_iter()
        .map(|r| AdminSubscriptionRow {
            id: r.get("id"),
            user_email: r.get("user_email"),
            provider: r.get("provider"),
            external_subscription_id: r.get("external_subscription_id"),
            plan: r.get("plan"),
            status: r.get("status"),
            current_period_end: r.get("current_period_end"),
            updated_at: r.get("updated_at"),
        })
        .collect();

    Ok(Json(AdminBillingEventsResponse {
        events,
        subscriptions,
    }))
}

#[derive(Debug, Deserialize)]
pub struct AdminHealthQuery {
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Debug, Serialize)]
pub struct AdminDbHealth {
    pub status: &'static str,
    pub ping_ms: u64,
    pub locations_count: Option<i64>,
    pub db_size_mb: Option<f64>,
    pub wal_size_mb: Option<f64>,
    pub wal_files: Option<i64>,
    pub estimated_disk_mb: Option<f64>,
    pub volume_budget_mb: f64,
    pub pool_size: u32,
    pub pool_idle: usize,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AdminOpenRouterHealth {
    pub status: &'static str,
    pub provider_mode: &'static str,
    pub api_key_configured: bool,
    pub free_model: String,
    pub pro_model: String,
    pub fallback_model: Option<String>,
    pub queue: QueueSnapshot,
    pub probe: Option<OpenRouterKeyProbe>,
    pub telemetry: LlmTelemetrySnapshot,
    pub note: String,
}

#[derive(Debug, Serialize)]
pub struct AdminApiHealth {
    pub status: &'static str,
    pub uptime_seconds: u64,
    pub total_requests: u64,
    pub status_2xx_3xx: u64,
    pub status_4xx: u64,
    pub status_5xx: u64,
    pub error_rate_5xx_pct: f64,
    pub avg_latency_ms: f64,
}

#[derive(Debug, Serialize)]
pub struct AdminBillingHealth {
    pub status: &'static str,
    pub provider: String,
    pub configured: bool,
    pub environment: String,
    pub past_due_subscriptions: i64,
    pub last_webhook_at: Option<String>,
    pub last_webhook_event: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AdminIntegrationsHealth {
    pub status: &'static str,
    pub ephemeris_ready: bool,
    pub ephemeris_summary: String,
    pub resend_configured: bool,
    pub email_sent_since_boot: u64,
    pub email_failed_since_boot: u64,
    pub transit_alerts_enabled: i64,
    pub last_transit_alert_sent_at: Option<String>,
    pub google_oauth_enabled: bool,
    pub turnstile_enabled: bool,
    pub photon_calls_since_boot: u64,
    pub photon_errors_since_boot: u64,
}

#[derive(Debug, Serialize)]
pub struct AdminHealthResponse {
    pub overall_status: &'static str,
    pub environment: &'static str,
    pub checked_at_utc: String,
    pub warnings: Vec<String>,
    pub failures: Vec<String>,
    pub database: AdminDbHealth,
    pub openrouter: AdminOpenRouterHealth,
    pub api: AdminApiHealth,
    pub billing: AdminBillingHealth,
    pub integrations: AdminIntegrationsHealth,
    pub recent_errors: Vec<TelemetryErrorEntry>,
}

fn round1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn worst_status(statuses: &[&'static str]) -> &'static str {
    if statuses.contains(&"failure") {
        "failure"
    } else if statuses.contains(&"warning") {
        "warning"
    } else {
        "healthy"
    }
}

/// `GET /api/v1/admin/health` — Live service health, DB/WAL storage, and OpenRouter spend KPIs.
pub async fn admin_health_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(billing_rt): Extension<BillingRuntime>,
    Extension(telemetry): Extension<Arc<ApiTelemetry>>,
    Query(query): Query<AdminHealthQuery>,
    headers: HeaderMap,
) -> Result<Json<AdminHealthResponse>, ApiError> {
    let _admin = require_admin(&state, &auth_rt, &headers).await?;
    let mut warnings: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();

    // 1. PostgreSQL latency, row count, DB size, and WAL usage.
    let db_started = Instant::now();
    let db_basic = sqlx::query(
        r#"
        SELECT
            (SELECT COUNT(*)::BIGINT FROM locations) AS locations_count,
            pg_database_size(current_database())::BIGINT AS db_size_bytes
        "#,
    )
    .fetch_one(&state.pool)
    .await;
    let ping_ms = u64::try_from(db_started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let (database, db_ok) = match db_basic {
        Ok(row) => {
            let locations_count: i64 = row.get("locations_count");
            let db_size_bytes: i64 = row.get("db_size_bytes");
            let db_size_mb = round1((db_size_bytes as f64) / BYTES_PER_MB);

            // `pg_ls_waldir()` requires superuser / pg_monitor; degrade gracefully if restricted.
            let wal_res = sqlx::query(
                r#"
                SELECT
                    COUNT(*)::BIGINT AS wal_files,
                    COALESCE(SUM(size), 0)::BIGINT AS wal_bytes
                FROM pg_ls_waldir()
                "#,
            )
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();

            let (wal_files, wal_size_mb) = match wal_res {
                Some(w) => {
                    let files: i64 = w.get("wal_files");
                    let bytes: i64 = w.get("wal_bytes");
                    (Some(files), Some(round1((bytes as f64) / BYTES_PER_MB)))
                }
                None => (None, None),
            };

            let estimated_disk_mb = round1(db_size_mb + wal_size_mb.unwrap_or(0.0));
            let db_status = if estimated_disk_mb >= DB_FAIL_DISK_MB {
                failures.push(format!(
                    "Database disk usage critical ({estimated_disk_mb:.1} MB / {VOLUME_BUDGET_MB:.0} MB)."
                ));
                "failure"
            } else if wal_size_mb.is_some_and(|w| w >= DB_WARN_WAL_MB) {
                if let Some(w) = wal_size_mb {
                    warnings.push(format!(
                        "Postgres WAL logs are elevated ({w:.1} MB). Consider trimming WAL."
                    ));
                }
                "warning"
            } else if estimated_disk_mb >= DB_WARN_DISK_MB {
                warnings.push(format!(
                    "Database disk usage approaching limit ({estimated_disk_mb:.1} MB / {VOLUME_BUDGET_MB:.0} MB)."
                ));
                "warning"
            } else if ping_ms >= DB_WARN_PING_MS {
                warnings.push(format!("Database ping latency elevated ({ping_ms} ms)."));
                "warning"
            } else {
                "healthy"
            };

            (
                AdminDbHealth {
                    status: db_status,
                    ping_ms,
                    locations_count: Some(locations_count),
                    db_size_mb: Some(db_size_mb),
                    wal_size_mb,
                    wal_files,
                    estimated_disk_mb: Some(estimated_disk_mb),
                    volume_budget_mb: VOLUME_BUDGET_MB,
                    pool_size: state.pool.size(),
                    pool_idle: state.pool.num_idle(),
                    error: None,
                },
                true,
            )
        }
        Err(err) => {
            failures.push("PostgreSQL health query failed.".to_string());
            (
                AdminDbHealth {
                    status: "failure",
                    ping_ms,
                    locations_count: None,
                    db_size_mb: None,
                    wal_size_mb: None,
                    wal_files: None,
                    estimated_disk_mb: None,
                    volume_budget_mb: VOLUME_BUDGET_MB,
                    pool_size: state.pool.size(),
                    pool_idle: state.pool.num_idle(),
                    error: Some(err.to_string()),
                },
                false,
            )
        }
    };

    // 2. OpenRouter key probe (cached 15s unless ?fresh=1).
    let api_key_configured = state.interpreter.has_api_key();
    let provider_mode = state.interpreter.provider_mode().as_str();
    let llm_tel = state.interpreter.telemetry_snapshot();
    let queue = state.interpreter.queue_snapshot();

    let openrouter_probe = if state.interpreter.openrouter_key_url().is_some() {
        if !query.fresh
            && let Some(cached) = telemetry
                .get_cached_openrouter(Duration::from_secs(OPENROUTER_CACHE_TTL_SECS))
                .await
        {
            Some(cached)
        } else {
            let fresh_probe = state.interpreter.probe_openrouter_key().await;
            if let Some(ref p) = fresh_probe {
                telemetry.set_cached_openrouter(p.clone()).await;
            }
            fresh_probe
        }
    } else {
        None
    };

    let mut openrouter_note = if openrouter_probe.is_some() {
        "Live usage fetched from OpenRouter /api/v1/key (cached 15s).".to_string()
    } else if provider_mode == "local" {
        "Running in local LLM mode; OpenRouter balance probe disabled.".to_string()
    } else {
        "Custom cloud LLM URL configured; OpenRouter balance probe skipped.".to_string()
    };

    let openrouter_status = if !api_key_configured && provider_mode == "cloud" {
        failures.push("LLM_API_KEY is not configured.".to_string());
        "failure"
    } else if let Some(ref p) = openrouter_probe
        && p.disabled == Some(true)
    {
        failures.push("OpenRouter API key is disabled.".to_string());
        "failure"
    } else if let Some(ref p) = openrouter_probe
        && !p.reachable
    {
        let reason = p.error.as_deref().unwrap_or("unreachable");
        failures.push(format!("OpenRouter key probe failed: {reason}"));
        "failure"
    } else if let Some(ref p) = openrouter_probe
        && p.limit_remaining_usd
            .is_some_and(|rem| rem < OPENROUTER_WARN_REMAINING_USD)
    {
        if let Some(rem) = p.limit_remaining_usd {
            warnings.push(format!(
                "OpenRouter remaining key budget is low (${rem:.2})."
            ));
            openrouter_note = format!("Low remaining budget: ${rem:.2}");
        }
        "warning"
    } else if llm_tel.upstream_5xx > 0
        || llm_tel.upstream_429 > 0
        || llm_tel.network_errors > 0
        || llm_tel.fallback_retries > 0
    {
        warnings.push(format!(
            "LLM upstream saw {} 429s, {} 5xx, {} network errors, {} fallback retries since boot.",
            llm_tel.upstream_429,
            llm_tel.upstream_5xx,
            llm_tel.network_errors,
            llm_tel.fallback_retries
        ));
        "warning"
    } else {
        "healthy"
    };

    // 3. Backend API telemetry snapshot.
    let api_snap = telemetry.snapshot();
    let api_status = if api_snap.total_requests >= 10 && api_snap.error_rate_5xx_pct >= 5.0 {
        failures.push(format!(
            "API 5xx error rate is critical ({:.2}%).",
            api_snap.error_rate_5xx_pct
        ));
        "failure"
    } else if api_snap.status_5xx > 0
        && (api_snap.error_rate_5xx_pct >= 1.0 || api_snap.status_5xx >= 3)
    {
        warnings.push(format!(
            "API recorded {} server 5xx errors ({:.2}%) since boot.",
            api_snap.status_5xx, api_snap.error_rate_5xx_pct
        ));
        "warning"
    } else {
        "healthy"
    };

    // 4. Billing status & latest webhook.
    let billing_provider = billing_rt.config.effective_provider().to_string();
    let billing_configured = billing_rt.config.is_checkout_configured();
    let billing_env = if billing_provider == "gumroad" {
        "gumroad".to_string()
    } else {
        format!(
            "dodo:{}",
            billing_rt.config.environment.as_deref().unwrap_or("auto")
        )
    };

    let (past_due_subscriptions, last_webhook_at, last_webhook_event) = if db_ok {
        let past_due: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::BIGINT FROM subscriptions WHERE status = 'past_due'",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
        let latest_ev = sqlx::query(
            "SELECT processed_at::TEXT AS processed_at, event_name FROM billing_events ORDER BY processed_at DESC LIMIT 1",
        )
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
        let (ts, ev_name) = match latest_ev {
            Some(r) => (Some(r.get("processed_at")), Some(r.get("event_name"))),
            None => (None, None),
        };
        (past_due, ts, ev_name)
    } else {
        (0, None, None)
    };

    let billing_status = if !billing_configured && !auth_rt.robots_noindex {
        warnings.push("Billing checkout is paused in production.".to_string());
        "warning"
    } else if past_due_subscriptions > 0 {
        warnings.push(format!(
            "{past_due_subscriptions} subscription(s) are currently past_due."
        ));
        "warning"
    } else {
        "healthy"
    };

    // 5. Ephemeris, Resend email, OAuth, Turnstile, Photon geocoder.
    let ephe_status = state.ephemeris.status();
    let ephemeris_ready = !ephe_status.required_files.is_empty();
    let ephemeris_summary = format!(
        "{} ({} files)",
        ephe_status.source,
        ephe_status.required_files.len()
    );
    let resend_configured = auth_rt.alerts.is_email_configured();

    let (transit_alerts_enabled, last_transit_alert_sent_at) = if db_ok {
        let row = sqlx::query(
            "SELECT COUNT(*) FILTER (WHERE enabled = TRUE)::BIGINT AS enabled_cnt, MAX(last_sent_at)::TEXT AS last_sent FROM transit_alert_prefs",
        )
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
        match row {
            Some(r) => (r.get("enabled_cnt"), r.get("last_sent")),
            None => (0, None),
        }
    } else {
        (0, None)
    };

    let integrations_status = if !ephemeris_ready {
        failures.push("Swiss Ephemeris data files are not loaded.".to_string());
        "failure"
    } else if api_snap.email_failed > 0 {
        warnings.push(format!(
            "{} Resend email delivery error(s) recorded since boot.",
            api_snap.email_failed
        ));
        "warning"
    } else if !resend_configured && !auth_rt.robots_noindex {
        warnings.push("Resend email is not configured in production.".to_string());
        "warning"
    } else {
        "healthy"
    };

    let overall_status = worst_status(&[
        database.status,
        openrouter_status,
        api_status,
        billing_status,
        integrations_status,
    ]);

    Ok(Json(AdminHealthResponse {
        overall_status,
        environment: if auth_rt.robots_noindex {
            "staging"
        } else {
            "production"
        },
        checked_at_utc: utc_now_rfc3339(),
        warnings,
        failures,
        database,
        openrouter: AdminOpenRouterHealth {
            status: openrouter_status,
            provider_mode,
            api_key_configured,
            free_model: state
                .interpreter
                .model_for_tier(crate::interpreter::AiTier::Free)
                .to_string(),
            pro_model: state
                .interpreter
                .model_for_tier(crate::interpreter::AiTier::Pro)
                .to_string(),
            fallback_model: state.interpreter.fallback_model().map(str::to_string),
            queue,
            probe: openrouter_probe,
            telemetry: llm_tel,
            note: openrouter_note,
        },
        api: AdminApiHealth {
            status: api_status,
            uptime_seconds: api_snap.uptime_seconds,
            total_requests: api_snap.total_requests,
            status_2xx_3xx: api_snap.status_2xx_3xx,
            status_4xx: api_snap.status_4xx,
            status_5xx: api_snap.status_5xx,
            error_rate_5xx_pct: api_snap.error_rate_5xx_pct,
            avg_latency_ms: api_snap.avg_latency_ms,
        },
        billing: AdminBillingHealth {
            status: billing_status,
            provider: billing_provider,
            configured: billing_configured,
            environment: billing_env,
            past_due_subscriptions,
            last_webhook_at,
            last_webhook_event,
        },
        integrations: AdminIntegrationsHealth {
            status: integrations_status,
            ephemeris_ready,
            ephemeris_summary,
            resend_configured,
            email_sent_since_boot: api_snap.email_sent,
            email_failed_since_boot: api_snap.email_failed,
            transit_alerts_enabled,
            last_transit_alert_sent_at,
            google_oauth_enabled: auth_rt.google_oauth.is_enabled(),
            turnstile_enabled: auth_rt.turnstile.is_enabled(),
            photon_calls_since_boot: api_snap.photon_calls,
            photon_errors_since_boot: api_snap.photon_errors,
        },
        recent_errors: api_snap.recent_errors,
    }))
}
