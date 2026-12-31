// SPDX-License-Identifier: AGPL-3.0-or-later

//! HTTP handlers for Phase 3 Dodo Payments (`dodopayments.com`) billing endpoints:
//! - `GET  /api/v1/billing/plans`    — Public plan catalog & user subscription summary
//! - `POST /api/v1/billing/checkout` — Authenticated Dodo Payments checkout session creator
//! - `POST /api/v1/billing/portal`   — Authenticated Dodo Payments customer billing portal link creator
//! - `POST /api/v1/billing/webhook`  — Standard Webhooks HMAC-SHA256 handler

use crate::api::saas::{AuthRuntime, require_user, resolve_optional_user};
use crate::api::{ApiError, AppState};
use crate::saas::analytics::record_daily_event;
use crate::saas::billing::{
    BillingConfig, BillingError, BillingPlanInfo, SubscriptionSummary, build_gumroad_checkout_url,
    build_plans_catalog, create_dodo_checkout_session, create_dodo_portal_session,
    get_latest_subscription, get_latest_subscription_customer_id, process_dodo_webhook,
    process_gumroad_webhook, verify_dodo_signature, verify_gumroad_token,
};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Extension, Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// Runtime billing config & shared HTTP client injected via Axum `Extension`.
#[derive(Debug, Clone)]
pub struct BillingRuntime {
    pub config: BillingConfig,
    pub http: reqwest::Client,
}

#[derive(Debug, Serialize)]
pub struct BillingPlansResponse {
    pub configured: bool,
    pub plans: Vec<BillingPlanInfo>,
    pub has_billing_portal: bool,
    pub customer_portal_url: Option<String>,
    pub subscription: Option<SubscriptionSummary>,
}

#[derive(Debug, Deserialize)]
pub struct CheckoutRequest {
    pub plan: String,
}

#[derive(Debug, Serialize)]
pub struct CheckoutResponse {
    pub checkout_url: String,
}

#[derive(Debug, Deserialize)]
pub struct GumroadWebhookQuery {
    #[serde(default)]
    pub token: String,
}

#[derive(Debug, Serialize)]
pub struct PortalResponse {
    pub customer_portal_url: String,
}

/// `GET /api/v1/billing/plans` — Returns plan pricing, availability & active subscription summary.
pub async fn billing_plans_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(billing_rt): Extension<BillingRuntime>,
    headers: HeaderMap,
) -> Result<Json<BillingPlansResponse>, ApiError> {
    let user = resolve_optional_user(&state, &auth_rt, &headers)
        .await
        .ok()
        .flatten();
    let plans = build_plans_catalog(&billing_rt.config);

    let (subscription, customer_id) = match user.as_ref() {
        Some(u) => {
            let sub = get_latest_subscription(&state.pool, u.id)
                .await
                .map_err(|e| ApiError::internal("database_error", e.to_string()))?;
            let cid = get_latest_subscription_customer_id(&state.pool, u.id)
                .await
                .map_err(|e| ApiError::internal("database_error", e.to_string()))?;
            (sub, cid)
        }
        None => (None, None),
    };

    let customer_portal_url = subscription
        .as_ref()
        .map(|s| s.customer_portal_url.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let has_billing_portal = (customer_id.is_some() && billing_rt.config.is_api_configured())
        || customer_portal_url.is_some();

    Ok(Json(BillingPlansResponse {
        configured: billing_rt.config.is_checkout_configured(),
        plans,
        has_billing_portal,
        customer_portal_url,
        subscription,
    }))
}

/// `POST /api/v1/billing/checkout` — Creates a hosted checkout URL via the active provider (`gumroad` or `dodo`).
pub async fn billing_checkout_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(billing_rt): Extension<BillingRuntime>,
    headers: HeaderMap,
    Json(payload): Json<CheckoutRequest>,
) -> Result<Json<CheckoutResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    let checkout_url = if billing_rt.config.effective_provider() == "gumroad" {
        build_gumroad_checkout_url(&billing_rt.config, &user, &payload.plan)
            .map_err(map_billing_error)?
    } else {
        create_dodo_checkout_session(&billing_rt.http, &billing_rt.config, &user, &payload.plan)
            .await
            .map_err(map_billing_error)?
    };
    record_daily_event(&state.pool, "billing:checkout_started").await;

    Ok(Json(CheckoutResponse { checkout_url }))
}

/// `POST /api/v1/billing/portal` — Returns the stored portal URL (e.g. Gumroad Library)
/// or creates a fresh passwordless Dodo Payments billing portal link.
pub async fn billing_portal_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(billing_rt): Extension<BillingRuntime>,
    headers: HeaderMap,
) -> Result<Json<PortalResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    if let Some(sub) = get_latest_subscription(&state.pool, user.id)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?
    {
        let stored_url = sub.customer_portal_url.trim();
        if !stored_url.is_empty() {
            return Ok(Json(PortalResponse {
                customer_portal_url: stored_url.to_string(),
            }));
        }
    }

    let customer_id = get_latest_subscription_customer_id(&state.pool, user.id)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let Some(cid) = customer_id else {
        return Err(ApiError::not_found(
            "no_billing_customer",
            "No billing customer record found for this account.",
        ));
    };

    let customer_portal_url =
        create_dodo_portal_session(&billing_rt.http, &billing_rt.config, &cid)
            .await
            .map_err(map_billing_error)?;

    Ok(Json(PortalResponse {
        customer_portal_url,
    }))
}

/// `POST /api/v1/billing/gumroad/webhook?token=...` — Verifies the Gumroad Ping token
/// and updates `subscriptions` (`provider = 'gumroad'`), `users.tier`, and Chart Pass credits.
pub async fn gumroad_webhook_handler(
    State(state): State<AppState>,
    Extension(billing_rt): Extension<BillingRuntime>,
    Query(query): Query<GumroadWebhookQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let Some(expected_token) = billing_rt
        .config
        .gumroad_webhook_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::service_unavailable(
            "billing_not_configured",
            "GUMROAD_WEBHOOK_TOKEN is not configured on this server.",
            None,
        ));
    };

    if !verify_gumroad_token(expected_token, &query.token) {
        warn!("rejected Gumroad webhook with invalid or missing token");
        return Err(ApiError::unauthorized(
            "invalid_signature",
            "Invalid webhook token.",
        ));
    }

    let content_type = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok());
    let outcome = process_gumroad_webhook(&state.pool, &billing_rt.config, content_type, &body)
        .await
        .map_err(map_billing_error)?;

    if outcome.applied && !outcome.duplicate {
        if outcome.detail == "subscription_synced:active" {
            record_daily_event(&state.pool, "billing:pro_activated").await;
        } else if outcome.detail == "chart_pass_credits_granted" {
            record_daily_event(&state.pool, "billing:chart_pass_granted").await;
        }
    }

    info!(
        event = %outcome.event_name,
        applied = outcome.applied,
        duplicate = outcome.duplicate,
        detail = %outcome.detail,
        "processed Gumroad webhook"
    );

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            "event": outcome.event_name,
            "applied": outcome.applied,
            "duplicate": outcome.duplicate,
            "detail": outcome.detail,
        })),
    ))
}

/// `POST /api/v1/billing/webhook` — Verifies Dodo Payments Standard Webhooks HMAC-SHA256
/// and updates `subscriptions`, `users.tier`, and Chart Pass credits atomically.
pub async fn dodo_webhook_handler(
    State(state): State<AppState>,
    Extension(billing_rt): Extension<BillingRuntime>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let Some(secret) = billing_rt
        .config
        .webhook_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::service_unavailable(
            "billing_not_configured",
            "DODO_PAYMENTS_WEBHOOK_SECRET is not configured on this server.",
            None,
        ));
    };

    let webhook_id = headers
        .get("webhook-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let webhook_timestamp = headers
        .get("webhook-timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let sig_header = headers
        .get("webhook-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    if !verify_dodo_signature(secret, webhook_id, webhook_timestamp, &body, sig_header) {
        warn!("rejected Dodo Payments webhook with invalid or missing signature headers");
        return Err(ApiError::unauthorized(
            "invalid_signature",
            "Invalid webhook signature.",
        ));
    }

    let outcome = process_dodo_webhook(&state.pool, &billing_rt.config, webhook_id, &body)
        .await
        .map_err(map_billing_error)?;

    if outcome.applied && !outcome.duplicate {
        if outcome.detail == "subscription_synced:active" {
            record_daily_event(&state.pool, "billing:pro_activated").await;
        } else if outcome.detail == "chart_pass_credits_granted" {
            record_daily_event(&state.pool, "billing:chart_pass_granted").await;
        }
    }

    info!(
        event = %outcome.event_name,
        applied = outcome.applied,
        duplicate = outcome.duplicate,
        detail = %outcome.detail,
        "processed Dodo Payments webhook"
    );

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            "event": outcome.event_name,
            "applied": outcome.applied,
            "duplicate": outcome.duplicate,
            "detail": outcome.detail,
        })),
    ))
}

fn map_billing_error(err: BillingError) -> ApiError {
    match err {
        BillingError::InvalidPlan(msg) | BillingError::InvalidPayload(msg) => {
            ApiError::unprocessable("invalid_billing_request", msg, None)
        }
        BillingError::Unauthorized(msg) => ApiError::unauthorized("invalid_signature", msg),
        BillingError::NotConfigured(msg) => {
            ApiError::service_unavailable("billing_not_configured", msg, None)
        }
        BillingError::Upstream(msg) => {
            warn!(error = %msg, "Dodo Payments upstream API error");
            ApiError::bad_gateway(
                "billing_upstream_error",
                "Payment provider returned an error. Please try again shortly.",
            )
        }
        BillingError::Database(e) => {
            ApiError::internal("database_error", format!("Database error: {e}"))
        }
        BillingError::Store(e) => ApiError::internal("billing_error", e.to_string()),
    }
}
