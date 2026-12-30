// SPDX-License-Identifier: AGPL-3.0-or-later

//! HTTP handlers for Phase 4 Weekly Peak Transit (`<= 1.0°`) email alerts:
//! - `GET  /api/v1/alerts/transits`           — Load prefs + live 7-day peak preview
//! - `PUT  /api/v1/alerts/transits`           — Save prefs (Pro only)
//! - `POST /api/v1/alerts/transits/send-test` — Send or preview weekly digest (Pro only)

use crate::api::saas::{AuthRuntime, require_user};
use crate::api::{ApiError, AppState};
use crate::saas::alerts::{
    AlertError, AlertsConfig, TransitAlertPref, WeeklyPeakTransitHit, get_alert_pref,
    mark_alert_sent, parse_saved_birth_input, render_weekly_digest_email,
    scan_weekly_peak_transits, send_resend_email, upsert_alert_pref,
};
use crate::saas::store::{SaasError, list_saved_charts};
use axum::Json;
use axum::extract::{Extension, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

    let digest = render_weekly_digest_email(
        &user.display_name,
        &chart_label,
        &alerts_rt.config.app_url,
        hits,
    );
    let hit_count = digest.hits.len();

    if alerts_rt.config.is_email_configured() {
        send_resend_email(&alerts_rt.http, &alerts_rt.config, &user.email, &digest)
            .await
            .map_err(map_alert_error)?;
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
