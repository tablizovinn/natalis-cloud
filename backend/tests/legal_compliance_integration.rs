// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Legal & Compliance Hardening Pack (`v2.0.0-alpha.14`):
//! - Active clickwrap (`accept_terms: true`) enforced with `422 terms_required` + `terms_accepted_at` stored
//! - Self-service `DELETE /api/v1/auth/me` cascades saved charts & alert prefs and clears session cookie
//! - Resend digest includes `List-Unsubscribe` header + signed unsubscribe link; `GET` & `POST` unsubscribe disable alerts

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
use natalis::saas::{AlertsConfig, AuthService};
use sqlx::{PgPool, Row};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

async fn spawn_mock_resend() -> Result<
    (
        String,
        Arc<Mutex<Vec<serde_json::Value>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::clone(&captured);
    let app = Router::new()
        .route(
            "/emails",
            post(
                |State(buf): State<Arc<Mutex<Vec<serde_json::Value>>>>,
                 Json(payload): Json<serde_json::Value>| async move {
                    buf.lock().await.push(payload);
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({ "id": "mock-unsub-1" })),
                    )
                        .into_response()
                },
            ),
        )
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/emails"), captured, handle))
}

async fn build_compliance_app(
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

#[tokio::test]
async fn clickwrap_terms_required_and_timestamp_persisted() -> Result<(), Box<dyn std::error::Error>>
{
    let (app, pool) = build_compliance_app(AlertsConfig::default()).await?;
    let email = format!("legal-terms-{}@example.com", Uuid::new_v4());

    // Omitted accept_terms -> 422 terms_required
    let denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "TestPassword123!"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(denied.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let denied_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(denied.into_body(), 1024 * 64).await?)?;
    assert_eq!(denied_json["code"], "terms_required");

    // accept_terms: true -> 201 Created + terms_accepted_at non-null in PostgreSQL
    let ok = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "email": email,
                        "password": "TestPassword123!",
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(ok.status(), StatusCode::CREATED);

    let row = sqlx::query(
        "SELECT id, terms_accepted_at IS NOT NULL AS accepted FROM users WHERE email = $1",
    )
    .bind(&email)
    .fetch_one(&pool)
    .await?;
    let accepted: bool = row.get("accepted");
    let uid: Uuid = row.get("id");
    assert!(accepted);

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn delete_account_cascades_data_and_invalidates_me() -> Result<(), Box<dyn std::error::Error>>
{
    let (app, pool) = build_compliance_app(AlertsConfig::default()).await?;
    let email = format!("legal-delete-{}@example.com", Uuid::new_v4());

    let reg = app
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
    let token = reg_json["token"]
        .as_str()
        .ok_or("missing token")?
        .to_string();

    // Save a chart + alert pref row
    let save_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/vault/charts")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(
                    serde_json::json!({
                        "label": "Delete Me Chart",
                        "birth_input": {
                            "date": "2000-01-01",
                            "time": "12:00:00",
                            "timezone": "UTC",
                            "latitude": 51.5074,
                            "longitude": -0.1278
                        }
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(save_resp.status(), StatusCode::CREATED);

    // Delete account
    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(del_resp.status(), StatusCode::OK);
    let set_cookie = del_resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(set_cookie.contains("Max-Age=0"));

    // Subsequent /me returns 401 and saved_charts cascaded to 0
    let me_after = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(me_after.status(), StatusCode::UNAUTHORIZED);

    let chart_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM saved_charts WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert_eq!(chart_count, 0);
    Ok(())
}

#[tokio::test]
async fn transit_digest_includes_unsubscribe_header_and_disables_alerts()
-> Result<(), Box<dyn std::error::Error>> {
    let (mock_url, captured, _mock_handle) = spawn_mock_resend().await?;
    let alerts_cfg = AlertsConfig {
        resend_api_key: Some("re_mock_test_key".to_string()),
        resend_api_url: mock_url,
        email_from: "Natalis <alerts@natalis.app>".to_string(),
        app_url: "https://natalis.app".to_string(),
        cron_enabled: false,
    };
    let (app, pool) = build_compliance_app(alerts_cfg).await?;
    let email = format!("legal-unsub-{}@example.com", Uuid::new_v4());

    let reg = app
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
                        "accept_terms": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    let reg_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(reg.into_body(), 1024 * 64).await?)?;
    let uid = Uuid::parse_str(
        reg_json
            .pointer("/user/id")
            .and_then(|v| v.as_str())
            .ok_or("missing user.id")?,
    )?;
    let token = reg_json["token"]
        .as_str()
        .ok_or("missing token")?
        .to_string();

    // Upgrade to Pro and save a chart
    sqlx::query("UPDATE users SET tier = 'pro' WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;

    let save_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/vault/charts")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(
                    serde_json::json!({
                        "label": "Unsub Chart",
                        "birth_input": {
                            "date": "1995-06-15",
                            "time": "08:30:00",
                            "timezone": "UTC",
                            "latitude": 51.5074,
                            "longitude": -0.1278
                        }
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    let save_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(save_resp.into_body(), 1024 * 64).await?)?;
    let chart_id = save_json["id"].as_str().ok_or("missing chart id")?;

    // Enable alerts
    let put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/alerts/transits")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(
                    serde_json::json!({
                        "enabled": true,
                        "saved_chart_id": chart_id,
                        "timezone": "UTC"
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(put_resp.status(), StatusCode::OK);

    // Send test digest via mock Resend
    let send_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/alerts/transits/send-test")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(send_resp.status(), StatusCode::OK);

    let payloads = captured.lock().await;
    assert_eq!(payloads.len(), 1);
    let list_unsub = payloads[0]
        .pointer("/headers/List-Unsubscribe")
        .and_then(|v| v.as_str())
        .ok_or("missing List-Unsubscribe header")?
        .to_string();
    drop(payloads);

    assert!(
        list_unsub.starts_with("<https://natalis.app/api/v1/alerts/transits/unsubscribe?token=")
    );
    let unsub_url = list_unsub.trim_matches(|c| c == '<' || c == '>');
    let path_and_query = unsub_url
        .strip_prefix("https://natalis.app")
        .ok_or("unexpected unsub url prefix")?;

    // Tampered token -> 401
    let bad = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("{path_and_query}x"))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);

    // Valid GET unsubscribe -> 200 HTML and disables alert pref
    let get_unsub = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(path_and_query)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(get_unsub.status(), StatusCode::OK);
    let html_body = String::from_utf8(
        axum::body::to_bytes(get_unsub.into_body(), 1024 * 64)
            .await?
            .to_vec(),
    )?;
    assert!(html_body.contains("Alerts Paused"));

    let enabled_after_get: bool =
        sqlx::query_scalar("SELECT enabled FROM transit_alert_prefs WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert!(!enabled_after_get);

    // Re-enable and verify RFC 8058 POST one-click unsubscribe
    sqlx::query("UPDATE transit_alert_prefs SET enabled = TRUE WHERE user_id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    let post_unsub = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path_and_query)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(post_unsub.status(), StatusCode::OK);

    let enabled_after_post: bool =
        sqlx::query_scalar("SELECT enabled FROM transit_alert_prefs WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await?;
    assert!(!enabled_after_post);

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await?;
    Ok(())
}
