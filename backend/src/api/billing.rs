// SPDX-License-Identifier: AGPL-3.0-or-later

//! HTTP handlers for Phase 3 Lemon Squeezy billing endpoints:
//! - `GET  /api/v1/billing/plans`   — Public plan catalog (personalized when signed in)
//! - `POST /api/v1/billing/webhook` — Constant-time HMAC-SHA256 verified webhook handler

use crate::api::saas::{AuthRuntime, resolve_optional_user};
use crate::api::{ApiError, AppState};
use crate::saas::billing::{
    BillingConfig, BillingError, BillingPlanInfo, SubscriptionSummary, build_plans_catalog,
    get_latest_subscription, process_lemon_squeezy_webhook, verify_lemon_squeezy_signature,
};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Serialize;
use tracing::{info, warn};

/// Runtime billing config injected via Axum `Extension`.
#[derive(Debug, Clone)]
pub struct BillingRuntime {
    pub config: BillingConfig,
}

#[derive(Debug, Serialize)]
pub struct BillingPlansResponse {
    pub configured: bool,
    pub plans: Vec<BillingPlanInfo>,
    pub customer_portal_url: Option<String>,
    pub subscription: Option<SubscriptionSummary>,
}

/// `GET /api/v1/billing/plans` — Returns plan pricing & checkout links (personalized if logged in).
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
    let plans = build_plans_catalog(&billing_rt.config, user.as_ref());

    let subscription = match user.as_ref() {
        Some(u) => get_latest_subscription(&state.pool, u.id)
            .await
            .map_err(|e| ApiError::internal("database_error", e.to_string()))?,
        None => None,
    };

    let customer_portal_url = subscription
        .as_ref()
        .map(|s| s.customer_portal_url.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(Json(BillingPlansResponse {
        configured: billing_rt.config.is_checkout_configured(),
        plans,
        customer_portal_url,
        subscription,
    }))
}

/// `POST /api/v1/billing/webhook` — Verifies Lemon Squeezy `X-Signature` HMAC-SHA256
/// and updates `subscriptions`, `users.tier`, and Chart Pass credits atomically.
pub async fn lemon_squeezy_webhook_handler(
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
            "LEMONSQUEEZY_WEBHOOK_SECRET is not configured on this server.",
            None,
        ));
    };

    let sig_header = headers
        .get("x-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    if !verify_lemon_squeezy_signature(secret, &body, sig_header) {
        warn!("rejected Lemon Squeezy webhook with invalid or missing X-Signature");
        return Err(ApiError::unauthorized(
            "invalid_signature",
            "Invalid webhook signature.",
        ));
    }

    let outcome = process_lemon_squeezy_webhook(&state.pool, &billing_rt.config, &body)
        .await
        .map_err(|err| match err {
            BillingError::InvalidPayload(msg) => {
                ApiError::unprocessable("invalid_webhook_payload", msg, None)
            }
            BillingError::Database(e) => {
                ApiError::internal("database_error", format!("Database error: {e}"))
            }
            BillingError::Store(e) => ApiError::internal("billing_error", e.to_string()),
        })?;

    info!(
        event = %outcome.event_name,
        applied = outcome.applied,
        duplicate = outcome.duplicate,
        detail = %outcome.detail,
        "processed Lemon Squeezy webhook"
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
