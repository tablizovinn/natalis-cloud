// SPDX-License-Identifier: AGPL-3.0-or-later

//! Creem (`creem.io`) Merchant of Record billing integration (Phase 3):
//! - Server-side hosted checkout session creation (`POST /v1/checkouts`)
//! - Passwordless customer billing portal links (`POST /v1/customers/billing`)
//! - Constant-time HMAC-SHA256 `creem-signature` webhook verification
//! - Idempotent `billing_events` ledger (prevents double-crediting retries)
//! - Subscription lifecycle sync (`users.tier` + `subscriptions`)
//! - One-time Chart Pass credits (`+3` reports, `+25` Q&As) and refund handling

use crate::saas::auth::normalize_email;
use crate::saas::store::{SaasError, UserRecord, find_user_by_email, find_user_by_id};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::fmt;
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Default Creem live-mode REST API base URL.
pub const DEFAULT_CREEM_LIVE_API_URL: &str = "https://api.creem.io";
/// Default Creem test-mode REST API base URL.
pub const DEFAULT_CREEM_TEST_API_URL: &str = "https://test-api.creem.io";

/// Report credits granted by one `$4.99` Chart Pass purchase.
pub const CHART_PASS_REPORT_CREDITS: i32 = 3;
/// Ask-Chart Q&A credits granted by one `$4.99` Chart Pass purchase.
pub const CHART_PASS_ASK_CREDITS: i32 = 25;

/// Runtime configuration for Creem checkout sessions, portal links, and webhook verification.
#[derive(Clone, Default)]
pub struct BillingConfig {
    pub api_key: Option<String>,
    pub webhook_secret: Option<String>,
    pub api_base_url: Option<String>,
    pub success_url: Option<String>,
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
        if self
            .api_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|k| k.starts_with("creem_test_"))
        {
            DEFAULT_CREEM_TEST_API_URL
        } else {
            DEFAULT_CREEM_LIVE_API_URL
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
            .field("api_base_url", &self.api_base_url)
            .field("success_url", &self.success_url)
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

/// Safe public summary of a user's latest Creem subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionSummary {
    pub plan: String,
    pub status: String,
    pub current_period_end: Option<String>,
    pub customer_portal_url: String,
}

/// Result returned after processing a verified Creem webhook.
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

    #[error("Creem API error: {0}")]
    Upstream(String),

    #[error("Invalid webhook JSON payload: {0}")]
    InvalidPayload(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("SaaS store error: {0}")]
    Store(#[from] SaasError),
}

/// Build the public plan catalog indicating whether Creem checkout is configured per plan.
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

/// Create a hosted Creem checkout session for an authenticated user and plan ID.
pub async fn create_creem_checkout_session(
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
        .ok_or_else(|| BillingError::NotConfigured("CREEM_API_KEY is not set".to_string()))?;

    let product_id = config.product_id_for_plan(clean_plan).ok_or_else(|| {
        BillingError::NotConfigured(format!(
            "Creem product ID for plan '{clean_plan}' is not configured"
        ))
    })?;

    let mut body = json!({
        "product_id": product_id,
        "units": 1,
        "request_id": format!("natalis:{clean_plan}:{}", Uuid::new_v4()),
        "customer": {
            "email": user.email,
        },
        "metadata": {
            "user_id": user.id.to_string(),
            "plan": clean_plan,
        },
    });

    if let Some(success_url) = config
        .success_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "success_url".to_string(),
            Value::String(success_url.to_string()),
        );
    }

    let endpoint = format!("{}/v1/checkouts", config.effective_api_base_url());
    let resp = http
        .post(&endpoint)
        .header("x-api-key", api_key)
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

/// Request a passwordless Creem customer billing portal URL for `customer_id`.
pub async fn create_creem_portal_session(
    http: &reqwest::Client,
    config: &BillingConfig,
    customer_id: &str,
) -> Result<String, BillingError> {
    let api_key = config
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BillingError::NotConfigured("CREEM_API_KEY is not set".to_string()))?;

    let clean_customer_id = customer_id.trim();
    if clean_customer_id.is_empty() {
        return Err(BillingError::InvalidPayload(
            "missing Creem customer_id".to_string(),
        ));
    }

    let endpoint = format!("{}/v1/customers/billing", config.effective_api_base_url());
    let resp = http
        .post(&endpoint)
        .header("x-api-key", api_key)
        .json(&json!({ "customer_id": clean_customer_id }))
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
        .get("customer_portal_link")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            BillingError::Upstream("portal response missing customer_portal_link".to_string())
        })
}

/// Verify Creem's hex-encoded HMAC-SHA256 `creem-signature` header in constant time.
#[must_use]
pub fn verify_creem_signature(secret: &str, raw_body: &[u8], signature_hex: &str) -> bool {
    let clean_secret = secret.trim();
    let clean_sig = signature_hex.trim();
    if clean_secret.is_empty() || clean_sig.is_empty() {
        return false;
    }

    let Ok(provided) = hex::decode(clean_sig) else {
        return false;
    };
    let Ok(mut mac) = HmacSha256::new_from_slice(clean_secret.as_bytes()) else {
        return false;
    };
    mac.update(raw_body);
    let expected = mac.finalize().into_bytes();

    if provided.len() != expected.len() {
        return false;
    }
    bool::from(provided.as_slice().ct_eq(expected.as_slice()))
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

/// Fetch the latest non-empty Creem customer ID (`cust_...`) stored for `user_id`.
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

/// Process a signature-verified Creem webhook event atomically and idempotently.
pub async fn process_creem_webhook(
    pool: &PgPool,
    config: &BillingConfig,
    raw_body: &[u8],
) -> Result<WebhookOutcome, BillingError> {
    let payload: Value = serde_json::from_slice(raw_body)
        .map_err(|e| BillingError::InvalidPayload(e.to_string()))?;

    let event_name = payload
        .get("eventType")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BillingError::InvalidPayload("missing 'eventType'".to_string()))?
        .to_string();

    let evt_id = extract_nested_id(payload.get("id"));
    let obj = payload
        .get("object")
        .filter(|v| v.is_object())
        .ok_or_else(|| BillingError::InvalidPayload("missing 'object'".to_string()))?;

    let metadata = extract_metadata(obj);
    let product_id = extract_nested_id(obj.get("product"))
        .or_else(|| extract_nested_id(obj.get("product_id")))
        .or_else(|| extract_nested_id(obj.get("order").and_then(|o| o.get("product"))));
    let customer_id = extract_nested_id(obj.get("customer"))
        .or_else(|| extract_nested_id(obj.get("customer_id")))
        .or_else(|| extract_nested_id(obj.get("order").and_then(|o| o.get("customer"))));
    let resource_id = extract_nested_id(obj.get("id")).unwrap_or_else(|| "unknown".to_string());

    let payload_hash = hex::encode(Sha256::digest(raw_body));

    let event_key = match event_name.as_str() {
        "checkout.completed" if is_chart_pass_order(metadata, product_id.as_deref(), config) => {
            let order_or_checkout_id =
                extract_nested_id(obj.get("order").and_then(|o| o.get("id")))
                    .unwrap_or_else(|| resource_id.clone());
            format!("creem:chart_pass:{order_or_checkout_id}")
        }
        "refund.created" => {
            let refund_id = extract_nested_id(obj.get("id"))
                .or_else(|| evt_id.clone())
                .unwrap_or_else(|| payload_hash[..16].to_string());
            format!("creem:refund:{refund_id}")
        }
        _ => match evt_id {
            Some(ref id) => format!("creem:{id}"),
            None => format!("creem:{event_name}:{resource_id}:{}", &payload_hash[..16]),
        },
    };

    let user = resolve_webhook_user(pool, metadata, obj, customer_id.as_deref()).await?;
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
         VALUES ($1, 'creem', $2, $3, $4) \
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
        | "subscription.paid"
        | "subscription.trialing"
        | "subscription.update"
        | "subscription.scheduled_cancel"
        | "subscription.canceled"
        | "subscription.expired"
        | "subscription.past_due"
        | "subscription.paused"
        | "subscription.unpaid" => {
            let status = map_creem_subscription_status(&event_name, obj);
            let plan = infer_plan_id(metadata, product_id.as_deref(), config, "pro_monthly");
            let period_end = obj
                .get("current_period_end_date")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            upsert_subscription_and_recompute_tier(
                &mut tx,
                user.id,
                &resource_id,
                customer_id.as_deref().unwrap_or_default(),
                &plan,
                &status,
                period_end,
            )
            .await?;

            format!("subscription_synced:{status}")
        }
        "checkout.completed" => {
            let order_status = obj
                .get("order")
                .and_then(|o| o.get("status"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let checkout_status = obj
                .get("status")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let paid_or_completed = order_status == "paid" || checkout_status == "completed";

            if is_chart_pass_order(metadata, product_id.as_deref(), config) && paid_or_completed {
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
            } else if let Some(sub_id) = extract_nested_id(obj.get("subscription")) {
                let plan = infer_plan_id(metadata, product_id.as_deref(), config, "pro_monthly");
                let period_end = obj
                    .get("subscription")
                    .and_then(|s| s.get("current_period_end_date"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                upsert_subscription_and_recompute_tier(
                    &mut tx,
                    user.id,
                    &sub_id,
                    customer_id.as_deref().unwrap_or_default(),
                    &plan,
                    "active",
                    period_end,
                )
                .await?;

                "subscription_synced:active".to_string()
            } else {
                "checkout_ignored".to_string()
            }
        }
        "refund.created" => {
            let has_subscription = extract_nested_id(obj.get("subscription")).is_some()
                || extract_nested_id(obj.get("subscription_id")).is_some();
            let is_one_time_order = obj
                .get("order")
                .and_then(|o| o.get("type"))
                .and_then(Value::as_str)
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("one_time"));

            if !has_subscription
                && (is_chart_pass_order(metadata, product_id.as_deref(), config)
                    || is_one_time_order)
            {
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
        "checkout_ignored" | "refund_ignored" | "event_ignored"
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
         VALUES ($1, $2, 'creem', $3, $4, $5, $6, $7::TIMESTAMPTZ, '') \
         ON CONFLICT (external_subscription_id) DO UPDATE SET \
             provider = 'creem', \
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

fn map_creem_subscription_status(event_name: &str, obj: &Value) -> String {
    match event_name {
        "subscription.scheduled_cancel" => "cancelled".to_string(),
        "subscription.canceled" | "subscription.expired" => "expired".to_string(),
        "subscription.past_due" => "past_due".to_string(),
        "subscription.paused" => "paused".to_string(),
        "subscription.unpaid" => "unpaid".to_string(),
        "subscription.trialing" => "on_trial".to_string(),
        _ => {
            if obj
                .get("cancel_at_period_end")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return "cancelled".to_string();
            }
            match obj
                .get("status")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("trialing") => "on_trial".to_string(),
                Some("canceled" | "cancelled" | "expired") => "expired".to_string(),
                Some("past_due") => "past_due".to_string(),
                Some("paused") => "paused".to_string(),
                Some("unpaid") => "unpaid".to_string(),
                _ => "active".to_string(),
            }
        }
    }
}

async fn resolve_webhook_user(
    pool: &PgPool,
    metadata: &Value,
    obj: &Value,
    customer_id: Option<&str>,
) -> Result<Option<UserRecord>, BillingError> {
    if let Some(uid_str) = metadata.get("user_id").and_then(Value::as_str)
        && let Ok(uid) = Uuid::parse_str(uid_str.trim())
        && let Some(user) = find_user_by_id(pool, uid).await?
    {
        return Ok(Some(user));
    }

    let email_candidate = obj
        .get("customer")
        .and_then(|c| c.get("email"))
        .and_then(Value::as_str)
        .or_else(|| {
            obj.get("order")
                .and_then(|o| o.get("customer_email"))
                .and_then(Value::as_str)
        })
        .or_else(|| obj.get("email").and_then(Value::as_str));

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

fn extract_metadata(obj: &Value) -> &Value {
    obj.get("metadata")
        .filter(|v| v.is_object())
        .or_else(|| {
            obj.get("subscription")
                .and_then(|s| s.get("metadata"))
                .filter(|v| v.is_object())
        })
        .unwrap_or(&Value::Null)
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
