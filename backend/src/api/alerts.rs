// SPDX-License-Identifier: AGPL-3.0-or-later

//! HTTP handlers for Phase 4 Weekly Peak Transit (`<= 1.0°`) email alerts:
//! - `GET  /api/v1/alerts/transits`           — Load prefs + live 7-day peak preview
//! - `PUT  /api/v1/alerts/transits`           — Save prefs (Pro only)
//! - `POST /api/v1/alerts/transits/send-test` — Send or preview weekly digest (Pro only)

use crate::api::saas::{AuthRuntime, require_user};
use crate::api::telemetry::ApiTelemetry;
use crate::api::{ApiError, AppState};
use crate::saas::alerts::{
    AlertError, AlertsConfig, TransitAlertPref, WeeklyPeakTransitHit, build_unsubscribe_url,
    disable_alert_pref, get_alert_pref, mark_alert_sent, parse_saved_birth_input,
    render_weekly_digest_email, scan_weekly_peak_transits, send_resend_email, upsert_alert_pref,
};
use crate::saas::store::{SaasError, list_saved_charts};
use axum::Json;
use axum::extract::{Extension, Query, State};
use axum::http::{HeaderMap, Method};
use axum::response::{Html, IntoResponse, Response};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct UnsubscribeQuery {
    #[serde(default)]
    pub token: String,
}

/// Runtime alerts config & HTTP client injected via Axum `Extension`.
#[derive(Debug, Clone)]
pub struct AlertsRuntime {
    pub config: AlertsConfig,
    pub http: reqwest::Client,
}

#[derive(Debug, Serialize)]
pub struct TransitAlertsResponse {
    pub pref: TransitAlertPref,
    pub email_configured: bool,
    pub chart_label: Option<String>,
    pub peak_transits: Vec<WeeklyPeakTransitHit>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTransitAlertsRequest {
    pub enabled: bool,
    #[serde(default)]
    pub saved_chart_id: Option<Uuid>,
    #[serde(default)]
    pub timezone: String,
}

#[derive(Debug, Serialize)]
pub struct SendTestDigestResponse {
    pub ok: bool,
    pub sent: bool,
    pub preview_only: bool,
    pub subject: String,
    pub hit_count: usize,
    pub hits: Vec<WeeklyPeakTransitHit>,
}

async fn load_target_chart_and_hits(
    state: &AppState,
    user_id: Uuid,
    preferred_chart_id: Option<Uuid>,
) -> Result<(Option<String>, Vec<WeeklyPeakTransitHit>), ApiError> {
    let charts = list_saved_charts(&state.pool, user_id)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    let target = match preferred_chart_id {
        Some(id) => charts
            .iter()
            .find(|c| c.id == id)
            .or_else(|| charts.first()),
        None => charts.first(),
    };

    let Some(chart_rec) = target else {
        return Ok((None, Vec::new()));
    };

    let natal = parse_saved_birth_input(&chart_rec.birth_input).map_err(map_alert_error)?;
    let today = jiff::tz::TimeZone::UTC
        .to_datetime(jiff::Timestamp::now())
        .date();
    let hits =
        scan_weekly_peak_transits(&state.ephemeris, &natal, today).map_err(map_alert_error)?;
    Ok((Some(chart_rec.label.clone()), hits))
}

pub async fn get_transit_alerts_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(alerts_rt): Extension<AlertsRuntime>,
    headers: HeaderMap,
) -> Result<Json<TransitAlertsResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    let pref = get_alert_pref(&state.pool, user.id)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;
    let (chart_label, peak_transits) =
        load_target_chart_and_hits(&state, user.id, pref.saved_chart_id).await?;

    Ok(Json(TransitAlertsResponse {
        pref,
        email_configured: alerts_rt.config.is_email_configured(),
        chart_label,
        peak_transits,
    }))
}

pub async fn update_transit_alerts_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(alerts_rt): Extension<AlertsRuntime>,
    headers: HeaderMap,
    Json(payload): Json<UpdateTransitAlertsRequest>,
) -> Result<Json<TransitAlertsResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    if !user.is_pro() {
        return Err(ApiError::forbidden(
            "pro_required",
            "Weekly Peak Transit email alerts require Natalis Pro.",
        ));
    }

    let pref = upsert_alert_pref(
        &state.pool,
        user.id,
        payload.enabled,
        payload.saved_chart_id,
        &payload.timezone,
    )
    .await
    .map_err(|err| match err {
        SaasError::ChartNotFound => ApiError::not_found("chart_not_found", err.to_string()),
        other => ApiError::internal("database_error", other.to_string()),
    })?;

    let (chart_label, peak_transits) =
        load_target_chart_and_hits(&state, user.id, pref.saved_chart_id).await?;

    Ok(Json(TransitAlertsResponse {
        pref,
        email_configured: alerts_rt.config.is_email_configured(),
        chart_label,
        peak_transits,
    }))
}

pub async fn send_test_transit_digest_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(alerts_rt): Extension<AlertsRuntime>,
    Extension(telemetry): Extension<Arc<ApiTelemetry>>,
    headers: HeaderMap,
) -> Result<Json<SendTestDigestResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    if !user.is_pro() {
        return Err(ApiError::forbidden(
            "pro_required",
            "Weekly Peak Transit email alerts require Natalis Pro.",
        ));
    }

    let pref = get_alert_pref(&state.pool, user.id)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;
    let (Some(chart_label), hits) =
        load_target_chart_and_hits(&state, user.id, pref.saved_chart_id).await?
    else {
        return Err(ApiError::unprocessable(
            "no_saved_chart",
            "Save at least one chart to your Cloud Vault before sending a transit digest.",
            None,
        ));
    };

    let unsub_url = build_unsubscribe_url(&alerts_rt.config.app_url, &auth_rt.auth, user.id);
    let digest = render_weekly_digest_email(
        &user.display_name,
        &chart_label,
        &alerts_rt.config.app_url,
        hits,
        unsub_url.as_deref(),
    );
    let hit_count = digest.hits.len();

    if alerts_rt.config.is_email_configured() {
        match send_resend_email(
            &alerts_rt.http,
            &alerts_rt.config,
            &user.email,
            &digest,
            unsub_url.as_deref(),
        )
        .await
        {
            Ok(()) => telemetry.record_email(true, None),
            Err(err) => {
                let msg = err.to_string();
                telemetry.record_email(false, Some(&msg));
                return Err(map_alert_error(err));
            }
        }
        let _ = mark_alert_sent(&state.pool, user.id).await;
        Ok(Json(SendTestDigestResponse {
            ok: true,
            sent: true,
            preview_only: false,
            subject: digest.subject,
            hit_count,
            hits: digest.hits,
        }))
    } else {
        Ok(Json(SendTestDigestResponse {
            ok: true,
            sent: false,
            preview_only: true,
            subject: digest.subject,
            hit_count,
            hits: digest.hits,
        }))
    }
}

/// Public 1-click unsubscribe endpoint (`GET` for humans, `POST` for RFC 8058 mail clients).
pub async fn unsubscribe_transit_alerts_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    method: Method,
    Query(query): Query<UnsubscribeQuery>,
) -> Result<Response, ApiError> {
    let user_id = auth_rt
        .auth
        .verify_unsubscribe_token(query.token.trim())
        .map_err(|_| {
            ApiError::unauthorized("invalid_token", "Invalid or expired unsubscribe link.")
        })?;

    disable_alert_pref(&state.pool, user_id)
        .await
        .map_err(|e| ApiError::internal("database_error", e.to_string()))?;

    if method == Method::POST {
        Ok(Json(serde_json::json!({ "ok": true, "unsubscribed": true })).into_response())
    } else {
        let html = "<!doctype html><html lang=\"en\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Unsubscribed — Natalis</title></head><body style=\"margin:0;padding:48px 20px;background:#060913;color:#eef3ff;font-family:Inter,Segoe UI,Arial,sans-serif;text-align:center;\"><div style=\"max-width:480px;margin:0 auto;background:#0c1222;border:1px solid #26314c;border-radius:14px;padding:32px;\"><h1 style=\"margin:0 0 10px;color:#f5cb5c;font-size:22px;\">Alerts Paused</h1><p style=\"margin:0 0 20px;color:#cbd5e1;font-size:14px;line-height:1.5;\">You have been unsubscribed from Natalis Weekly Peak Transit emails. You can re-enable alerts anytime inside Account &amp; Billing.</p><a href=\"/\" style=\"display:inline-block;padding:10px 18px;border-radius:8px;background:#f5cb5c;color:#090e1c;text-decoration:none;font-weight:700;font-size:13px;\">Return to Natalis</a></div></body></html>";
        Ok(Html(html).into_response())
    }
}

fn map_alert_error(err: AlertError) -> ApiError {
    match err {
        AlertError::InvalidChart(msg) => ApiError::unprocessable("invalid_saved_chart", msg, None),
        AlertError::Chart(e) => ApiError::unprocessable("chart_error", e.to_string(), None),
        AlertError::NotConfigured => {
            ApiError::service_unavailable("email_not_configured", err.to_string(), None)
        }
        AlertError::Delivery(msg) => {
            ApiError::service_unavailable("email_delivery_failed", msg, None)
        }
        AlertError::Database(e) => ApiError::internal("database_error", e.to_string()),
        AlertError::Store(e) => ApiError::internal("database_error", e.to_string()),
    }
}
