// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Phase 3 Lemon Squeezy billing & HMAC webhooks:
//! - `GET /api/v1/billing/plans` returns personalized checkout URLs when authenticated
//! - `POST /api/v1/billing/webhook` rejects missing/tampered signatures (`401`) and unset secrets (`503`)
//! - Subscription lifecycle (`subscription_created` -> `cancelled` -> `expired`) syncs `users.tier` & portal URL
//! - Chart Pass `order_created` grants credits strictly once (idempotent on duplicate retry) and `order_refunded` revokes them

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use hmac::{Hmac, Mac};
use natalis::api::{ApiConfig, AppState, build_router};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter};
use natalis::saas::{
    AuthService, BillingConfig, CHART_PASS_ASK_CREDITS, CHART_PASS_REPORT_CREDITS,
};
use sha2::Sha256;
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

const WEBHOOK_SECRET: &str = "test-ls-webhook-secret-9876543210";

fn sign_payload(secret: &str, body: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())?;
    mac.update(body);
    Ok(hex::encode(mac.finalize().into_bytes()))
}

async fn build_billing_app(
    billing: BillingConfig,
) -> Result<(Router, PgPool), Box<dyn std::error::Error>> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");

    let ephemeris = Arc::new(EphemerisEngine::new(&ephe_dir)?);
    let pool = connect_pool(&database_url).await?;
    run_migrations(&pool).await?;

    let llm_cfg = LlmConfig::cloud(
        "http://127.0.0.1:9/v1/chat/completions".to_string(),
        Some("sk-unused".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        8,
    );
    let state = AppState {
        ephemeris,
        pool: pool.clone(),
        interpreter: LlmInterpreter::from_config(llm_cfg, reqwest::Client::new()),
    };
    let api_cfg = ApiConfig {
        auth_required: true,
        auth: AuthService::new(b"0123456789abcdef0123456789abcdef".to_vec(), false)?,
        billing,
        api_rate_burst: 200,
        api_rate_per_sec: 50.0,
        ..Default::default()
    };

    Ok((build_router(state, &api_cfg), pool))
}

fn sample_billing_config() -> BillingConfig {
    BillingConfig {
        webhook_secret: Some(WEBHOOK_SECRET.to_string()),
        pro_monthly_checkout_url: Some(
            "https://natalis.lemonsqueezy.com/checkout/buy/pro-mo".to_string(),
        ),
        pro_yearly_checkout_url: Some(
            "https://natalis.lemonsqueezy.com/checkout/buy/pro-yr".to_string(),
        ),
        chart_pass_checkout_url: Some(
            "https://natalis.lemonsqueezy.com/checkout/buy/chart-pass".to_string(),
        ),
        pro_monthly_variant_id: Some("101".to_string()),
        pro_yearly_variant_id: Some("102".to_string()),
        chart_pass_variant_id: Some("103".to_string()),
    }
}

async fn register_test_user(
    app: &Router,
    email: &str,
) -> Result<(Uuid, String), Box<dyn std::error::Error>> {
    let body = serde_json::json!({
        "email": email,
        "password": "super-secure-password",
        "display_name": "Billing Tester",
        "accept_terms": true
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1024 * 64).await?)?;
    let id_str = json
        .pointer("/user/id")
        .and_then(|v| v.as_str())
        .ok_or("missing user.id")?;
    let token = json
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or("missing token")?
        .to_string();
    Ok((Uuid::parse_str(id_str)?, token))
}

async fn cleanup_billing_user(pool: &PgPool, uid: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM billing_events WHERE user_id = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn billing_plans_personalizes_checkout_urls_for_authenticated_user()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool) = build_billing_app(sample_billing_config()).await?;
    let email = format!("plans-{}@example.com", Uuid::new_v4());
    let (uid, token) = register_test_user(&app, &email).await?;

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/billing/plans")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(json.get("configured").and_then(|v| v.as_bool()), Some(true));
    let plans = json
        .get("plans")
        .and_then(|v| v.as_array())
        .ok_or("missing plans array")?;
    assert_eq!(plans.len(), 3);

    let pro_url = plans[0]
        .get("checkout_url")
        .and_then(|v| v.as_str())
        .ok_or("missing pro_monthly checkout_url")?;
    assert!(pro_url.contains("checkout[custom][plan]=pro_monthly"));
    assert!(pro_url.contains(&format!("checkout[custom][user_id]={uid}")));
    assert!(pro_url.contains("checkout[email]="));

    cleanup_billing_user(&pool, uid).await?;
    Ok(())
}

#[tokio::test]
async fn webhook_rejects_missing_or_tampered_signature() -> Result<(), Box<dyn std::error::Error>> {
    let (app_unconfigured, _pool) = build_billing_app(BillingConfig::default()).await?;
    let r_unconf = app_unconfigured
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/billing/webhook")
                .body(Body::from("{}"))?,
        )
        .await?;
    assert_eq!(r_unconf.status(), StatusCode::SERVICE_UNAVAILABLE);

    let (app, _pool) = build_billing_app(sample_billing_config()).await?;
    let payload = br#"{"meta":{"event_name":"order_created"},"data":{"id":"1"}}"#;

    let r_missing = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/billing/webhook")
                .body(Body::from(payload.to_vec()))?,
        )
        .await?;
    assert_eq!(r_missing.status(), StatusCode::UNAUTHORIZED);

    let r_bad = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/billing/webhook")
                .header("x-signature", "deadbeef00112233")
                .body(Body::from(payload.to_vec()))?,
        )
        .await?;
    assert_eq!(r_bad.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn webhook_subscription_lifecycle_upgrades_and_downgrades_tier()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool) = build_billing_app(sample_billing_config()).await?;
    let email = format!("sub-{}@example.com", Uuid::new_v4());
    let (uid, token) = register_test_user(&app, &email).await?;
    let sub_id = format!("sub-{}", Uuid::new_v4());

    let send_webhook = |payload: serde_json::Value| {
        let app = app.clone();
        async move {
            let bytes = payload.to_string().into_bytes();
            let sig = sign_payload(WEBHOOK_SECRET, &bytes)?;
            let resp = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/billing/webhook")
                        .header("content-type", "application/json")
                        .header("x-signature", sig)
                        .body(Body::from(bytes))?,
                )
                .await
                .unwrap_or_else(|never| match never {});
            Ok::<_, Box<dyn std::error::Error>>(resp)
        }
    };

    // 1. subscription_created -> upgrades user to Pro + stores portal URL.
    let created = send_webhook(serde_json::json!({
        "meta": {
            "event_name": "subscription_created",
            "custom_data": { "user_id": uid.to_string(), "plan": "pro_monthly" }
        },
        "data": {
            "id": sub_id,
            "attributes": {
                "customer_id": 4242,
                "variant_id": 101,
                "user_email": email,
                "status": "active",
                "renews_at": "2027-01-31T00:00:00Z",
                "updated_at": "2026-12-31T03:00:00Z",
                "urls": {
                    "customer_portal": "https://natalis.lemonsqueezy.com/billing?token=abc"
                }
            }
        }
    }))
    .await?;
    assert_eq!(created.status(), StatusCode::OK);

    let me_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(me_resp.status(), StatusCode::OK);
    let me_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(me_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        me_json.pointer("/user/tier").and_then(|v| v.as_str()),
        Some("pro")
    );
    assert_eq!(
        me_json
            .pointer("/subscription/customer_portal_url")
            .and_then(|v| v.as_str()),
        Some("https://natalis.lemonsqueezy.com/billing?token=abc")
    );

    // 2. subscription_cancelled -> remains Pro during remaining paid period.
    let cancelled = send_webhook(serde_json::json!({
        "meta": {
            "event_name": "subscription_cancelled",
            "custom_data": { "user_id": uid.to_string(), "plan": "pro_monthly" }
        },
        "data": {
            "id": sub_id,
            "attributes": {
                "customer_id": 4242,
                "variant_id": 101,
                "status": "cancelled",
                "ends_at": "2027-01-31T00:00:00Z",
                "updated_at": "2026-12-31T04:00:00Z"
            }
        }
    }))
    .await?;
    assert_eq!(cancelled.status(), StatusCode::OK);
    let tier_after_cancel: (String,) = sqlx::query_as("SELECT tier FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(tier_after_cancel.0, "pro");

    // 3. subscription_expired -> downgrades cleanly back to Free.
    let expired = send_webhook(serde_json::json!({
        "meta": {
            "event_name": "subscription_expired",
            "custom_data": { "user_id": uid.to_string(), "plan": "pro_monthly" }
        },
        "data": {
            "id": sub_id,
            "attributes": {
                "customer_id": 4242,
                "variant_id": 101,
                "status": "expired",
                "updated_at": "2027-01-31T00:05:00Z"
            }
        }
    }))
    .await?;
    assert_eq!(expired.status(), StatusCode::OK);
    let tier_after_expire: (String,) = sqlx::query_as("SELECT tier FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(tier_after_expire.0, "free");

    cleanup_billing_user(&pool, uid).await?;
    Ok(())
}

#[tokio::test]
async fn webhook_chart_pass_order_credits_idempotently_and_handles_refund()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool) = build_billing_app(sample_billing_config()).await?;
    let email = format!("pass-{}@example.com", Uuid::new_v4());
    let (uid, _token) = register_test_user(&app, &email).await?;
    let order_id = format!("ord-{}", Uuid::new_v4());

    let send_webhook = |payload: serde_json::Value| {
        let app = app.clone();
        async move {
            let bytes = payload.to_string().into_bytes();
            let sig = sign_payload(WEBHOOK_SECRET, &bytes)?;
            let resp = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/billing/webhook")
                        .header("content-type", "application/json")
                        .header("x-signature", sig)
                        .body(Body::from(bytes))?,
                )
                .await
                .unwrap_or_else(|never| match never {});
            let json: serde_json::Value =
                serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1024 * 64).await?)?;
            Ok::<_, Box<dyn std::error::Error>>(json)
        }
    };

    let order_payload = serde_json::json!({
        "meta": {
            "event_name": "order_created",
            "custom_data": { "user_id": uid.to_string(), "plan": "chart_pass" }
        },
        "data": {
            "id": order_id,
            "attributes": {
                "user_email": email,
                "status": "paid",
                "first_order_item": { "variant_id": 103 }
            }
        }
    });

    let first = send_webhook(order_payload.clone()).await?;
    assert_eq!(first.get("applied").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        first.get("duplicate").and_then(|v| v.as_bool()),
        Some(false)
    );

    // Duplicate retry must be ignored (no double-credit).
    let retry = send_webhook(order_payload).await?;
    assert_eq!(retry.get("applied").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(retry.get("duplicate").and_then(|v| v.as_bool()), Some(true));

    let credits: (i32, i32) =
        sqlx::query_as("SELECT report_credits, ask_credits FROM users WHERE id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert_eq!(credits.0, CHART_PASS_REPORT_CREDITS);
    assert_eq!(credits.1, CHART_PASS_ASK_CREDITS);

    // Refund revokes credits safely back to 0.
    let refund = send_webhook(serde_json::json!({
        "meta": {
            "event_name": "order_refunded",
            "custom_data": { "user_id": uid.to_string(), "plan": "chart_pass" }
        },
        "data": {
            "id": order_id,
            "attributes": {
                "user_email": email,
                "status": "refunded",
                "first_order_item": { "variant_id": 103 }
            }
        }
    }))
    .await?;
    assert_eq!(refund.get("applied").and_then(|v| v.as_bool()), Some(true));

    let after_refund: (i32, i32) =
        sqlx::query_as("SELECT report_credits, ask_credits FROM users WHERE id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert_eq!(after_refund, (0, 0));

    cleanup_billing_user(&pool, uid).await?;
    Ok(())
}
