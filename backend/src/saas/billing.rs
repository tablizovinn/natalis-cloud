// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lemon Squeezy billing integration (Phase 3):
//! - Personalized hosted checkout URLs (`Pro Monthly`, `Pro Yearly`, `Chart Pass`)
//! - Constant-time HMAC-SHA256 `X-Signature` webhook verification
//! - Idempotent `billing_events` ledger (prevents double-crediting retries)
//! - Subscription lifecycle sync (`users.tier` + `subscriptions` + `customer_portal_url`)
//! - One-time Chart Pass credits (`+3` reports, `+25` Q&As) and refund handling

use crate::saas::auth::normalize_email;
use crate::saas::store::{SaasError, UserRecord, find_user_by_email, find_user_by_id};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::fmt;
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Report credits granted by one `$4.99` Chart Pass purchase.
pub const CHART_PASS_REPORT_CREDITS: i32 = 3;
/// Ask-Chart Q&A credits granted by one `$4.99` Chart Pass purchase.
pub const CHART_PASS_ASK_CREDITS: i32 = 25;

/// Runtime configuration for Lemon Squeezy checkout links and webhook verification.
#[derive(Clone, Default)]
pub struct BillingConfig {
    pub webhook_secret: Option<String>,
    pub pro_monthly_checkout_url: Option<String>,
    pub pro_yearly_checkout_url: Option<String>,
    pub chart_pass_checkout_url: Option<String>,
    pub pro_monthly_variant_id: Option<String>,
    pub pro_yearly_variant_id: Option<String>,
    pub chart_pass_variant_id: Option<String>,
}

impl BillingConfig {
    #[must_use]
    pub fn is_webhook_configured(&self) -> bool {
        self.webhook_secret
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }

    #[must_use]
    pub fn is_checkout_configured(&self) -> bool {
        self.pro_monthly_checkout_url
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || self
                .pro_yearly_checkout_url
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            || self
                .chart_pass_checkout_url
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

impl fmt::Debug for BillingConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BillingConfig")
            .field(
                "webhook_secret",
                &self.webhook_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .field("pro_monthly_checkout_url", &self.pro_monthly_checkout_url)
            .field("pro_yearly_checkout_url", &self.pro_yearly_checkout_url)
            .field("chart_pass_checkout_url", &self.chart_pass_checkout_url)
            .field("pro_monthly_variant_id", &self.pro_monthly_variant_id)
            .field("pro_yearly_variant_id", &self.pro_yearly_variant_id)
            .field("chart_pass_variant_id", &self.chart_pass_variant_id)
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
    pub checkout_url: Option<String>,
}

/// Safe public summary of a user's latest Lemon Squeezy subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionSummary {
    pub plan: String,
    pub status: String,
    pub current_period_end: Option<String>,
    pub customer_portal_url: String,
}

/// Result returned after processing a verified Lemon Squeezy webhook.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookOutcome {
    pub event_name: String,
    pub applied: bool,
    pub duplicate: bool,
    pub detail: String,
}

/// Domain errors raised while validating or persisting Lemon Squeezy webhooks.
#[derive(Debug, Error)]
pub enum BillingError {
    #[error("Invalid webhook JSON payload: {0}")]
    InvalidPayload(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("SaaS store error: {0}")]
    Store(#[from] SaasError),
}

/// Build the public plan catalog with optional personalized Lemon Squeezy checkout URLs.
#[must_use]
pub fn build_plans_catalog(
    config: &BillingConfig,
    user: Option<&UserRecord>,
) -> Vec<BillingPlanInfo> {
    vec![
        BillingPlanInfo {
            id: "pro_monthly",
            name: "Natalis Pro Monthly",
            price_label: "$9.99 / mo",
            badge: "Most Popular",
            description: "60 full AI readings/mo, 200 chart Q&As/mo, all 6 engines, unlimited Cloud Vault.",
            checkout_url: config
                .pro_monthly_checkout_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|base| build_personalized_checkout_url(base, user, "pro_monthly")),
        },
        BillingPlanInfo {
            id: "pro_yearly",
            name: "Natalis Pro Yearly",
            price_label: "$79 / yr",
            badge: "Save 34%",
            description: "Everything in Pro Monthly billed annually ($6.58/mo effective).",
            checkout_url: config
                .pro_yearly_checkout_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|base| build_personalized_checkout_url(base, user, "pro_yearly")),
        },
        BillingPlanInfo {
            id: "chart_pass",
            name: "One-Time Chart Pass",
            price_label: "$4.99 once",
            badge: "No Subscription",
            description: "3 full Deep Dive reports + 25 grounded Q&A credits that never expire.",
            checkout_url: config
                .chart_pass_checkout_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|base| build_personalized_checkout_url(base, user, "chart_pass")),
        },
    ]
}

/// Append Lemon Squeezy pre-fill & custom metadata query params cleanly to a hosted checkout URL.
#[must_use]
pub fn build_personalized_checkout_url(
    base_url: &str,
    user: Option<&UserRecord>,
    plan_id: &str,
) -> String {
    let mut params = vec![(
        "checkout[custom][plan]".to_string(),
        percent_encode(plan_id),
    )];

    if let Some(u) = user {
        params.push(("checkout[email]".to_string(), percent_encode(&u.email)));
        let trimmed_name = u.display_name.trim();
        if !trimmed_name.is_empty() {
            params.push(("checkout[name]".to_string(), percent_encode(trimmed_name)));
        }
        params.push((
            "checkout[custom][user_id]".to_string(),
            percent_encode(&u.id.to_string()),
        ));
    }

    let query = params
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let sep = if base_url.contains('?') { '&' } else { '?' };
    format!("{base_url}{sep}{query}")
}

/// Verify Lemon Squeezy's hex-encoded HMAC-SHA256 `X-Signature` header in constant time.
#[must_use]
pub fn verify_lemon_squeezy_signature(secret: &str, raw_body: &[u8], signature_hex: &str) -> bool {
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

/// Process a signature-verified Lemon Squeezy webhook event atomically and idempotently.
pub async fn process_lemon_squeezy_webhook(
    pool: &PgPool,
    config: &BillingConfig,
    raw_body: &[u8],
) -> Result<WebhookOutcome, BillingError> {
    let payload: Value = serde_json::from_slice(raw_body)
        .map_err(|e| BillingError::InvalidPayload(e.to_string()))?;

    let meta = payload
        .get("meta")
        .ok_or_else(|| BillingError::InvalidPayload("missing 'meta' object".to_string()))?;
    let event_name = meta
        .get("event_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BillingError::InvalidPayload("missing 'meta.event_name'".to_string()))?
        .to_string();

    let data = payload
        .get("data")
        .ok_or_else(|| BillingError::InvalidPayload("missing 'data' object".to_string()))?;
    let resource_id = extract_id_string(data.get("id"))
        .ok_or_else(|| BillingError::InvalidPayload("missing 'data.id'".to_string()))?;
    let attrs = data.get("attributes").unwrap_or(&Value::Null);
    let custom_data = meta.get("custom_data").unwrap_or(&Value::Null);

    let payload_hash = hex::encode(Sha256::digest(raw_body));

    let event_key = match event_name.as_str() {
        "order_created" | "order_refunded" => format!("{event_name}:{resource_id}"),
        _ => {
            let version = attrs
                .get("updated_at")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| &payload_hash[..16]);
            format!("{event_name}:{resource_id}:{version}")
        }
    };

    let user = resolve_webhook_user(pool, custom_data, attrs).await?;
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
         VALUES ($1, 'lemon_squeezy', $2, $3, $4) \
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
        "subscription_created"
        | "subscription_updated"
        | "subscription_cancelled"
        | "subscription_resumed"
        | "subscription_expired"
        | "subscription_paused"
        | "subscription_unpaused"
        | "subscription_payment_success"
        | "subscription_payment_failed" => {
            let raw_status = attrs
                .get("status")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_else(|| match event_name.as_str() {
                    "subscription_expired" => "expired".to_string(),
                    "subscription_cancelled" => "cancelled".to_string(),
                    "subscription_paused" => "paused".to_string(),
                    "subscription_payment_failed" => "past_due".to_string(),
                    _ => "active".to_string(),
                });

            let status = if event_name == "subscription_expired" {
                "expired".to_string()
            } else {
                raw_status
            };

            let customer_id = extract_id_string(attrs.get("customer_id")).unwrap_or_default();
            let variant_id = extract_id_string(attrs.get("variant_id"));
            let plan = infer_plan_id(custom_data, variant_id.as_deref(), config, "pro_monthly");

            let period_end = attrs
                .get("ends_at")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    attrs
                        .get("renews_at")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                });

            let portal_url = attrs
                .get("urls")
                .and_then(|u| u.get("customer_portal"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();

            let sub_uuid = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO subscriptions \
                 (id, user_id, provider, external_subscription_id, external_customer_id, plan, status, current_period_end, customer_portal_url) \
                 VALUES ($1, $2, 'lemon_squeezy', $3, $4, $5, $6, $7::TIMESTAMPTZ, $8) \
                 ON CONFLICT (external_subscription_id) DO UPDATE SET \
                     external_customer_id = EXCLUDED.external_customer_id, \
                     plan = EXCLUDED.plan, \
                     status = EXCLUDED.status, \
                     current_period_end = COALESCE(EXCLUDED.current_period_end, subscriptions.current_period_end), \
                     customer_portal_url = CASE \
                         WHEN EXCLUDED.customer_portal_url <> '' THEN EXCLUDED.customer_portal_url \
                         ELSE subscriptions.customer_portal_url \
                     END, \
                     updated_at = NOW()",
            )
            .bind(sub_uuid)
            .bind(user.id)
            .bind(&resource_id)
            .bind(&customer_id)
            .bind(&plan)
            .bind(&status)
            .bind(period_end)
            .bind(portal_url)
            .execute(&mut *tx)
            .await?;

            // Recompute user tier from authoritative subscription rows.
            sqlx::query(
                "UPDATE users SET \
                     tier = CASE WHEN EXISTS ( \
                         SELECT 1 FROM subscriptions \
                         WHERE user_id = $1 AND status IN ('active', 'on_trial', 'cancelled') \
                     ) THEN 'pro' ELSE 'free' END, \
                     updated_at = NOW() \
                 WHERE id = $1",
            )
            .bind(user.id)
            .execute(&mut *tx)
            .await?;

            format!("subscription_synced:{status}")
        }
        "order_created" => {
            let order_status = attrs
                .get("status")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let variant_id = extract_id_string(
                attrs
                    .get("first_order_item")
                    .and_then(|item| item.get("variant_id")),
            )
            .or_else(|| extract_id_string(attrs.get("variant_id")));
            let is_chart_pass = is_chart_pass_order(custom_data, variant_id.as_deref(), config);

            if order_status == "paid" && is_chart_pass {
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
                "order_ignored".to_string()
            }
        }
        "order_refunded" => {
            let variant_id = extract_id_string(
                attrs
                    .get("first_order_item")
                    .and_then(|item| item.get("variant_id")),
            )
            .or_else(|| extract_id_string(attrs.get("variant_id")));
            if is_chart_pass_order(custom_data, variant_id.as_deref(), config) {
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
        "order_ignored" | "refund_ignored" | "event_ignored"
    );

    Ok(WebhookOutcome {
        event_name,
        applied,
        duplicate: false,
        detail: outcome_detail,
    })
}

async fn resolve_webhook_user(
    pool: &PgPool,
    custom_data: &Value,
    attrs: &Value,
) -> Result<Option<UserRecord>, BillingError> {
    if let Some(uid_str) = custom_data.get("user_id").and_then(Value::as_str)
        && let Ok(uid) = Uuid::parse_str(uid_str.trim())
        && let Some(user) = find_user_by_id(pool, uid).await?
    {
        return Ok(Some(user));
    }

    if let Some(email_raw) = attrs.get("user_email").and_then(Value::as_str)
        && let Ok(email) = normalize_email(email_raw)
    {
        return Ok(find_user_by_email(pool, &email).await?);
    }

    Ok(None)
}

fn infer_plan_id(
    custom_data: &Value,
    variant_id: Option<&str>,
    config: &BillingConfig,
    fallback: &str,
) -> String {
    if let Some(plan) = custom_data
        .get("plan")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return plan.to_string();
    }
    if let Some(vid) = variant_id {
        if config.pro_yearly_variant_id.as_deref() == Some(vid) {
            return "pro_yearly".to_string();
        }
        if config.pro_monthly_variant_id.as_deref() == Some(vid) {
            return "pro_monthly".to_string();
        }
        if config.chart_pass_variant_id.as_deref() == Some(vid) {
            return "chart_pass".to_string();
        }
    }
    fallback.to_string()
}

fn is_chart_pass_order(
    custom_data: &Value,
    variant_id: Option<&str>,
    config: &BillingConfig,
) -> bool {
    if custom_data
        .get("plan")
        .and_then(Value::as_str)
        .is_some_and(|p| p.trim() == "chart_pass")
    {
        return true;
    }
    matches!(
        (variant_id, config.chart_pass_variant_id.as_deref()),
        (Some(v), Some(cfg)) if !cfg.trim().is_empty() && v == cfg.trim()
    )
}

fn extract_id_string(val: Option<&Value>) -> Option<String> {
    let v = val?;
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let keep = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~'
        );
        if keep {
            out.push(char::from(byte));
        } else {
            out.push('%');
            let hex_pair = hex::encode_upper([byte]);
            out.push_str(&hex_pair);
        }
    }
    out
}
