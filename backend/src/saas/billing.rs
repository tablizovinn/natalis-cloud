// SPDX-License-Identifier: AGPL-3.0-or-later

//! Dodo Payments (`dodopayments.com`) Merchant of Record billing integration (Phase 3):
//! - Server-side hosted checkout session creation (`POST /checkouts`)
//! - Passwordless customer billing portal links (`POST /customers/{customer_id}/customer-portal/session`)
//! - Standard Webhooks HMAC-SHA256 verification (`webhook-id`, `webhook-timestamp`, `webhook-signature`)
//! - Idempotent `billing_events` ledger (prevents double-crediting retries)
//! - Subscription lifecycle sync (`users.tier` + `subscriptions`)
//! - One-time Chart Pass credits (`+3` reports, `+25` Q&As) and refund handling

use crate::saas::auth::normalize_email;
use crate::saas::store::{SaasError, UserRecord, find_user_by_email, find_user_by_id};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use hmac::{Hmac, Mac};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::fmt;
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Default Dodo Payments live-mode REST API base URL.
pub const DEFAULT_DODO_LIVE_API_URL: &str = "https://live.dodopayments.com";
/// Default Dodo Payments test-mode REST API base URL.
pub const DEFAULT_DODO_TEST_API_URL: &str = "https://test.dodopayments.com";
/// Maximum allowed clock skew for Standard Webhooks timestamps (seconds).
pub const WEBHOOK_TIMESTAMP_TOLERANCE_SECS: i64 = 300;

/// Report credits granted by one `$4.99` Chart Pass purchase.
pub const CHART_PASS_REPORT_CREDITS: i32 = 3;
/// Ask-Chart Q&A credits granted by one `$4.99` Chart Pass purchase.
pub const CHART_PASS_ASK_CREDITS: i32 = 25;

/// Runtime configuration for Dodo Payments checkout sessions, portal links, and webhook verification.
#[derive(Clone, Default)]
pub struct BillingConfig {
    pub api_key: Option<String>,
    pub webhook_secret: Option<String>,
    pub environment: Option<String>,
    pub api_base_url: Option<String>,
    pub return_url: Option<String>,
    pub pro_monthly_product_id: Option<String>,
    pub pro_yearly_product_id: Option<String>,
    pub chart_pass_product_id: Option<String>,
}

impl BillingConfig {
    #[must_use]
    pub fn is_webhook_configured(&self) -> bool {
        self.webhook_secret
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }

    #[must_use]
    pub fn is_api_configured(&self) -> bool {
        self.api_key
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }

    #[must_use]
    pub fn is_checkout_configured(&self) -> bool {
        self.is_api_configured()
            && (self.product_id_for_plan("pro_monthly").is_some()
                || self.product_id_for_plan("pro_yearly").is_some()
                || self.product_id_for_plan("chart_pass").is_some())
    }

    #[must_use]
    pub fn product_id_for_plan(&self, plan_id: &str) -> Option<&str> {
        let raw = match plan_id {
            "pro_monthly" => self.pro_monthly_product_id.as_deref(),
            "pro_yearly" => self.pro_yearly_product_id.as_deref(),
            "chart_pass" => self.chart_pass_product_id.as_deref(),
            _ => None,
        };
        raw.map(str::trim).filter(|s| !s.is_empty())
    }

    #[must_use]
    pub fn effective_api_base_url(&self) -> &str {
        if let Some(override_url) = self
            .api_base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return override_url.trim_end_matches('/');
        }
        if let Some(env) = self
            .environment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if env.eq_ignore_ascii_case("test") || env.eq_ignore_ascii_case("test_mode") {
                return DEFAULT_DODO_TEST_API_URL;
            }
            if env.eq_ignore_ascii_case("live") || env.eq_ignore_ascii_case("live_mode") {
                return DEFAULT_DODO_LIVE_API_URL;
            }
        }
        if self
            .api_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|k| k.starts_with("dodo_test_"))
        {
            DEFAULT_DODO_TEST_API_URL
        } else {
            DEFAULT_DODO_LIVE_API_URL
        }
    }
}

impl fmt::Debug for BillingConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BillingConfig")
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field(
                "webhook_secret",
                &self.webhook_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .field("environment", &self.environment)
            .field("api_base_url", &self.api_base_url)
            .field("return_url", &self.return_url)
            .field("pro_monthly_product_id", &self.pro_monthly_product_id)
            .field("pro_yearly_product_id", &self.pro_yearly_product_id)
            .field("chart_pass_product_id", &self.chart_pass_product_id)
            .finish()
    }
}

/// Public plan descriptor returned by `GET /api/v1/billing/plans`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillingPlanInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub price_label: &'static str,
    pub badge: &'static str,
    pub description: &'static str,
    pub available: bool,
}

/// Safe public summary of a user's latest Dodo Payments subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionSummary {
    pub plan: String,
    pub status: String,
    pub current_period_end: Option<String>,
    pub customer_portal_url: String,
}

/// Result returned after processing a verified Dodo Payments webhook.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookOutcome {
    pub event_name: String,
    pub applied: bool,
    pub duplicate: bool,
    pub detail: String,
}

/// Domain errors raised while creating checkout/portal sessions or processing webhooks.
#[derive(Debug, Error)]
pub enum BillingError {
    #[error("Billing is not configured: {0}")]
    NotConfigured(String),

    #[error("Invalid plan identifier: {0}")]
    InvalidPlan(String),

    #[error("Dodo Payments API error: {0}")]
    Upstream(String),

    #[error("Invalid webhook JSON payload: {0}")]
    InvalidPayload(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("SaaS store error: {0}")]
    Store(#[from] SaasError),
}

/// Build the public plan catalog indicating whether Dodo Payments checkout is configured per plan.
#[must_use]
pub fn build_plans_catalog(config: &BillingConfig) -> Vec<BillingPlanInfo> {
    let api_ready = config.is_api_configured();
    vec![
        BillingPlanInfo {
            id: "pro_monthly",
            name: "Natalis Pro Monthly",
            price_label: "$9.99 / mo",
            badge: "Most Popular",
            description: "60 full AI readings/mo, 200 chart Q&As/mo, all 6 engines, unlimited Cloud Vault.",
            available: api_ready && config.product_id_for_plan("pro_monthly").is_some(),
        },
        BillingPlanInfo {
            id: "pro_yearly",
            name: "Natalis Pro Yearly",
            price_label: "$79 / yr",
            badge: "Save 34%",
            description: "Everything in Pro Monthly billed annually ($6.58/mo effective).",
            available: api_ready && config.product_id_for_plan("pro_yearly").is_some(),
        },
        BillingPlanInfo {
            id: "chart_pass",
            name: "One-Time Chart Pass",
            price_label: "$4.99 once",
            badge: "No Subscription",
            description: "3 full Deep Dive reports + 25 grounded Q&A credits that never expire.",
            available: api_ready && config.product_id_for_plan("chart_pass").is_some(),
        },
    ]
}

/// Create a hosted Dodo Payments checkout session for an authenticated user and plan ID.
pub async fn create_dodo_checkout_session(
    http: &reqwest::Client,
    config: &BillingConfig,
    user: &UserRecord,
    plan_id: &str,
) -> Result<String, BillingError> {
    let clean_plan = plan_id.trim();
    if !matches!(clean_plan, "pro_monthly" | "pro_yearly" | "chart_pass") {
        return Err(BillingError::InvalidPlan(clean_plan.to_string()));
    }

    let api_key = config
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            BillingError::NotConfigured("DODO_PAYMENTS_API_KEY is not set".to_string())
        })?;

    let product_id = config.product_id_for_plan(clean_plan).ok_or_else(|| {
        BillingError::NotConfigured(format!(
            "Dodo Payments product ID for plan '{clean_plan}' is not configured"
        ))
    })?;

    let customer_name = {
        let trimmed = user.display_name.trim();
        if trimmed.is_empty() {
            user.email.as_str()
        } else {
            trimmed
        }
    };

    let mut body = json!({
        "product_cart": [
            {
                "product_id": product_id,
                "quantity": 1,
            }
        ],
        "customer": {
            "email": user.email,
            "name": customer_name,
        },
        "metadata": {
            "user_id": user.id.to_string(),
            "plan": clean_plan,
        },
    });

    if let Some(return_url) = config
        .return_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "return_url".to_string(),
            Value::String(return_url.to_string()),
        );
    }

    let endpoint = format!("{}/checkouts", config.effective_api_base_url());
    let resp = http
        .post(&endpoint)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| BillingError::Upstream(format!("checkout request failed: {e}")))?;

    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| BillingError::Upstream(format!("invalid checkout response JSON: {e}")))?;

    if !status.is_success() {
        let msg = payload
            .get("message")
            .or_else(|| payload.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("unexpected upstream status");
        return Err(BillingError::Upstream(format!("HTTP {status}: {msg}")));
    }

    payload
        .get("checkout_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| BillingError::Upstream("checkout response missing checkout_url".to_string()))
}

/// Request a passwordless Dodo Payments customer billing portal link for `customer_id`.
pub async fn create_dodo_portal_session(
    http: &reqwest::Client,
    config: &BillingConfig,
    customer_id: &str,
) -> Result<String, BillingError> {
    let api_key = config
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            BillingError::NotConfigured("DODO_PAYMENTS_API_KEY is not set".to_string())
        })?;

    let clean_customer_id = customer_id.trim();
    if clean_customer_id.is_empty() {
        return Err(BillingError::InvalidPayload(
            "missing Dodo Payments customer_id".to_string(),
        ));
    }

    let endpoint = format!(
        "{}/customers/{clean_customer_id}/customer-portal/session",
        config.effective_api_base_url()
    );
    let resp = http
        .post(&endpoint)
        .bearer_auth(api_key)
        .json(&json!({}))
        .send()
        .await
        .map_err(|e| BillingError::Upstream(format!("portal request failed: {e}")))?;

    let status = resp.status();
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| BillingError::Upstream(format!("invalid portal response JSON: {e}")))?;

    if !status.is_success() {
        let msg = payload
            .get("message")
            .or_else(|| payload.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("unexpected upstream status");
        return Err(BillingError::Upstream(format!("HTTP {status}: {msg}")));
    }

    payload
        .get("link")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| BillingError::Upstream("portal response missing link".to_string()))
}

/// Verify a Standard Webhooks HMAC-SHA256 signature (`webhook-id`, `webhook-timestamp`,
/// `webhook-signature`) against the base64 `whsec_...` secret in constant time.
#[must_use]
pub fn verify_dodo_signature(
    secret: &str,
    webhook_id: &str,
    webhook_timestamp: &str,
    raw_body: &[u8],
    signature_header: &str,
) -> bool {
    verify_dodo_signature_at(
        secret,
        webhook_id,
        webhook_timestamp,
        raw_body,
        signature_header,
        Timestamp::now().as_second(),
    )
}

fn verify_dodo_signature_at(
    secret: &str,
    webhook_id: &str,
    webhook_timestamp: &str,
    raw_body: &[u8],
    signature_header: &str,
    now_secs: i64,
) -> bool {
    let clean_secret = secret.trim();
    let clean_id = webhook_id.trim();
    let clean_ts = webhook_timestamp.trim();
    let clean_sig_header = signature_header.trim();

    if clean_secret.is_empty()
        || clean_id.is_empty()
        || clean_ts.is_empty()
        || clean_sig_header.is_empty()
    {
        return false;
    }

    let Ok(ts_secs) = clean_ts.parse::<i64>() else {
        return false;
    };
    if (now_secs - ts_secs).abs() > WEBHOOK_TIMESTAMP_TOLERANCE_SECS {
        return false;
    }

    let secret_b64 = clean_secret.strip_prefix("whsec_").unwrap_or(clean_secret);
    let Ok(secret_bytes) = BASE64_STANDARD.decode(secret_b64) else {
        return false;
    };
    if secret_bytes.is_empty() {
        return false;
    }

    let Ok(mut mac) = HmacSha256::new_from_slice(&secret_bytes) else {
        return false;
    };
    mac.update(clean_id.as_bytes());
    mac.update(b".");
    mac.update(clean_ts.as_bytes());
    mac.update(b".");
    mac.update(raw_body);
    let expected = mac.finalize().into_bytes();

    for token in clean_sig_header.split_ascii_whitespace() {
        let Some(sig_b64) = token.strip_prefix("v1,") else {
            continue;
        };
        let Ok(provided) = BASE64_STANDARD.decode(sig_b64) else {
            continue;
        };
        if provided.len() == expected.len()
            && bool::from(provided.as_slice().ct_eq(expected.as_slice()))
        {
            return true;
        }
    }

    false
}

/// Fetch the latest relevant subscription for `user_id` (preferring active/on_trial/cancelled).
pub async fn get_latest_subscription(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Option<SubscriptionSummary>, SaasError> {
    let row = sqlx::query(
        "SELECT plan, status, current_period_end::TEXT AS current_period_end, customer_portal_url \
         FROM subscriptions \
         WHERE user_id = $1 \
         ORDER BY CASE WHEN status IN ('active', 'on_trial', 'cancelled') THEN 0 ELSE 1 END ASC, \
                  updated_at DESC \
         LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| SubscriptionSummary {
        plan: r.get("plan"),
        status: r.get("status"),
        current_period_end: r.get("current_period_end"),
        customer_portal_url: r.get("customer_portal_url"),
    }))
}

/// Fetch the latest non-empty billing customer ID (`cus_...`) stored for `user_id`.
pub async fn get_latest_subscription_customer_id(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Option<String>, SaasError> {
    let row = sqlx::query(
        "SELECT external_customer_id \
         FROM subscriptions \
         WHERE user_id = $1 AND external_customer_id <> '' \
         ORDER BY CASE WHEN status IN ('active', 'on_trial', 'cancelled') THEN 0 ELSE 1 END ASC, \
                  updated_at DESC \
         LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    Ok(row
        .map(|r| r.get::<String, _>("external_customer_id"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

/// Process a signature-verified Dodo Payments webhook event atomically and idempotently.
pub async fn process_dodo_webhook(
    pool: &PgPool,
    config: &BillingConfig,
    webhook_id: &str,
    raw_body: &[u8],
) -> Result<WebhookOutcome, BillingError> {
    let payload: Value = serde_json::from_slice(raw_body)
        .map_err(|e| BillingError::InvalidPayload(e.to_string()))?;

    let event_name = payload
        .get("type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BillingError::InvalidPayload("missing 'type'".to_string()))?
        .to_string();

    let data = payload
        .get("data")
        .filter(|v| v.is_object())
        .ok_or_else(|| BillingError::InvalidPayload("missing 'data'".to_string()))?;

    let metadata = extract_metadata(data);
    let product_id = extract_nested_id(data.get("product_id")).or_else(|| {
        data.get("product_cart")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| extract_nested_id(item.get("product_id")))
    });
    let customer_id = extract_customer_id(data);
    let subscription_id = extract_nested_id(data.get("subscription_id"));
    let payment_id = extract_nested_id(data.get("payment_id"));
    let payload_hash = hex::encode(Sha256::digest(raw_body));

    let event_key = match event_name.as_str() {
        "payment.succeeded"
            if subscription_id.is_none()
                && is_chart_pass_order(metadata, product_id.as_deref(), config) =>
        {
            let pid = payment_id
                .clone()
                .unwrap_or_else(|| payload_hash[..16].to_string());
            format!("dodo:chart_pass:{pid}")
        }
        "refund.succeeded" => {
            let rid = extract_nested_id(data.get("refund_id"))
                .or_else(|| payment_id.clone())
                .unwrap_or_else(|| payload_hash[..16].to_string());
            format!("dodo:refund:{rid}")
        }
        _ => {
            let clean_wid = webhook_id.trim();
            if !clean_wid.is_empty() {
                format!("dodo:{clean_wid}")
            } else {
                format!("dodo:{event_name}:{}", &payload_hash[..16])
            }
        }
    };

    let user = resolve_webhook_user(pool, metadata, data, customer_id.as_deref()).await?;
    let Some(user) = user else {
        return Ok(WebhookOutcome {
            event_name,
            applied: false,
            duplicate: false,
            detail: "unknown_user".to_string(),
        });
    };

    let mut tx = pool.begin().await?;

    let inserted = sqlx::query(
        "INSERT INTO billing_events (event_key, provider, event_name, user_id, payload_hash) \
         VALUES ($1, 'dodo', $2, $3, $4) \
         ON CONFLICT (event_key) DO NOTHING \
         RETURNING event_key",
    )
    .bind(&event_key)
    .bind(&event_name)
    .bind(user.id)
    .bind(&payload_hash)
    .fetch_optional(&mut *tx)
    .await?;

    if inserted.is_none() {
        tx.commit().await?;
        return Ok(WebhookOutcome {
            event_name,
            applied: false,
            duplicate: true,
            detail: "duplicate_event_ignored".to_string(),
        });
    }

    let outcome_detail = match event_name.as_str() {
        "subscription.active"
        | "subscription.renewed"
        | "subscription.plan_changed"
        | "subscription.updated"
        | "subscription.cancelled"
        | "subscription.expired"
        | "subscription.on_hold"
        | "subscription.failed"
        | "subscription.paused" => {
            let sub_id = subscription_id.unwrap_or_else(|| "unknown".to_string());
            let status = map_dodo_subscription_status(&event_name, data);
            let plan = infer_plan_id(metadata, product_id.as_deref(), config, "pro_monthly");
            let period_end = data
                .get("next_billing_date")
                .or_else(|| data.get("expires_at"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            upsert_subscription_and_recompute_tier(
                &mut tx,
                user.id,
                &sub_id,
                customer_id.as_deref().unwrap_or_default(),
                &plan,
                &status,
                period_end,
            )
            .await?;

            format!("subscription_synced:{status}")
        }
        "payment.succeeded" => {
            if subscription_id.is_none()
                && is_chart_pass_order(metadata, product_id.as_deref(), config)
            {
                sqlx::query(
                    "UPDATE users SET \
                         report_credits = report_credits + $2, \
                         ask_credits = ask_credits + $3, \
                         updated_at = NOW() \
                     WHERE id = $1",
                )
                .bind(user.id)
                .bind(CHART_PASS_REPORT_CREDITS)
                .bind(CHART_PASS_ASK_CREDITS)
                .execute(&mut *tx)
                .await?;
                "chart_pass_credits_granted".to_string()
            } else {
                "payment_ignored".to_string()
            }
        }
        "refund.succeeded" => {
            let mut matches_chart_pass = subscription_id.is_none()
                && is_chart_pass_order(metadata, product_id.as_deref(), config);
            if !matches_chart_pass
                && subscription_id.is_none()
                && let Some(ref pid) = payment_id
            {
                let cp_key = format!("dodo:chart_pass:{pid}");
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM billing_events WHERE event_key = $1)",
                )
                .bind(&cp_key)
                .fetch_one(&mut *tx)
                .await?;
                matches_chart_pass = exists;
            }

            if matches_chart_pass {
                sqlx::query(
                    "UPDATE users SET \
                         report_credits = GREATEST(0, report_credits - $2), \
                         ask_credits = GREATEST(0, ask_credits - $3), \
                         updated_at = NOW() \
                     WHERE id = $1",
                )
                .bind(user.id)
                .bind(CHART_PASS_REPORT_CREDITS)
                .bind(CHART_PASS_ASK_CREDITS)
                .execute(&mut *tx)
                .await?;
                "chart_pass_credits_revoked".to_string()
            } else {
                "refund_ignored".to_string()
            }
        }
        _ => "event_ignored".to_string(),
    };

    tx.commit().await?;

    let applied = !matches!(
        outcome_detail.as_str(),
        "payment_ignored" | "refund_ignored" | "event_ignored"
    );

    Ok(WebhookOutcome {
        event_name,
        applied,
        duplicate: false,
        detail: outcome_detail,
    })
}

async fn upsert_subscription_and_recompute_tier(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    external_subscription_id: &str,
    external_customer_id: &str,
    plan: &str,
    status: &str,
    period_end: Option<&str>,
) -> Result<(), sqlx::Error> {
    let sub_uuid = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO subscriptions \
         (id, user_id, provider, external_subscription_id, external_customer_id, plan, status, current_period_end, customer_portal_url) \
         VALUES ($1, $2, 'dodo', $3, $4, $5, $6, $7::TIMESTAMPTZ, '') \
         ON CONFLICT (external_subscription_id) DO UPDATE SET \
             provider = 'dodo', \
             external_customer_id = CASE \
                 WHEN EXCLUDED.external_customer_id <> '' THEN EXCLUDED.external_customer_id \
                 ELSE subscriptions.external_customer_id \
             END, \
             plan = EXCLUDED.plan, \
             status = EXCLUDED.status, \
             current_period_end = COALESCE(EXCLUDED.current_period_end, subscriptions.current_period_end), \
             updated_at = NOW()",
    )
    .bind(sub_uuid)
    .bind(user_id)
    .bind(external_subscription_id)
    .bind(external_customer_id)
    .bind(plan)
    .bind(status)
    .bind(period_end)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        "UPDATE users SET \
             tier = CASE WHEN EXISTS ( \
                 SELECT 1 FROM subscriptions \
                 WHERE user_id = $1 AND status IN ('active', 'on_trial', 'cancelled') \
             ) THEN 'pro' ELSE 'free' END, \
             updated_at = NOW() \
         WHERE id = $1",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

fn map_dodo_subscription_status(event_name: &str, data: &Value) -> String {
    let cancel_at_period_end = data
        .get("cancel_at_next_billing_date")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let raw_status = data
        .get("status")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase());

    match event_name {
        "subscription.expired" | "subscription.failed" => "expired".to_string(),
        "subscription.on_hold" => "past_due".to_string(),
        "subscription.paused" => "paused".to_string(),
        "subscription.cancelled" => {
            if cancel_at_period_end && raw_status.as_deref() == Some("active") {
                "cancelled".to_string()
            } else {
                "expired".to_string()
            }
        }
        _ => {
            if cancel_at_period_end {
                return "cancelled".to_string();
            }
            match raw_status.as_deref() {
                Some("on_hold") => "past_due".to_string(),
                Some("paused") => "paused".to_string(),
                Some("cancelled" | "expired" | "failed") => "expired".to_string(),
                _ => "active".to_string(),
            }
        }
    }
}

async fn resolve_webhook_user(
    pool: &PgPool,
    metadata: &Value,
    data: &Value,
    customer_id: Option<&str>,
) -> Result<Option<UserRecord>, BillingError> {
    if let Some(uid_str) = metadata.get("user_id").and_then(Value::as_str)
        && let Ok(uid) = Uuid::parse_str(uid_str.trim())
        && let Some(user) = find_user_by_id(pool, uid).await?
    {
        return Ok(Some(user));
    }

    let email_candidate = data
        .get("customer")
        .and_then(|c| c.get("email"))
        .and_then(Value::as_str)
        .or_else(|| data.get("customer_email").and_then(Value::as_str))
        .or_else(|| data.get("email").and_then(Value::as_str));

    if let Some(email_raw) = email_candidate
        && let Ok(email) = normalize_email(email_raw)
        && let Some(user) = find_user_by_email(pool, &email).await?
    {
        return Ok(Some(user));
    }

    if let Some(cid) = customer_id.map(str::trim).filter(|s| !s.is_empty()) {
        let row = sqlx::query(
            "SELECT user_id FROM subscriptions \
             WHERE external_customer_id = $1 \
             ORDER BY updated_at DESC \
             LIMIT 1",
        )
        .bind(cid)
        .fetch_optional(pool)
        .await?;
        if let Some(r) = row {
            let uid: Uuid = r.get("user_id");
            return Ok(find_user_by_id(pool, uid).await?);
        }
    }

    Ok(None)
}

fn extract_metadata(data: &Value) -> &Value {
    data.get("metadata")
        .filter(|v| v.is_object())
        .unwrap_or(&Value::Null)
}

fn extract_customer_id(data: &Value) -> Option<String> {
    if let Some(cid) = extract_nested_id(data.get("customer_id")) {
        return Some(cid);
    }
    let cust = data.get("customer")?;
    extract_nested_id(cust.get("customer_id"))
        .or_else(|| extract_nested_id(cust.get("id")))
        .or_else(|| extract_nested_id(Some(cust)))
}

fn extract_nested_id(val: Option<&Value>) -> Option<String> {
    let v = val?;
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Object(map) => map.get("id").and_then(|id| extract_nested_id(Some(id))),
        _ => None,
    }
}

fn infer_plan_id(
    metadata: &Value,
    product_id: Option<&str>,
    config: &BillingConfig,
    fallback: &str,
) -> String {
    if let Some(plan) = metadata
        .get("plan")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return plan.to_string();
    }
    if let Some(pid) = product_id {
        if config.product_id_for_plan("pro_yearly") == Some(pid) {
            return "pro_yearly".to_string();
        }
        if config.product_id_for_plan("pro_monthly") == Some(pid) {
            return "pro_monthly".to_string();
        }
        if config.product_id_for_plan("chart_pass") == Some(pid) {
            return "chart_pass".to_string();
        }
    }
    fallback.to_string()
}

fn is_chart_pass_order(metadata: &Value, product_id: Option<&str>, config: &BillingConfig) -> bool {
    if metadata
        .get("plan")
        .and_then(Value::as_str)
        .is_some_and(|p| p.trim() == "chart_pass")
    {
        return true;
    }
    matches!(
        (product_id, config.product_id_for_plan("chart_pass")),
        (Some(p), Some(cfg)) if p == cfg
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign_header(secret_b64: &str, msg_id: &str, ts: &str, body: &[u8]) -> String {
        let key = BASE64_STANDARD.decode(secret_b64).unwrap_or_default();
        let mut mac = HmacSha256::new_from_slice(&key).unwrap_or_else(|_| {
            HmacSha256::new_from_slice(b"fallback").unwrap_or_else(|_| unreachable!())
        });
        mac.update(msg_id.as_bytes());
        mac.update(b".");
        mac.update(ts.as_bytes());
        mac.update(b".");
        mac.update(body);
        let sig = BASE64_STANDARD.encode(mac.finalize().into_bytes());
        format!("v1,{sig}")
    }

    #[test]
    fn standard_webhooks_signature_verification_handles_rotation_and_rejects_tampering() {
        let raw_secret = BASE64_STANDARD.encode(b"super-secret-dodo-key-0123456789");
        let whsec = format!("whsec_{raw_secret}");
        let msg_id = "msg_12345";
        let now = 1_800_000_000i64;
        let ts = now.to_string();
        let body = br#"{"type":"subscription.active","data":{}}"#;
        let good = sign_header(&raw_secret, msg_id, &ts, body);
        let rotated = format!("v1,AAAA {good}");

        assert!(verify_dodo_signature_at(
            &whsec, msg_id, &ts, body, &good, now
        ));
        assert!(verify_dodo_signature_at(
            &whsec, msg_id, &ts, body, &rotated, now
        ));
        assert!(!verify_dodo_signature_at(
            &whsec,
            msg_id,
            &ts,
            br#"{"type":"tampered"}"#,
            &good,
            now
        ));
        let stale_ts = (now - WEBHOOK_TIMESTAMP_TOLERANCE_SECS - 10).to_string();
        let stale_sig = sign_header(&raw_secret, msg_id, &stale_ts, body);
        assert!(!verify_dodo_signature_at(
            &whsec, msg_id, &stale_ts, body, &stale_sig, now
        ));
    }

    #[test]
    fn effective_api_base_url_respects_override_env_and_key_prefix() {
        let mut cfg = BillingConfig::default();
        assert_eq!(cfg.effective_api_base_url(), DEFAULT_DODO_LIVE_API_URL);

        cfg.api_key = Some("dodo_test_abc".to_string());
        assert_eq!(cfg.effective_api_base_url(), DEFAULT_DODO_TEST_API_URL);

        cfg.environment = Some("live_mode".to_string());
        assert_eq!(cfg.effective_api_base_url(), DEFAULT_DODO_LIVE_API_URL);

        cfg.environment = Some("test_mode".to_string());
        assert_eq!(cfg.effective_api_base_url(), DEFAULT_DODO_TEST_API_URL);

        cfg.api_base_url = Some("http://127.0.0.1:9999/".to_string());
        assert_eq!(cfg.effective_api_base_url(), "http://127.0.0.1:9999");
    }
}
