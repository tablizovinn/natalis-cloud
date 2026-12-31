// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Phase 3 Dodo Payments (`dodopayments.com`) billing & Standard Webhooks:
//! - `GET /api/v1/billing/plans` returns plan availability for all 3 products
//! - `POST /api/v1/billing/checkout` creates a server-side Dodo Payments checkout session and returns `checkout_url`
//! - `POST /api/v1/billing/webhook` rejects missing/tampered `webhook-signature` (`401`) and unset secrets (`503`)
//! - Subscription lifecycle (`subscription.active` -> `subscription.cancelled` -> `subscription.expired`) syncs `users.tier` and enables `POST /api/v1/billing/portal`
//! - Chart Pass `payment.succeeded` grants credits strictly once (idempotent on duplicate retry) and `refund.succeeded` revokes them

use axum::body::Body;
use axum::extract::Path;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::post;
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use hmac::{Hmac, Mac};
use jiff::Timestamp;
use natalis::api::{ApiConfig, AppState, build_router};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter};
use natalis::saas::{
    AuthService, BillingConfig, CHART_PASS_ASK_CREDITS, CHART_PASS_REPORT_CREDITS,
};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

const DODO_API_KEY: &str = "dodo_test_api_key_12345";
const WEBHOOK_SECRET: &str = "whsec_ZDJlLWRvZG8td2ViaG9vay1zZWNyZXQtMDEyMzQ1Njc4OQ==";

fn sign_standard_webhook(
    secret: &str,
    webhook_id: &str,
    webhook_ts: &str,
    body: &[u8],
) -> Result<String, Box<dyn std::error::Error>> {
    let key = BASE64_STANDARD.decode(secret.strip_prefix("whsec_").unwrap_or(secret))?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key)?;
    mac.update(webhook_id.as_bytes());
    mac.update(b".");
    mac.update(webhook_ts.as_bytes());
    mac.update(b".");
    mac.update(body);
    Ok(format!(
        "v1,{}",
        BASE64_STANDARD.encode(mac.finalize().into_bytes())
    ))
}

async fn spawn_mock_dodo_server() -> Result<String, Box<dyn std::error::Error>> {
    let expected_auth = format!("Bearer {DODO_API_KEY}");
    let auth_checkout = expected_auth.clone();
    let auth_portal = expected_auth;

    let app = Router::new()
        .route(
            "/checkouts",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let auth_checkout = auth_checkout.clone();
                async move {
                    let auth = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth != auth_checkout {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "error": "invalid_api_key" })),
                        );
                    }
                    let product_id = body
                        .pointer("/product_cart/0/product_id")
                        .and_then(Value::as_str)
                        .unwrap_or("missing");
                    let user_id = body
                        .pointer("/metadata/user_id")
                        .and_then(Value::as_str)
                        .unwrap_or("missing");
                    (
                        StatusCode::OK,
                        Json(json!({
                            "session_id": "cks_test_123",
                            "checkout_url": format!("https://test.checkout.dodopayments.com/session/cks_test_123?product={product_id}&uid={user_id}")
                        })),
                    )
                }
            }),
        )
        .route(
            "/customers/{customer_id}/customer-portal/session",
            post(move |headers: HeaderMap, Path(customer_id): Path<String>| {
                let auth_portal = auth_portal.clone();
                async move {
                    let auth = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth != auth_portal {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "error": "invalid_api_key" })),
                        );
                    }
                    (
                        StatusCode::OK,
                        Json(json!({
                            "link": format!("https://customer.dodopayments.com/portal/{customer_id}")
                        })),
                    )
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(format!("http://{addr}"))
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

fn sample_billing_config(api_base_url: Option<String>) -> BillingConfig {
    BillingConfig {
        api_key: Some(DODO_API_KEY.to_string()),
        webhook_secret: Some(WEBHOOK_SECRET.to_string()),
        environment: Some("test_mode".to_string()),
        api_base_url,
        return_url: Some("https://natalischart.com/?billing=success".to_string()),
        pro_monthly_product_id: Some("pdt_pro_monthly".to_string()),
        pro_yearly_product_id: Some("pdt_pro_yearly".to_string()),
        chart_pass_product_id: Some("pdt_chart_pass".to_string()),
        ..Default::default()
    }
}

async fn register_test_user(
    app: &Router,
    email: &str,
) -> Result<(Uuid, String), Box<dyn std::error::Error>> {
    let body = json!({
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
    let json: Value =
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
async fn billing_plans_and_checkout_create_dodo_session() -> Result<(), Box<dyn std::error::Error>>
{
    let mock_url = spawn_mock_dodo_server().await?;
    let (app, pool) = build_billing_app(sample_billing_config(Some(mock_url))).await?;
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
    let plans_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        plans_json.get("configured").and_then(Value::as_bool),
        Some(true)
    );
    let plans = plans_json
        .get("plans")
        .and_then(Value::as_array)
        .ok_or("missing plans array")?;
    assert_eq!(plans.len(), 3);
    assert!(
        plans
            .iter()
            .all(|p| p.get("available").and_then(Value::as_bool) == Some(true))
    );

    let checkout_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/billing/checkout")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "plan": "pro_monthly" }).to_string()))?,
        )
        .await?;
    assert_eq!(checkout_resp.status(), StatusCode::OK);
    let checkout_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(checkout_resp.into_body(), 1024 * 64).await?)?;
    let checkout_url = checkout_json
        .get("checkout_url")
        .and_then(Value::as_str)
        .ok_or("missing checkout_url")?;
    assert!(checkout_url.contains("product=pdt_pro_monthly"));
    assert!(checkout_url.contains(&format!("uid={uid}")));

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

    let (app, _pool) = build_billing_app(sample_billing_config(None)).await?;
    let payload = br#"{"type":"payment.succeeded","data":{"payment_id":"pay_1"}}"#;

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

    let ts = Timestamp::now().as_second().to_string();
    let r_bad = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/billing/webhook")
                .header("webhook-id", "msg_bad")
                .header("webhook-timestamp", ts)
                .header("webhook-signature", "v1,aW52YWxpZA==")
                .body(Body::from(payload.to_vec()))?,
        )
        .await?;
    assert_eq!(r_bad.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn webhook_subscription_lifecycle_upgrades_enables_portal_and_downgrades()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_url = spawn_mock_dodo_server().await?;
    let (app, pool) = build_billing_app(sample_billing_config(Some(mock_url))).await?;
    let email = format!("sub-{}@example.com", Uuid::new_v4());
    let (uid, token) = register_test_user(&app, &email).await?;
    let sub_id = format!("sub_{}", Uuid::new_v4());
    let cust_id = format!("cus_{}", Uuid::new_v4());

    let send_webhook = |payload: Value| {
        let app = app.clone();
        async move {
            let msg_id = format!("msg_{}", Uuid::new_v4());
            let ts = Timestamp::now().as_second().to_string();
            let bytes = payload.to_string().into_bytes();
            let sig = sign_standard_webhook(WEBHOOK_SECRET, &msg_id, &ts, &bytes)?;
            let resp = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/billing/webhook")
                        .header("content-type", "application/json")
                        .header("webhook-id", msg_id)
                        .header("webhook-timestamp", ts)
                        .header("webhook-signature", sig)
                        .body(Body::from(bytes))?,
                )
                .await
                .unwrap_or_else(|never| match never {});
            Ok::<_, Box<dyn std::error::Error>>(resp)
        }
    };

    // 1. subscription.active -> upgrades user to Pro + stores Dodo customer_id for portal.
    let active = send_webhook(json!({
        "type": "subscription.active",
        "data": {
            "subscription_id": sub_id,
            "status": "active",
            "customer": { "customer_id": cust_id, "email": email },
            "product_id": "pdt_pro_monthly",
            "next_billing_date": "2027-01-31T00:00:00.000Z",
            "metadata": { "user_id": uid.to_string(), "plan": "pro_monthly" }
        }
    }))
    .await?;
    assert_eq!(active.status(), StatusCode::OK);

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
    let me_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(me_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        me_json.pointer("/user/tier").and_then(Value::as_str),
        Some("pro")
    );

    let portal_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/billing/portal")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(portal_resp.status(), StatusCode::OK);
    let portal_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(portal_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        portal_json
            .get("customer_portal_url")
            .and_then(Value::as_str),
        Some(format!("https://customer.dodopayments.com/portal/{cust_id}").as_str())
    );

    // 2. subscription.cancelled with cancel_at_next_billing_date -> remains Pro until period end.
    let sched_cancel = send_webhook(json!({
        "type": "subscription.cancelled",
        "data": {
            "subscription_id": sub_id,
            "status": "active",
            "cancel_at_next_billing_date": true,
            "customer": { "customer_id": cust_id, "email": email },
            "product_id": "pdt_pro_monthly",
            "next_billing_date": "2027-01-31T00:00:00.000Z",
            "metadata": { "user_id": uid.to_string(), "plan": "pro_monthly" }
        }
    }))
    .await?;
    assert_eq!(sched_cancel.status(), StatusCode::OK);
    let row_after_sched: (String, String) = sqlx::query_as(
        "SELECT u.tier, s.status FROM users u JOIN subscriptions s ON s.user_id = u.id WHERE u.id = $1",
    )
    .bind(uid)
    .fetch_one(&pool)
    .await?;
    assert_eq!(
        row_after_sched,
        ("pro".to_string(), "cancelled".to_string())
    );

    // 3. subscription.expired -> downgrades cleanly back to Free.
    let expired = send_webhook(json!({
        "type": "subscription.expired",
        "data": {
            "subscription_id": sub_id,
            "status": "expired",
            "customer": { "customer_id": cust_id, "email": email },
            "product_id": "pdt_pro_monthly",
            "metadata": { "user_id": uid.to_string(), "plan": "pro_monthly" }
        }
    }))
    .await?;
    assert_eq!(expired.status(), StatusCode::OK);
    let tier_after_cancel: (String,) = sqlx::query_as("SELECT tier FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(tier_after_cancel.0, "free");

    cleanup_billing_user(&pool, uid).await?;
    Ok(())
}

#[tokio::test]
async fn webhook_chart_pass_credits_idempotently_and_handles_refund()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool) = build_billing_app(sample_billing_config(None)).await?;
    let email = format!("pass-{}@example.com", Uuid::new_v4());
    let (uid, _token) = register_test_user(&app, &email).await?;
    let payment_id = format!("pay_{}", Uuid::new_v4());
    let cust_id = format!("cus_{}", Uuid::new_v4());

    let send_webhook = |payload: Value| {
        let app = app.clone();
        async move {
            let msg_id = format!("msg_{}", Uuid::new_v4());
            let ts = Timestamp::now().as_second().to_string();
            let bytes = payload.to_string().into_bytes();
            let sig = sign_standard_webhook(WEBHOOK_SECRET, &msg_id, &ts, &bytes)?;
            let resp = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/billing/webhook")
                        .header("content-type", "application/json")
                        .header("webhook-id", msg_id)
                        .header("webhook-timestamp", ts)
                        .header("webhook-signature", sig)
                        .body(Body::from(bytes))?,
                )
                .await
                .unwrap_or_else(|never| match never {});
            let json: Value =
                serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 1024 * 64).await?)?;
            Ok::<_, Box<dyn std::error::Error>>(json)
        }
    };

    let first = send_webhook(json!({
        "type": "payment.succeeded",
        "data": {
            "payment_id": payment_id,
            "status": "succeeded",
            "product_cart": [{ "product_id": "pdt_chart_pass", "quantity": 1 }],
            "customer": { "customer_id": cust_id, "email": email },
            "metadata": { "user_id": uid.to_string(), "plan": "chart_pass" }
        }
    }))
    .await?;
    assert_eq!(first.get("applied").and_then(Value::as_bool), Some(true));
    assert_eq!(first.get("duplicate").and_then(Value::as_bool), Some(false));

    // Duplicate retry with a different webhook-id must still be ignored by payment_id.
    let retry = send_webhook(json!({
        "type": "payment.succeeded",
        "data": {
            "payment_id": payment_id,
            "status": "succeeded",
            "product_cart": [{ "product_id": "pdt_chart_pass", "quantity": 1 }],
            "customer": { "customer_id": cust_id, "email": email },
            "metadata": { "user_id": uid.to_string(), "plan": "chart_pass" }
        }
    }))
    .await?;
    assert_eq!(retry.get("applied").and_then(Value::as_bool), Some(false));
    assert_eq!(retry.get("duplicate").and_then(Value::as_bool), Some(true));

    let credits: (i32, i32) =
        sqlx::query_as("SELECT report_credits, ask_credits FROM users WHERE id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert_eq!(credits.0, CHART_PASS_REPORT_CREDITS);
    assert_eq!(credits.1, CHART_PASS_ASK_CREDITS);

    // One-time Chart Pass refund revokes credits safely back to 0 even without product_cart.
    let refund = send_webhook(json!({
        "type": "refund.succeeded",
        "data": {
            "refund_id": format!("ref_{}", Uuid::new_v4()),
            "payment_id": payment_id,
            "customer": { "customer_id": cust_id, "email": email },
            "status": "succeeded"
        }
    }))
    .await?;
    assert_eq!(refund.get("applied").and_then(Value::as_bool), Some(true));

    let after_refund: (i32, i32) =
        sqlx::query_as("SELECT report_credits, ask_credits FROM users WHERE id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert_eq!(after_refund, (0, 0));

    cleanup_billing_user(&pool, uid).await?;
    Ok(())
}
