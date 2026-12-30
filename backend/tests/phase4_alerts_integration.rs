// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Phase 4 Weekly Peak Transit (`<= 1.0°`) email alerts:
//! - Free users receive `403 pro_required` on `PUT /api/v1/alerts/transits` and `send-test`
//! - Pro users can save alert prefs, scan deterministic 7-day peak transits, and preview digest
//! - Configured Resend mock receives Bearer auth header + rendered HTML/text digest and updates `last_sent_at`

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::post;
use natalis::api::{ApiConfig, AppState, build_router};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter};
use natalis::saas::{AlertsConfig, AuthService};
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Clone, Default)]
struct CapturedEmail {
    auth_header: String,
    payload: serde_json::Value,
}

async fn spawn_mock_resend() -> Result<
    (
        String,
        Arc<Mutex<Vec<CapturedEmail>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::clone(&captured);
    let app = Router::new()
        .route("/emails", post(mock_resend_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/emails"), captured, handle))
}

async fn mock_resend_handler(
    State(captured): State<Arc<Mutex<Vec<CapturedEmail>>>>,
    headers: HeaderMap,
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    captured.lock().await.push(CapturedEmail {
        auth_header,
        payload,
    });
    (
        StatusCode::OK,
        Json(serde_json::json!({ "id": "mock-email-1" })),
    )
}

async fn build_alerts_app(
    alerts: AlertsConfig,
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
        alerts,
        api_rate_burst: 200,
        api_rate_per_sec: 50.0,
        ..Default::default()
    };

    Ok((build_router(state, &api_cfg), pool))
}

async fn register_and_optionally_save_chart(
    app: &Router,
    email: &str,
) -> Result<(Uuid, String, Uuid), Box<dyn std::error::Error>> {
    let reg = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "super-secure-password",
                        "display_name": "Transit Alert Tester",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(reg.status(), StatusCode::CREATED);
    let reg_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(reg.into_body(), 1024 * 64).await?)?;
    let uid = Uuid::parse_str(
        reg_json
            .pointer("/user/id")
            .and_then(|v| v.as_str())
            .ok_or("missing user.id")?,
    )?;
    let token = reg_json
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or("missing token")?
        .to_string();

    let save = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/vault/charts")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(
                    serde_json::json!({
                        "label": "J2000 London",
                        "birth_input": {
                            "date": "2000-01-01",
                            "time": "12:00:00",
                            "unknownTime": false,
                            "timezone": "Europe/London",
                            "latitude": 51.5074,
                            "longitude": -0.1278,
                            "zodiacMode": "tropical",
                            "houseSystem": "placidus"
                        }
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(save.status(), StatusCode::CREATED);
    let save_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(save.into_body(), 1024 * 64).await?)?;
    let chart_id = Uuid::parse_str(
        save_json
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or("missing chart id")?,
    )?;

    Ok((uid, token, chart_id))
}

#[tokio::test]
async fn transit_alerts_blocks_free_users_and_allows_pro_preview_and_save()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, pool) = build_alerts_app(AlertsConfig::default()).await?;
    let email = format!("alerts-free-{}@example.com", Uuid::new_v4());
    let (uid, token, chart_id) = register_and_optionally_save_chart(&app, &email).await?;
    let auth_hdr = format!("Bearer {token}");

    let free_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/alerts/transits")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(
                    serde_json::json!({ "enabled": true, "saved_chart_id": chart_id, "timezone": "UTC" }).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(free_put.status(), StatusCode::FORBIDDEN);

    let free_test = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/alerts/transits/send-test")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(free_test.status(), StatusCode::FORBIDDEN);

    // Promote user to Pro -> PUT + send-test preview succeed cleanly.
    sqlx::query("UPDATE users SET tier = 'pro' WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;

    let pro_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/alerts/transits")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(
                    serde_json::json!({ "enabled": true, "saved_chart_id": chart_id, "timezone": "Asia/Manila" }).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(pro_put.status(), StatusCode::OK);
    let put_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(pro_put.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        put_json.pointer("/pref/enabled").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        put_json.get("email_configured").and_then(|v| v.as_bool()),
        Some(false)
    );

    let pro_preview = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/alerts/transits/send-test")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(pro_preview.status(), StatusCode::OK);
    let prev_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(pro_preview.into_body(), 1024 * 64).await?)?;
    assert_eq!(
        prev_json.get("preview_only").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(prev_json.get("sent").and_then(|v| v.as_bool()), Some(false));

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn transit_alerts_sends_html_digest_to_mock_resend_api()
-> Result<(), Box<dyn std::error::Error>> {
    let (mock_url, captured, _handle) = spawn_mock_resend().await?;
    let alerts_cfg = AlertsConfig {
        resend_api_key: Some("re_test_secret_123".to_string()),
        resend_api_url: mock_url,
        email_from: "Natalis <alerts@natalis.app>".to_string(),
        app_url: "https://natalis.app".to_string(),
        cron_enabled: false,
    };
    let (app, pool) = build_alerts_app(alerts_cfg).await?;
    let email = format!("alerts-pro-{}@example.com", Uuid::new_v4());
    let (uid, token, chart_id) = register_and_optionally_save_chart(&app, &email).await?;
    let auth_hdr = format!("Bearer {token}");

    sqlx::query("UPDATE users SET tier = 'pro' WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/alerts/transits")
                .header("content-type", "application/json")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::from(
                    serde_json::json!({ "enabled": true, "saved_chart_id": chart_id, "timezone": "UTC" }).to_string(),
                ))?,
        )
        .await?;

    let send_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/alerts/transits/send-test")
                .header(header::AUTHORIZATION, &auth_hdr)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(send_resp.status(), StatusCode::OK);
    let send_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(send_resp.into_body(), 1024 * 64).await?)?;
    assert_eq!(send_json.get("sent").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        send_json.get("preview_only").and_then(|v| v.as_bool()),
        Some(false)
    );

    let emails = captured.lock().await;
    assert_eq!(emails.len(), 1);
    assert_eq!(emails[0].auth_header, "Bearer re_test_secret_123");
    assert_eq!(
        emails[0].payload.pointer("/to/0").and_then(|v| v.as_str()),
        Some(email.as_str())
    );
    assert!(
        emails[0]
            .payload
            .get("html")
            .and_then(|v| v.as_str())
            .is_some_and(|h| h.contains("J2000 London"))
    );
    drop(emails);

    let last_sent: (Option<String>,) =
        sqlx::query_as("SELECT last_sent_at::TEXT FROM transit_alert_prefs WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert!(
        last_sent.0.is_some(),
        "last_sent_at should be recorded after send"
    );

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    Ok(())
}
