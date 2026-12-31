// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Google OAuth 2.0, 6-digit email verification (Resend OTP),
//! and free-account anti-abuse protections:
//! - Disposable burner domains rejected (`422 disposable_email_not_allowed`)
//! - Gmail dot/`+tag` aliases blocked as duplicate (`409`)
//! - Unverified accounts blocked from AI endpoints (`403 email_not_verified`) until OTP verified
//! - Deleting and re-registering with the same Gmail carries over monthly free quota usage
//! - Google OAuth 2.0 `/start` -> `/callback` validates CSRF state, links canonical email, and sets session cookie

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, AppState, build_router};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter};
use natalis::saas::{
    AlertsConfig, AuthService, GoogleOAuthConfig, canonicalize_email, current_period_ym,
    record_ask_usage,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

const TEST_JWT_SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

fn extract_six_digit_code(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .find(|part| part.len() == 6)
        .map(str::to_string)
}

async fn spawn_mock_resend_server()
-> Result<(String, Arc<Mutex<Vec<Value>>>), Box<dyn std::error::Error>> {
    let sent = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sent_clone = Arc::clone(&sent);

    let app = Router::new().route(
        "/emails",
        post(move |Json(body): Json<Value>| {
            let store = Arc::clone(&sent_clone);
            async move {
                if let Ok(mut guard) = store.lock() {
                    guard.push(body);
                }
                (StatusCode::OK, Json(json!({ "id": "email_mock_1" })))
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/emails"), sent))
}

async fn spawn_mock_google_server(
    email: String,
    sub: String,
    name: String,
) -> Result<String, Box<dyn std::error::Error>> {
    let app = Router::new()
        .route(
            "/token",
            post(|| async {
                (
                    StatusCode::OK,
                    Json(json!({ "access_token": "mock_google_access_token" })),
                )
            }),
        )
        .route(
            "/userinfo",
            get(move |headers: HeaderMap| {
                let email = email.clone();
                let sub = sub.clone();
                let name = name.clone();
                async move {
                    let auth = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth != "Bearer mock_google_access_token" {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "error": "invalid_token" })),
                        );
                    }
                    (
                        StatusCode::OK,
                        Json(json!({
                            "sub": sub,
                            "email": email,
                            "email_verified": true,
                            "name": name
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

async fn build_test_app(
    alerts: AlertsConfig,
    google_oauth: GoogleOAuthConfig,
    email_verification_required: bool,
) -> Result<(Router, PgPool, AuthService), Box<dyn std::error::Error>> {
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
    let auth = AuthService::new(TEST_JWT_SECRET.to_vec(), false)?;
    let api_cfg = ApiConfig {
        auth_required: true,
        auth: auth.clone(),
        alerts,
        google_oauth,
        email_verification_required,
        api_rate_burst: 200,
        api_rate_per_sec: 50.0,
        ..Default::default()
    };

    Ok((build_router(state, &api_cfg), pool, auth))
}

async fn cleanup_user_and_carryover(
    pool: &PgPool,
    auth: &AuthService,
    email: &str,
) -> Result<(), sqlx::Error> {
    let canonical = canonicalize_email(email);
    let email_hmac = auth.hmac_canonical_email(&canonical);
    sqlx::query("DELETE FROM quota_carryover WHERE email_hmac = $1")
        .bind(&email_hmac)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM users WHERE canonical_email = $1 OR email = $2")
        .bind(&canonical)
        .bind(email)
        .execute(pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn disposable_domains_and_gmail_aliases_are_blocked() -> Result<(), Box<dyn std::error::Error>>
{
    let (app, pool, auth) =
        build_test_app(AlertsConfig::default(), GoogleOAuthConfig::default(), false).await?;

    // 1. Disposable burner email rejected.
    let disp_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": format!("throwaway-{}@mailinator.com", Uuid::new_v4().simple()),
                        "password": "super-secure-password",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(disp_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 2. Gmail dot/+tag alias collision blocked.
    let seed = Uuid::new_v4().simple().to_string();
    let primary = format!("aliastest{seed}@gmail.com");
    let alias = format!("alias.test{seed}+free2@googlemail.com");

    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": primary,
                        "password": "super-secure-password",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(r1.status(), StatusCode::CREATED);

    let r2 = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": alias,
                        "password": "super-secure-password",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(r2.status(), StatusCode::CONFLICT);

    cleanup_user_and_carryover(&pool, &auth, &primary).await?;
    Ok(())
}

#[tokio::test]
async fn email_otp_gates_ai_until_verified_with_resend_mock()
-> Result<(), Box<dyn std::error::Error>> {
    let (resend_url, sent) = spawn_mock_resend_server().await?;
    let alerts = AlertsConfig {
        resend_api_key: Some("re_test_mock_key".to_string()),
        resend_api_url: resend_url,
        ..Default::default()
    };
    let (app, pool, auth) = build_test_app(alerts, GoogleOAuthConfig::default(), true).await?;

    let email = format!("otp{}@gmail.com", Uuid::new_v4().simple());
    let reg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": email,
                        "password": "super-secure-password",
                        "display_name": "OTP Tester",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(reg_resp.status(), StatusCode::CREATED);
    let reg_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(reg_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        reg_json
            .pointer("/user/email_verified")
            .and_then(Value::as_bool),
        Some(false)
    );
    let token = reg_json
        .get("token")
        .and_then(Value::as_str)
        .ok_or("missing token")?
        .to_string();

    // AI endpoint must block unverified accounts with 403 email_not_verified.
    let ask_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "engine": "natal",
                        "chart_data": {},
                        "question": "What drives my Sun?",
                        "history": []
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(ask_resp.status(), StatusCode::FORBIDDEN);
    let ask_err: Value =
        serde_json::from_slice(&axum::body::to_bytes(ask_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        ask_err.get("code").and_then(Value::as_str),
        Some("email_not_verified")
    );

    // Wrong 6-digit code fails cleanly.
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/verify-email")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "code": "000000" }).to_string()))?,
        )
        .await?;
    assert_eq!(bad_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Extract real 6-digit code captured by the mock Resend server.
    let captured_text = sent
        .lock()
        .ok()
        .and_then(|g| g.first().cloned())
        .and_then(|v| v.get("text").and_then(Value::as_str).map(str::to_string))
        .ok_or("expected verification email sent via mock Resend")?;
    let real_code = extract_six_digit_code(&captured_text).ok_or("missing 6-digit OTP")?;

    let ok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/verify-email")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "code": real_code }).to_string()))?,
        )
        .await?;
    assert_eq!(ok_resp.status(), StatusCode::OK);

    let me_resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    let me_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(me_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        me_json
            .pointer("/user/email_verified")
            .and_then(Value::as_bool),
        Some(true)
    );

    cleanup_user_and_carryover(&pool, &auth, &email).await?;
    Ok(())
}

#[tokio::test]
async fn deleting_and_reregistering_carries_over_monthly_quota()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool, auth) =
        build_test_app(AlertsConfig::default(), GoogleOAuthConfig::default(), false).await?;
    let seed = Uuid::new_v4().simple().to_string();
    let email = format!("carryover{seed}@gmail.com");
    let alias = format!("carry.over{seed}+new@gmail.com");

    // 1. Register and consume 2 free Q&As.
    let reg1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": email,
                        "password": "super-secure-password",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(reg1.status(), StatusCode::CREATED);
    let reg1_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(reg1.into_body(), 1024 * 64).await?)?;
    let uid1 = Uuid::parse_str(
        reg1_json
            .pointer("/user/id")
            .and_then(Value::as_str)
            .ok_or("missing uid")?,
    )?;
    let tok1 = reg1_json
        .get("token")
        .and_then(Value::as_str)
        .ok_or("missing token")?;

    let period = current_period_ym();
    let decision = natalis::saas::AiAccessDecision {
        tier_to_route: natalis::interpreter::AiTier::Free,
        consume_credit: false,
        is_free_preview: false,
    };
    record_ask_usage(&pool, uid1, &period, decision).await?;
    record_ask_usage(&pool, uid1, &period, decision).await?;

    // 2. Delete account -> quota usage is persisted anonymously via HMAC.
    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {tok1}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(del_resp.status(), StatusCode::OK);

    // 3. Re-register with a dotted/+tag Gmail alias -> monthly quota stays at 2!
    let reg2 = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": alias,
                        "password": "super-secure-password",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(reg2.status(), StatusCode::CREATED);
    let reg2_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(reg2.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        reg2_json
            .pointer("/usage/ask_messages_used")
            .and_then(Value::as_i64),
        Some(2)
    );

    cleanup_user_and_carryover(&pool, &auth, &email).await?;
    Ok(())
}

#[tokio::test]
async fn google_oauth_flow_validates_state_and_creates_verified_session()
-> Result<(), Box<dyn std::error::Error>> {
    let seed = Uuid::new_v4().simple().to_string();
    let email = format!("googleuser{seed}@gmail.com");
    let sub = format!("google-sub-{seed}");
    let mock_base =
        spawn_mock_google_server(email.clone(), sub, "Google Tester".to_string()).await?;

    let google_cfg = GoogleOAuthConfig {
        client_id: Some("mock-client-id".to_string()),
        client_secret: Some("mock-client-secret".to_string()),
        redirect_uri: Some("http://127.0.0.1:3001/api/v1/auth/google/callback".to_string()),
        auth_url: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
        token_url: format!("{mock_base}/token"),
        userinfo_url: format!("{mock_base}/userinfo"),
    };

    let (app, pool, auth) = build_test_app(AlertsConfig::default(), google_cfg, true).await?;

    // 1. Start OAuth -> 307 redirect + state cookie.
    let start_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/google/start")
                .body(Body::empty())?,
        )
        .await?;
    assert!(start_resp.status().is_redirection());
    let location = start_resp
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing redirect location")?;
    assert!(location.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
    let set_cookie = start_resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing state cookie")?;
    let state_cookie_kv = set_cookie
        .split(';')
        .next()
        .ok_or("malformed cookie")?
        .to_string();
    let state_val = state_cookie_kv
        .strip_prefix("natalis_oauth_state=")
        .ok_or("missing natalis_oauth_state value")?
        .to_string();

    // 2. Callback with matching cookie + state succeeds and issues verified session cookie.
    let cb_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/v1/auth/google/callback?code=mock-code&state={state_val}"
                ))
                .header(header::COOKIE, state_cookie_kv)
                .body(Body::empty())?,
        )
        .await?;
    assert!(cb_resp.status().is_redirection());
    let cb_loc = cb_resp
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert_eq!(cb_loc, "/?auth=google_ok");

    let session_cookie = cb_resp
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("natalis_session=") && !s.contains("Max-Age=0"))
        .ok_or("missing natalis_session cookie")?
        .split(';')
        .next()
        .ok_or("malformed session cookie")?
        .to_string();

    let me_resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/me")
                .header(header::COOKIE, session_cookie)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(me_resp.status(), StatusCode::OK);
    let me_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(me_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        me_json.pointer("/user/email").and_then(Value::as_str),
        Some(email.as_str())
    );
    assert_eq!(
        me_json
            .pointer("/user/email_verified")
            .and_then(Value::as_bool),
        Some(true)
    );

    cleanup_user_and_carryover(&pool, &auth, &email).await?;
    Ok(())
}

#[tokio::test]
async fn password_signup_disabled_blocks_register_when_google_only()
-> Result<(), Box<dyn std::error::Error>> {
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
        pool,
        interpreter: LlmInterpreter::from_config(llm_cfg, reqwest::Client::new()),
    };
    let api_cfg = ApiConfig {
        auth_required: true,
        auth: AuthService::new(TEST_JWT_SECRET.to_vec(), false)?,
        google_oauth: GoogleOAuthConfig {
            client_id: Some("mock-id".to_string()),
            client_secret: Some("mock-secret".to_string()),
            redirect_uri: Some("http://127.0.0.1:3001/api/v1/auth/google/callback".to_string()),
            ..Default::default()
        },
        allow_password_signup: false,
        ..Default::default()
    };
    let app = build_router(state, &api_cfg);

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
    let cfg_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(cfg_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        cfg_json
            .get("allow_password_signup")
            .and_then(Value::as_bool),
        Some(false)
    );

    let reg_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": "fake@gmail.com",
                        "password": "super-secure-password",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(reg_resp.status(), StatusCode::FORBIDDEN);
    let err_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(reg_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        err_json.get("code").and_then(Value::as_str),
        Some("password_signup_disabled")
    );
    Ok(())
}
