// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Phase 5 production hardening:
//! - `/api/v1/auth/config` exposes only public Turnstile site key (never secret key)
//! - CSP dynamically allows `https://challenges.cloudflare.com` only when Turnstile is enabled
//! - Free registration enforces Turnstile token verification (403 `captcha_failed` when missing/invalid)
//! - `extract_client_ip` + `rate_limit_middleware` honor proxy headers ONLY when `trust_proxy_headers=true`

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::post;
use natalis::api::{ApiConfig, AppState, build_router, extract_client_ip};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter};
use natalis::saas::{AuthService, TurnstileConfig};
use sqlx::PgPool;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;

#[derive(Clone, Default)]
struct CapturedVerify {
    payload: serde_json::Value,
}

async fn spawn_mock_turnstile() -> Result<
    (
        String,
        Arc<Mutex<Vec<CapturedVerify>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::clone(&captured);
    let app = Router::new()
        .route("/siteverify", post(mock_siteverify_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/siteverify"), captured, handle))
}

async fn mock_siteverify_handler(
    State(captured): State<Arc<Mutex<Vec<CapturedVerify>>>>,
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    captured.lock().await.push(CapturedVerify {
        payload: payload.clone(),
    });
    let token = payload
        .get("response")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if token == "valid-test-token" {
        (StatusCode::OK, Json(serde_json::json!({ "success": true })))
    } else {
        (
            StatusCode::OK,
            Json(
                serde_json::json!({ "success": false, "error-codes": ["invalid-input-response"] }),
            ),
        )
    }
}

async fn build_hardening_app(
    turnstile: TurnstileConfig,
    trust_proxy_headers: bool,
    api_rate_burst: u32,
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
        turnstile,
        trust_proxy_headers,
        api_rate_burst,
        api_rate_per_sec: 0.01,
        ..Default::default()
    };

    Ok((build_router(state, &api_cfg), pool))
}

#[tokio::test]
async fn turnstile_disabled_allows_registration_and_keeps_strict_csp()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool) = build_hardening_app(TurnstileConfig::default(), false, 100).await?;

    let cfg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(cfg_resp.status(), StatusCode::OK);
    let csp = cfg_resp
        .headers()
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(!csp.contains("challenges.cloudflare.com"));

    let cfg_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(cfg_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(cfg_json["turnstile_enabled"], false);
    assert!(cfg_json["turnstile_site_key"].is_null());

    let email = format!("p5-disabled-{}@example.com", uuid::Uuid::new_v4());
    let reg_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "TestPassword123!",
                        "accept_terms": true,
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(reg_resp.status(), StatusCode::CREATED);

    sqlx::query("DELETE FROM users WHERE email = $1")
        .bind(&email)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn turnstile_enabled_enforces_token_and_updates_csp() -> Result<(), Box<dyn std::error::Error>>
{
    let (verify_url, captured, _mock_handle) = spawn_mock_turnstile().await?;
    let turnstile = TurnstileConfig {
        site_key: Some("0x4AAAAAA-public-site-key".to_string()),
        secret_key: Some("0x4AAAAAA-private-secret-key".to_string()),
        verify_url,
    };
    let (app, pool) = build_hardening_app(turnstile, true, 100).await?;

    // Config endpoint exposes only public site key + updates CSP.
    let cfg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(cfg_resp.status(), StatusCode::OK);
    let csp = cfg_resp
        .headers()
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(csp.contains("https://challenges.cloudflare.com"));

    let raw_cfg = axum::body::to_bytes(cfg_resp.into_body(), 1024 * 64).await?;
    let raw_cfg_str = String::from_utf8_lossy(&raw_cfg);
    assert!(!raw_cfg_str.contains("0x4AAAAAA-private-secret-key"));
    let cfg_json: serde_json::Value = serde_json::from_slice(&raw_cfg)?;
    assert_eq!(cfg_json["turnstile_enabled"], true);
    assert_eq!(cfg_json["turnstile_site_key"], "0x4AAAAAA-public-site-key");

    let email = format!("p5-turnstile-{}@example.com", uuid::Uuid::new_v4());

    // Missing token -> 403 captcha_failed
    let missing_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "TestPassword123!",
                        "accept_terms": true,
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(missing_resp.status(), StatusCode::FORBIDDEN);
    let missing_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(missing_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(missing_json["code"], "captcha_failed");

    // Invalid token -> 403 captcha_failed
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .header("cf-connecting-ip", "203.0.113.42")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "TestPassword123!",
                        "turnstile_token": "bogus-token",
                        "accept_terms": true,
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(bad_resp.status(), StatusCode::FORBIDDEN);

    // Valid token -> 201 Created and forwards real client IP
    let ok_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .header("cf-connecting-ip", "203.0.113.42")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "TestPassword123!",
                        "turnstile_token": "valid-test-token",
                        "accept_terms": true,
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(ok_resp.status(), StatusCode::CREATED);

    let calls = captured.lock().await;
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].payload["remoteip"], "203.0.113.42");
    drop(calls);

    sqlx::query("DELETE FROM users WHERE email = $1")
        .bind(&email)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn proxy_header_trust_controls_client_ip_and_rate_limit_buckets()
-> Result<(), Box<dyn std::error::Error>> {
    let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut headers = HeaderMap::new();
    headers.insert("cf-connecting-ip", "198.51.100.10".parse()?);
    headers.insert("x-real-ip", "198.51.100.20".parse()?);
    headers.insert("x-forwarded-for", "198.51.100.30, 10.0.0.1".parse()?);

    // Untrusted proxy ignores all headers.
    assert_eq!(extract_client_ip(&headers, peer, false), peer);
    // Trusted proxy precedence: CF-Connecting-IP > X-Real-IP > X-Forwarded-For > peer.
    assert_eq!(
        extract_client_ip(&headers, peer, true),
        "198.51.100.10".parse::<IpAddr>()?
    );
    headers.remove("cf-connecting-ip");
    assert_eq!(
        extract_client_ip(&headers, peer, true),
        "198.51.100.20".parse::<IpAddr>()?
    );
    headers.remove("x-real-ip");
    assert_eq!(
        extract_client_ip(&headers, peer, true),
        "198.51.100.30".parse::<IpAddr>()?
    );

    // Rate-limit isolation check with trust_proxy_headers=true and burst=1.
    let (trusted_app, _) = build_hardening_app(TurnstileConfig::default(), true, 1).await?;
    let r1 = trusted_app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(r1.status(), StatusCode::OK);

    // Same spoofed/real client IP hits 429.
    let r2 = trusted_app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(r2.status(), StatusCode::TOO_MANY_REQUESTS);

    // Different real client IP gets its own fresh bucket.
    let r3 = trusted_app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .header("cf-connecting-ip", "198.51.100.2")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(r3.status(), StatusCode::OK);

    // With trust_proxy_headers=false, spoofed CF-Connecting-IP shares peer bucket.
    let (untrusted_app, _) = build_hardening_app(TurnstileConfig::default(), false, 1).await?;
    let u1 = untrusted_app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .header("cf-connecting-ip", "198.51.100.1")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(u1.status(), StatusCode::OK);
    let u2 = untrusted_app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/config")
                .header("cf-connecting-ip", "198.51.100.99")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(u2.status(), StatusCode::TOO_MANY_REQUESTS);

    Ok(())
}
