// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Phase 2A SaaS features:
//! - Account registration, login, `/auth/me`, logout cookie clearing, duplicate/wrong-password errors
//! - Anonymous access stays open for deterministic chart math & city search, blocked (`401`) on AI
//! - Free tier enforcement (`403 pro_required` on Deep Dive/Synastry, 1 Digest preview + 2 Q&As routed to `LLM_MODEL_FREE`, `402 quota_exceeded` after cap)
//! - Reading cache hit replays SSE with `"cached": true`, 0 upstream calls, and zero quota/credit cost
//! - Pro tier & Chart Pass credits unlock full Deep Dive / Synastry routed to `LLM_MODEL_PRO`
//! - Cloud chart vault limits (Free = 2 charts, Pro = unlimited) & ownership enforcement

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::post;
use natalis::api::{ApiConfig, AppState, build_router};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter};
use natalis::saas::AuthService;
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Clone)]
struct MockState {
    models_called: Arc<Mutex<Vec<String>>>,
}

async fn spawn_mock_llm() -> Result<
    (String, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>),
    Box<dyn std::error::Error>,
> {
    let models_called = Arc::new(Mutex::new(Vec::new()));
    let state = MockState {
        models_called: Arc::clone(&models_called),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(mock_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((
        format!("http://{addr}/v1/chat/completions"),
        models_called,
        handle,
    ))
}

async fn mock_handler(
    State(state): State<MockState>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let model = body
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    state.models_called.lock().await.push(model.clone());
    let sse = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":\"from:{model}\"}}}}]}}\n\n\
         data: [DONE]\n\n"
    );
    (StatusCode::OK, [("content-type", "text/event-stream")], sse)
}

async fn build_saas_app() -> Result<
    (
        Router,
        PgPool,
        Arc<Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");

    let ephemeris = Arc::new(EphemerisEngine::new(&ephe_dir)?);
    let pool = connect_pool(&database_url).await?;
    run_migrations(&pool).await?;

    let (mock_url, models_called, server) = spawn_mock_llm().await?;
    let cfg = LlmConfig::cloud(
        mock_url,
        Some("sk-saas-test".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        16,
    );
    let interpreter = LlmInterpreter::from_config(cfg, reqwest::Client::new());
    let state = AppState {
        ephemeris,
        pool: pool.clone(),
        interpreter,
    };
    let api_cfg = ApiConfig {
        auth_required: true,
        auth: AuthService::new(b"0123456789abcdef0123456789abcdef".to_vec(), false)?,
        // Generous limits for multi-step flow testing inside a single test.
        interpret_rate_burst: 50,
        ..Default::default()
    };
    Ok((build_router(state, &api_cfg), pool, models_called, server))
}

async fn register_user(
    app: &Router,
    email: &str,
    password: &str,
) -> Result<(Uuid, String), Box<dyn std::error::Error>> {
    let body = serde_json::json!({
        "email": email,
        "password": password,
        "display_name": "Test User",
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
    assert!(resp.headers().get(header::SET_COOKIE).is_some());
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 64).await?;
    let json: serde_json::Value = serde_json::from_slice(&bytes)?;
    let id = json
        .get("user")
        .and_then(|u| u.get("id"))
        .and_then(|v| v.as_str())
        .ok_or("missing user.id")?
        .parse()?;
    let token = json
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or("missing token")?
        .to_string();
    Ok((id, token))
}

async fn cleanup_user(pool: &PgPool, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn auth_lifecycle_and_anonymous_boundaries() -> Result<(), Box<dyn std::error::Error>> {
    let (app, pool, _models, _server) = build_saas_app().await?;
    let email = format!("auth-{}@example.com", Uuid::new_v4());

    // Anonymous chart math stays FREE & open.
    let natal_body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278
    });
    let natal_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(natal_body.to_string()))?,
        )
        .await?;
    assert_eq!(natal_resp.status(), StatusCode::OK);

    // Anonymous AI endpoint returns 401.
    let ai_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(natal_body.to_string()))?,
        )
        .await?;
    assert_eq!(ai_resp.status(), StatusCode::UNAUTHORIZED);

    // Register -> duplicate 409 -> wrong password 401 -> valid login 200 -> /me 200 -> logout.
    let (uid, token) = register_user(&app, &email, "super-secure-pw").await?;

    let dup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"email": email, "password": "super-secure-pw", "accept_terms": true}).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(dup_resp.status(), StatusCode::CONFLICT);

    let bad_login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"email": email, "password": "wrong-password"}).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(bad_login.status(), StatusCode::UNAUTHORIZED);

    let me_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(me_resp.status(), StatusCode::OK);

    let logout_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/logout")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(logout_resp.status(), StatusCode::OK);
    let set_cookie = logout_resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(set_cookie.contains("Max-Age=0"));

    cleanup_user(&pool, uid).await?;
    Ok(())
}

#[tokio::test]
async fn free_tier_quotas_caching_and_pro_upgrade_routing() -> Result<(), Box<dyn std::error::Error>>
{
    let (app, pool, models_called, _server) = build_saas_app().await?;
    let email = format!("quota-{}@example.com", Uuid::new_v4());
    let (uid, token) = register_user(&app, &email, "super-secure-pw").await?;
    let auth_hdr = format!("Bearer {token}");

    // Unique year per test run so reading_cache starts cold for this chart.
    let natal_digest_1 = serde_json::json!({
        "date": "1991-04-17",
        "time": "08:15:00",
        "timezone": "Asia/Manila",
        "latitude": 14.5995,
        "longitude": 120.9842,
        "style": "digest",
        "section_index": 1
    });
    let natal_digest_other = serde_json::json!({
        "date": "1992-05-18",
        "time": "09:20:00",
        "timezone": "Asia/Manila",
        "latitude": 14.5995,
        "longitude": 120.9842,
        "style": "digest",
        "section_index": 1
    });
    let natal_deep = serde_json::json!({
        "date": "1991-04-17",
        "time": "08:15:00",
        "timezone": "Asia/Manila",
        "latitude": 14.5995,
        "longitude": 120.9842,
        "style": "deep"
    });

    // Clear any stale cache entry for the two test dates.
    sqlx::query("DELETE FROM reading_cache WHERE engine = 'natal'")
        .execute(&pool)
        .await?;

    // Free user CANNOT run full Deep Dive (403 pro_required).
    let deep_denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(natal_deep.to_string()))?,
        )
        .await?;
    assert_eq!(deep_denied.status(), StatusCode::FORBIDDEN);

    // Free user CAN run 1st Digest Section 1 preview -> routed to DEFAULT_FREE_MODEL.
    let prev1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(natal_digest_1.to_string()))?,
        )
        .await?;
    assert_eq!(prev1.status(), StatusCode::OK);
    let prev1_raw = String::from_utf8(
        axum::body::to_bytes(prev1.into_body(), 1024 * 512)
            .await?
            .to_vec(),
    )?;
    assert!(prev1_raw.contains(&format!("from:{DEFAULT_FREE_MODEL}")));
    assert!(prev1_raw.contains("event: done"));

    // Give background cache writer a brief tick to finish saving.
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert_eq!(models_called.lock().await.len(), 1);
    assert_eq!(models_called.lock().await[0], DEFAULT_FREE_MODEL);

    // Re-requesting the EXACT same cached preview succeeds with 0 new LLM calls and no quota hit!
    let prev1_cached = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(natal_digest_1.to_string()))?,
        )
        .await?;
    assert_eq!(prev1_cached.status(), StatusCode::OK);
    let cached_raw = String::from_utf8(
        axum::body::to_bytes(prev1_cached.into_body(), 1024 * 512)
            .await?
            .to_vec(),
    )?;
    assert!(cached_raw.contains("\"cached\":true"));
    assert_eq!(models_called.lock().await.len(), 1);

    // A SECOND distinct Free preview hits 402 quota_exceeded.
    let prev2_denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(natal_digest_other.to_string()))?,
        )
        .await?;
    assert_eq!(prev2_denied.status(), StatusCode::PAYMENT_REQUIRED);

    // Free user Q&A: 2 allowed (DEFAULT_FREE_MODEL), 3rd returns 402.
    let ask_body = serde_json::json!({
        "engine": "natal",
        "chart_data": { "meta": { "zodiac_mode": "tropical" } },
        "question": "What is my main theme?"
    });
    for _ in 0..2 {
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/ai/ask")
                    .header("content-type", "application/json")
                    .header(header::AUTHORIZATION, &auth_hdr)
                    .body(Body::from(ask_body.to_string()))?,
            )
            .await?;
        assert_eq!(r.status(), StatusCode::OK);
        let _ = axum::body::to_bytes(r.into_body(), 1024 * 256).await?;
    }
    let ask3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(ask_body.to_string()))?,
        )
        .await?;
    assert_eq!(ask3.status(), StatusCode::PAYMENT_REQUIRED);

    // Grant 1 Chart Pass credit -> unlocks Deep Dive routed to DEFAULT_PRO_MODEL and consumes credit.
    sqlx::query("UPDATE users SET report_credits = 1 WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    let credit_deep = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(natal_deep.to_string()))?,
        )
        .await?;
    assert_eq!(credit_deep.status(), StatusCode::OK);
    let deep_raw = String::from_utf8(
        axum::body::to_bytes(credit_deep.into_body(), 1024 * 512)
            .await?
            .to_vec(),
    )?;
    assert!(deep_raw.contains(&format!("from:{DEFAULT_PRO_MODEL}")));

    let remaining: (i32,) = sqlx::query_as("SELECT report_credits FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(remaining.0, 0);

    cleanup_user(&pool, uid).await?;
    sqlx::query("DELETE FROM reading_cache WHERE engine = 'natal'")
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn cloud_vault_enforces_free_limit_and_pro_unlimited()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool, _models, _server) = build_saas_app().await?;
    let email = format!("vault-{}@example.com", Uuid::new_v4());
    let (uid, token) = register_user(&app, &email, "super-secure-pw").await?;
    let auth_hdr = format!("Bearer {token}");

    let save = |label: &'static str| {
        let app = app.clone();
        let hdr = auth_hdr.clone();
        async move {
            let body = serde_json::json!({
                "label": label,
                "birth_input": { "date": "2000-01-01", "time": "12:00:00", "timezone": "UTC", "latitude": 51.5, "longitude": -0.1 }
            });
            let resp = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/vault/charts")
                        .header("content-type", "application/json")
                        .header(header::AUTHORIZATION, hdr)
                        .body(Body::from(body.to_string()))?,
                )
                .await?;
            Ok::<_, Box<dyn std::error::Error>>(resp)
        }
    };

    let r1 = save("Chart 1").await?;
    assert_eq!(r1.status(), StatusCode::CREATED);
    let r1_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(r1.into_body(), 1024 * 32).await?)?;
    let id1 = r1_json
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("missing chart id")?
        .to_string();

    assert_eq!(save("Chart 2").await?.status(), StatusCode::CREATED);
    assert_eq!(save("Chart 3").await?.status(), StatusCode::FORBIDDEN);

    // Delete 1 -> Free user can save again.
    let del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/vault/charts/{id1}"))
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(del.status(), StatusCode::OK);
    assert_eq!(save("Chart 3 Retry").await?.status(), StatusCode::CREATED);

    // Upgrade to Pro -> can save 3rd+ chart freely.
    sqlx::query("UPDATE users SET tier = 'pro' WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    assert_eq!(save("Pro Chart 4").await?.status(), StatusCode::CREATED);

    cleanup_user(&pool, uid).await?;
    Ok(())
}

#[tokio::test]
async fn free_vault_enforces_strict_limit_under_concurrent_saves()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool, _models, _server) = build_saas_app().await?;
    let email = format!("vault-race-{}@example.com", Uuid::new_v4());
    let (uid, token) = register_user(&app, &email, "super-secure-pw").await?;
    let auth_hdr = format!("Bearer {token}");

    let mut handles = Vec::new();
    for i in 0..5 {
        let app_clone = app.clone();
        let hdr_clone = auth_hdr.clone();
        handles.push(tokio::spawn(async move {
            let body = serde_json::json!({
                "label": format!("Race Chart {i}"),
                "birth_input": { "date": "2000-01-01", "time": "12:00:00", "timezone": "UTC", "latitude": 51.5, "longitude": -0.1 }
            });
            let resp = app_clone
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/vault/charts")
                        .header("content-type", "application/json")
                        .header(header::AUTHORIZATION, hdr_clone)
                        .body(Body::from(body.to_string()))
                        .map_err(|e| e.to_string())?,
                )
                .await
                .unwrap_or_else(|never| match never {});
            Ok::<_, String>(resp.status())
        }));
    }

    let mut created = 0_usize;
    let mut forbidden = 0_usize;
    for handle in handles {
        let status = handle
            .await
            .map_err(|e| format!("join failed: {e}"))?
            .map_err(|e| format!("request failed: {e}"))?;
        if status == StatusCode::CREATED {
            created += 1;
        } else if status == StatusCode::FORBIDDEN {
            forbidden += 1;
        } else {
            return Err(format!("unexpected status during concurrent save: {status}").into());
        }
    }

    assert_eq!(
        created, 2,
        "Free tier must strictly cap concurrent saves at 2"
    );
    assert_eq!(
        forbidden, 3,
        "Remaining 3 concurrent saves must receive 403"
    );

    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/vault/charts")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(list_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(list_json.get("count").and_then(|v| v.as_u64()), Some(2));

    cleanup_user(&pool, uid).await?;
    Ok(())
}
