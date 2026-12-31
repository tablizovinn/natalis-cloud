// SPDX-License-Identifier: AGPL-3.0-or-later

//! Weekly Peak Transit (`<= 1.0°`) email digest engine & Resend sender (Phase 4).

use crate::astrology::config::NodeMode;
use crate::astrology::transits::{TransitChartRequest, TransitOrbTable, compute_transit_chart};
use crate::astrology::{NatalChartOptions, NatalChartRequest};
use crate::ephemeris::{EphemerisEngine, NatalHouseSystem, PolarHouseFallback, ZodiacMode};
use crate::saas::auth::AuthService;
use crate::saas::store::SaasError;
use crate::time::LocalBirthInput;
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::fmt;
use thiserror::Error;
use tracing::{info, warn};
use uuid::Uuid;

/// Runtime configuration for weekly Peak Transit email digests via Resend.
#[derive(Clone)]
pub struct AlertsConfig {
    pub resend_api_key: Option<String>,
    pub resend_api_url: String,
    pub email_from: String,
    pub app_url: String,
    pub cron_enabled: bool,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self {
            resend_api_key: None,
            resend_api_url: "https://api.resend.com/emails".to_string(),
            email_from: "Natalis <alerts@natalischart.com>".to_string(),
            app_url: "https://natalischart.com".to_string(),
            cron_enabled: false,
        }
    }
}

impl AlertsConfig {
    #[must_use]
    pub fn is_email_configured(&self) -> bool {
        self.resend_api_key
            .as_deref()
            .is_some_and(|k| !k.trim().is_empty())
    }
}

impl fmt::Debug for AlertsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlertsConfig")
            .field(
                "resend_api_key",
                &self.resend_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("resend_api_url", &self.resend_api_url)
            .field("email_from", &self.email_from)
            .field("app_url", &self.app_url)
            .field("cron_enabled", &self.cron_enabled)
            .finish()
    }
}

/// Persisted weekly transit alert preferences for a user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitAlertPref {
    pub enabled: bool,
    pub saved_chart_id: Option<Uuid>,
    pub timezone: String,
    pub last_sent_at: Option<String>,
}

/// One exact peak transit contact (`orb <= 1.0°`) detected within a 7-day scan window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeeklyPeakTransitHit {
    pub date: String,
    pub transit_body: String,
    pub aspect: String,
    pub natal_point: String,
    pub orb: f64,
    pub motion: String,
    pub nature: String,
}

/// Rendered HTML + plain-text weekly transit email digest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedDigest {
    pub subject: String,
    pub html: String,
    pub text: String,
    pub hits: Vec<WeeklyPeakTransitHit>,
}

/// One due Pro subscriber row queued for the background weekly digest cron loop.
#[derive(Debug, Clone)]
pub struct DueAlertTarget {
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub chart_label: String,
    pub birth_input: Value,
}

#[derive(Debug, Error)]
pub enum AlertError {
    #[error("Invalid saved chart birth data: {0}")]
    InvalidChart(String),

    #[error("Chart calculation error: {0}")]
    Chart(#[from] crate::astrology::ChartError),

    #[error("Email provider not configured (set RESEND_API_KEY).")]
    NotConfigured,

    #[error("Email delivery failed: {0}")]
    Delivery(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("SaaS store error: {0}")]
    Store(#[from] SaasError),
}

/// Parse either camelCase (`BirthForm.tsx`) or snake_case (`NatalChartApiRequest`) JSON
/// from `saved_charts.birth_input` into a deterministic [`NatalChartRequest`].
pub fn parse_saved_birth_input(val: &Value) -> Result<NatalChartRequest, AlertError> {
    let date_str = pick_str(val, &["date"]).unwrap_or("2000-01-01");
    let date: Date = date_str
        .parse()
        .map_err(|e| AlertError::InvalidChart(format!("invalid date '{date_str}': {e}")))?;

    let unknown_time = pick_bool(val, &["unknownTime", "unknown_time"]).unwrap_or(false);
    let time: Option<Time> = if unknown_time {
        None
    } else {
        let raw_time = pick_str(val, &["time"]).unwrap_or("12:00:00");
        let normalized = if raw_time.len() == 5 {
            format!("{raw_time}:00")
        } else {
            raw_time.to_string()
        };
        let parsed: Time = normalized
            .parse()
            .map_err(|e| AlertError::InvalidChart(format!("invalid time '{normalized}': {e}")))?;
        Some(parsed)
    };

    let timezone = pick_str(val, &["timezone"]).unwrap_or("UTC").to_string();
    let latitude = pick_f64(val, &["latitude"])
        .ok_or_else(|| AlertError::InvalidChart("missing latitude".to_string()))?;
    let longitude = pick_f64(val, &["longitude"])
        .ok_or_else(|| AlertError::InvalidChart("missing longitude".to_string()))?;

    let zodiac_mode = match pick_str(val, &["zodiacMode", "zodiac_mode"]).unwrap_or("tropical") {
        "sidereal_lahiri" => ZodiacMode::SiderealLahiri,
        _ => ZodiacMode::Tropical,
    };
    let house_system = match pick_str(val, &["houseSystem", "house_system"]).unwrap_or("placidus") {
        "whole_sign" => NatalHouseSystem::WholeSign,
        "equal" => NatalHouseSystem::Equal,
        "koch" => NatalHouseSystem::Koch,
        "porphyry" => NatalHouseSystem::Porphyry,
        _ => NatalHouseSystem::Placidus,
    };
    let polar_fallback =
        match pick_str(val, &["polarFallback", "polar_fallback"]).unwrap_or("porphyry") {
            "whole_sign" => PolarHouseFallback::WholeSign,
            _ => PolarHouseFallback::Porphyry,
        };
    let node_mode = match pick_str(val, &["nodeMode", "node_mode"]).unwrap_or("true") {
        "mean" => NodeMode::Mean,
        _ => NodeMode::True,
    };
    let include_minor_aspects =
        pick_bool(val, &["includeMinor", "include_minor_aspects"]).unwrap_or(false);

    Ok(NatalChartRequest {
        birth: LocalBirthInput {
            date,
            time,
            timezone,
            disambiguation: None,
        },
        latitude,
        longitude,
        options: NatalChartOptions {
            zodiac_mode,
            house_system,
            polar_fallback,
            node_mode,
            include_minor_aspects,
            ..NatalChartOptions::default()
        },
    })
}

/// Scan the next 7 days (starting at `start_date`, evaluated at `12:00:00 UTC`) and return
/// unique peak transit contacts (`orb <= 1.0°`) keeping each pair's tightest orb and date.
pub fn scan_weekly_peak_transits(
    ephemeris: &EphemerisEngine,
    natal: &NatalChartRequest,
    start_date: Date,
) -> Result<Vec<WeeklyPeakTransitHit>, AlertError> {
    let mut best_by_key: HashMap<(String, String, String), WeeklyPeakTransitHit> = HashMap::new();
    let noon = Time::constant(12, 0, 0, 0);

    for offset in 0_i8..7 {
        let Ok(target_date) = start_date.checked_add(jiff::Span::new().days(i64::from(offset)))
        else {
            continue;
        };
        let req = TransitChartRequest {
            natal: natal.clone(),
            transit_time: LocalBirthInput {
                date: target_date,
                time: Some(noon),
                timezone: "UTC".to_string(),
                disambiguation: None,
            },
            transit_orbs: TransitOrbTable::default(),
        };
        let chart = compute_transit_chart(ephemeris, &req)?;
        let date_str = target_date.to_string();

        for asp in chart.aspects {
            if !asp.is_peak_intensity {
                continue;
            }
            let transit_body = asp.transit_body.display_name().to_string();
            let aspect = asp.aspect.display_name().to_string();
            let natal_point = asp.natal_point.display_name().to_string();
            let key = (transit_body.clone(), aspect.clone(), natal_point.clone());

            let should_replace = match best_by_key.get(&key) {
                None => true,
                Some(existing) => asp.orb < existing.orb,
            };
            if should_replace {
                best_by_key.insert(
                    key,
                    WeeklyPeakTransitHit {
                        date: date_str.clone(),
                        transit_body,
                        aspect,
                        natal_point,
                        orb: asp.orb,
                        motion: format!("{:?}", asp.motion).to_ascii_lowercase(),
                        nature: format!("{:?}", asp.nature).to_ascii_lowercase(),
                    },
                );
            }
        }
    }

    let mut hits: Vec<WeeklyPeakTransitHit> = best_by_key.into_values().collect();
    hits.sort_by(|a, b| a.orb.total_cmp(&b.orb));
    hits.truncate(12);
    Ok(hits)
}

/// Build HTML and plain-text bodies for the Weekly Peak Transit email digest.
#[must_use]
pub fn render_weekly_digest_email(
    display_name: &str,
    chart_label: &str,
    app_url: &str,
    hits: Vec<WeeklyPeakTransitHit>,
    unsubscribe_url: Option<&str>,
) -> RenderedDigest {
    let greeting_name = if display_name.trim().is_empty() {
        "Stargazer"
    } else {
        display_name.trim()
    };
    let safe_name = escape_html(greeting_name);
    let safe_chart = escape_html(chart_label);
    let safe_url = escape_html(app_url);

    let (unsub_html, unsub_text) = match unsubscribe_url {
        Some(url) => (
            format!(
                " · <a href=\"{}\" style=\"color:#94a3b8;text-decoration:underline;\">Unsubscribe / Pause Alerts</a>",
                escape_html(url)
            ),
            format!("\nUnsubscribe / pause weekly alerts: {url}\n"),
        ),
        None => (String::new(), String::new()),
    };

    let subject = if hits.is_empty() {
        format!("Natalis Weekly Transits — Calm Sky for {chart_label}")
    } else {
        format!(
            "Natalis Weekly Transits — {} Peak Hit{} for {chart_label}",
            hits.len(),
            if hits.len() == 1 { "" } else { "s" }
        )
    };

    let (html_rows, text_rows) = if hits.is_empty() {
        (
            "<tr><td colspan=\"4\" style=\"padding:12px;color:#98abc9;\">No exact (&lt;= 1.0°) peak transits over the next 7 days.</td></tr>".to_string(),
            "- No exact (<= 1.0°) peak transits over the next 7 days.".to_string(),
        )
    } else {
        let mut h = String::new();
        let mut t = String::new();
        for hit in &hits {
            h.push_str(&format!(
                "<tr>\
                   <td style=\"padding:8px 10px;border-bottom:1px solid #1e293b;color:#e2e8f0;\">{}</td>\
                   <td style=\"padding:8px 10px;border-bottom:1px solid #1e293b;color:#f5cb5c;\">{} {} {}</td>\
                   <td style=\"padding:8px 10px;border-bottom:1px solid #1e293b;color:#cbd5e1;font-family:monospace;\">{:.2}&deg;</td>\
                   <td style=\"padding:8px 10px;border-bottom:1px solid #1e293b;color:#94a3b8;\">{}</td>\
                 </tr>",
                escape_html(&hit.date),
                escape_html(&hit.transit_body),
                escape_html(&hit.aspect),
                escape_html(&hit.natal_point),
                hit.orb,
                escape_html(&hit.motion),
            ));
            t.push_str(&format!(
                "- {} | Transit {} {} Natal {} (orb {:.2}°, {})\n",
                hit.date, hit.transit_body, hit.aspect, hit.natal_point, hit.orb, hit.motion
            ));
        }
        (h, t)
    };

    let html = format!(
        "<!doctype html><html><body style=\"margin:0;padding:24px;background:#060913;color:#eef3ff;font-family:Inter,Segoe UI,Arial,sans-serif;\">\
         <div style=\"max-width:600px;margin:0 auto;background:#0c1222;border:1px solid #26314c;border-radius:14px;padding:24px;\">\
           <h2 style=\"margin:0 0 6px;color:#f5cb5c;\">&#10022; Natalis Weekly Peak Transits</h2>\
           <p style=\"margin:0 0 16px;color:#98abc9;font-size:14px;\">Hi {safe_name}, here are the tightest (&le; 1.0&deg;) upcoming transits for <strong>{safe_chart}</strong> over the next 7 days:</p>\
           <table style=\"width:100%;border-collapse:collapse;font-size:13px;\">\
             <thead><tr>\
               <th align=\"left\" style=\"padding:8px 10px;border-bottom:1px solid #334155;color:#94a3b8;\">Date (UTC)</th>\
               <th align=\"left\" style=\"padding:8px 10px;border-bottom:1px solid #334155;color:#94a3b8;\">Transit Aspect</th>\
               <th align=\"left\" style=\"padding:8px 10px;border-bottom:1px solid #334155;color:#94a3b8;\">Orb</th>\
               <th align=\"left\" style=\"padding:8px 10px;border-bottom:1px solid #334155;color:#94a3b8;\">Motion</th>\
             </tr></thead>\
             <tbody>{html_rows}</tbody>\
           </table>\
           <p style=\"margin:20px 0 0;\"><a href=\"{safe_url}\" style=\"display:inline-block;padding:10px 16px;border-radius:8px;background:#f5cb5c;color:#090e1c;text-decoration:none;font-weight:700;font-size:13px;\">Open Full Transit Bi-Wheel &rarr;</a></p>\
           <p style=\"margin:18px 0 0;font-size:11px;color:#64748b;border-top:1px solid #1e293b;padding-top:12px;\">Natalis readings and transit alerts are for entertainment and self-reflection only — not medical, legal, or financial advice.{unsub_html}</p>\
         </div></body></html>"
    );

    let text = format!(
        "Natalis Weekly Peak Transits for {chart_label}\n\n\
         Hi {greeting_name},\n\n\
         Upcoming exact (<= 1.0°) transits over the next 7 days:\n\n\
         {text_rows}\n\n\
         Open your chart: {app_url}\n\
         Note: For entertainment and self-reflection only.{unsub_text}"
    );

    RenderedDigest {
        subject,
        html,
        text,
        hits,
    }
}

/// Deliver a rendered digest via Resend's REST API (`POST /emails`).
pub async fn send_resend_email(
    client: &reqwest::Client,
    config: &AlertsConfig,
    to_email: &str,
    digest: &RenderedDigest,
    unsubscribe_url: Option<&str>,
) -> Result<(), AlertError> {
    let Some(api_key) = config
        .resend_api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(AlertError::NotConfigured);
    };

    let mut body = serde_json::json!({
        "from": config.email_from,
        "to": [to_email],
        "subject": digest.subject,
        "html": digest.html,
        "text": digest.text,
    });
    if let Some(url) = unsubscribe_url {
        body["headers"] = serde_json::json!({
            "List-Unsubscribe": format!("<{url}>"),
            "List-Unsubscribe-Post": "List-Unsubscribe=One-Click",
        });
    }

    let resp = client
        .post(&config.resend_api_url)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| AlertError::Delivery(e.to_string()))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(AlertError::Delivery(format!("HTTP {status}: {body}")));
    }
    Ok(())
}

/// Send a 6-digit email verification code via Resend.
///
/// Returns `Ok(false)` when `RESEND_API_KEY` is not configured (so local dev does not crash).
pub async fn send_verification_code_email(
    client: &reqwest::Client,
    config: &AlertsConfig,
    to_email: &str,
    display_name: &str,
    code: &str,
) -> Result<bool, AlertError> {
    let Some(api_key) = config
        .resend_api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(false);
    };

    let greeting = if display_name.trim().is_empty() {
        "there"
    } else {
        display_name.trim()
    };
    let safe_name = escape_html(greeting);
    let safe_code = escape_html(code.trim());
    let subject = format!("Your Natalis verification code: {}", code.trim());

    let html = format!(
        "<!doctype html><html><body style=\"margin:0;padding:24px;background:#060913;color:#eef3ff;font-family:Inter,Segoe UI,Arial,sans-serif;\">\
         <div style=\"max-width:480px;margin:0 auto;background:#0c1222;border:1px solid #26314c;border-radius:14px;padding:24px;text-align:center;\">\
           <h2 style=\"margin:0 0 8px;color:#f5cb5c;\">&#10022; Verify your Natalis email</h2>\
           <p style=\"margin:0 0 18px;color:#98abc9;font-size:14px;\">Hi {safe_name}, enter this 6-digit code in Natalis to unlock your free account:</p>\
           <div style=\"display:inline-block;padding:12px 24px;border-radius:10px;background:#111b33;border:1px solid #f5cb5c;color:#f5cb5c;font-size:28px;font-weight:700;letter-spacing:0.25em;font-family:monospace;\">{safe_code}</div>\
           <p style=\"margin:18px 0 0;color:#94a3b8;font-size:12px;\">This code expires in 15 minutes. If you didn&rsquo;t sign up for Natalis, you can safely ignore this email.</p>\
         </div></body></html>"
    );

    let text = format!(
        "Hi {greeting},\n\n\
         Your Natalis verification code is: {}\n\n\
         Enter this code in Natalis to verify your email address. It expires in 15 minutes.\n\
         If you did not request this, you can safely ignore this email.",
        code.trim()
    );

    let body = serde_json::json!({
        "from": config.email_from,
        "to": [to_email],
        "subject": subject,
        "html": html,
        "text": text,
    });

    let resp = client
        .post(&config.resend_api_url)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| AlertError::Delivery(e.to_string()))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(AlertError::Delivery(format!("HTTP {status}: {body}")));
    }

    Ok(true)
}

/// Load a user's transit alert preference row (returning default disabled prefs if absent).
pub async fn get_alert_pref(pool: &PgPool, user_id: Uuid) -> Result<TransitAlertPref, SaasError> {
    let row = sqlx::query(
        "SELECT enabled, saved_chart_id, timezone, last_sent_at::TEXT AS last_sent_at \
         FROM transit_alert_prefs WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    Ok(match row {
        Some(r) => TransitAlertPref {
            enabled: r.get("enabled"),
            saved_chart_id: r.get("saved_chart_id"),
            timezone: r.get("timezone"),
            last_sent_at: r.get("last_sent_at"),
        },
        None => TransitAlertPref {
            enabled: false,
            saved_chart_id: None,
            timezone: "UTC".to_string(),
            last_sent_at: None,
        },
    })
}

/// Save transit alert preferences after verifying ownership of `saved_chart_id` (if provided).
pub async fn upsert_alert_pref(
    pool: &PgPool,
    user_id: Uuid,
    enabled: bool,
    saved_chart_id: Option<Uuid>,
    timezone: &str,
) -> Result<TransitAlertPref, SaasError> {
    if let Some(chart_id) = saved_chart_id {
        let owned = sqlx::query("SELECT 1 FROM saved_charts WHERE id = $1 AND user_id = $2")
            .bind(chart_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
        if owned.is_none() {
            return Err(SaasError::ChartNotFound);
        }
    }

    let clean_tz = if timezone.trim().is_empty() {
        "UTC"
    } else {
        timezone.trim()
    };

    let row = sqlx::query(
        "INSERT INTO transit_alert_prefs (user_id, enabled, saved_chart_id, timezone, updated_at) \
         VALUES ($1, $2, $3, $4, NOW()) \
         ON CONFLICT (user_id) DO UPDATE SET \
             enabled = EXCLUDED.enabled, \
             saved_chart_id = EXCLUDED.saved_chart_id, \
             timezone = EXCLUDED.timezone, \
             updated_at = NOW() \
         RETURNING enabled, saved_chart_id, timezone, last_sent_at::TEXT AS last_sent_at",
    )
    .bind(user_id)
    .bind(enabled)
    .bind(saved_chart_id)
    .bind(clean_tz)
    .fetch_one(pool)
    .await?;

    Ok(TransitAlertPref {
        enabled: row.get("enabled"),
        saved_chart_id: row.get("saved_chart_id"),
        timezone: row.get("timezone"),
        last_sent_at: row.get("last_sent_at"),
    })
}

/// Pause weekly transit email alerts for `user_id` (used by 1-click unsubscribe links).
pub async fn disable_alert_pref(pool: &PgPool, user_id: Uuid) -> Result<(), SaasError> {
    sqlx::query(
        "UPDATE transit_alert_prefs SET enabled = FALSE, updated_at = NOW() WHERE user_id = $1",
    )
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Build the full signed 1-click unsubscribe URL for a user's transit digest email.
#[must_use]
pub fn build_unsubscribe_url(app_url: &str, auth: &AuthService, user_id: Uuid) -> Option<String> {
    let token = auth.issue_unsubscribe_token(user_id).ok()?;
    let base = app_url.trim().trim_end_matches('/');
    Some(format!(
        "{base}/api/v1/alerts/transits/unsubscribe?token={token}"
    ))
}

/// Mark `last_sent_at = NOW()` after a successful email delivery.
pub async fn mark_alert_sent(pool: &PgPool, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO transit_alert_prefs (user_id, enabled, last_sent_at, updated_at) \
         VALUES ($1, TRUE, NOW(), NOW()) \
         ON CONFLICT (user_id) DO UPDATE SET last_sent_at = NOW(), updated_at = NOW()",
    )
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Query Pro subscribers who have weekly alerts enabled and haven't received one in ~6.5 days.
pub async fn list_due_pro_alert_targets(pool: &PgPool) -> Result<Vec<DueAlertTarget>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT u.id AS user_id, u.email, u.display_name, sc.label AS chart_label, sc.birth_input \
         FROM transit_alert_prefs p \
         JOIN users u ON u.id = p.user_id \
         JOIN saved_charts sc ON sc.id = p.saved_chart_id AND sc.user_id = u.id \
         WHERE u.tier = 'pro' \
           AND p.enabled = TRUE \
           AND (p.last_sent_at IS NULL OR p.last_sent_at < NOW() - INTERVAL '6 days 12 hours')",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| DueAlertTarget {
            user_id: r.get("user_id"),
            email: r.get("email"),
            display_name: r.get("display_name"),
            chart_label: r.get("chart_label"),
            birth_input: r.get("birth_input"),
        })
        .collect())
}

/// Run one background batch sending weekly Peak Transit digests to all due Pro subscribers.
pub async fn run_due_weekly_digest_batch(
    pool: &PgPool,
    ephemeris: &EphemerisEngine,
    http: &reqwest::Client,
    config: &AlertsConfig,
    auth: &AuthService,
) -> usize {
    if !config.is_email_configured() {
        return 0;
    }
    let targets = match list_due_pro_alert_targets(pool).await {
        Ok(list) => list,
        Err(err) => {
            warn!("failed to query due transit alert targets: {err}");
            return 0;
        }
    };

    let today = jiff::tz::TimeZone::UTC
        .to_datetime(jiff::Timestamp::now())
        .date();
    let mut sent_count = 0_usize;

    for target in targets {
        let natal = match parse_saved_birth_input(&target.birth_input) {
            Ok(req) => req,
            Err(err) => {
                warn!(user_id = %target.user_id, "skipping invalid saved chart for alerts: {err}");
                continue;
            }
        };
        let hits = match scan_weekly_peak_transits(ephemeris, &natal, today) {
            Ok(h) => h,
            Err(err) => {
                warn!(user_id = %target.user_id, "transit scan failed: {err}");
                continue;
            }
        };
        let unsub_url = build_unsubscribe_url(&config.app_url, auth, target.user_id);
        let digest = render_weekly_digest_email(
            &target.display_name,
            &target.chart_label,
            &config.app_url,
            hits,
            unsub_url.as_deref(),
        );
        match send_resend_email(http, config, &target.email, &digest, unsub_url.as_deref()).await {
            Ok(()) => {
                if let Err(err) = mark_alert_sent(pool, target.user_id).await {
                    warn!(user_id = %target.user_id, "failed to update last_sent_at: {err}");
                }
                sent_count += 1;
            }
            Err(err) => {
                warn!(user_id = %target.user_id, "failed to send weekly transit digest: {err}");
            }
        }
    }

    if sent_count > 0 {
        info!(sent_count, "dispatched weekly Peak Transit digests");
    }
    sent_count
}

fn pick_str<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = val.get(*k).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn pick_bool(val: &Value, keys: &[&str]) -> Option<bool> {
    for k in keys {
        if let Some(b) = val.get(*k).and_then(Value::as_bool) {
            return Some(b);
        }
    }
    None
}

fn pick_f64(val: &Value, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(v) = val.get(*k) {
            if let Some(n) = v.as_f64() {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(parsed) = s.trim().parse::<f64>()
            {
                return Some(parsed);
            }
        }
    }
    None
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}
