// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for Phase 1 Cloud LLM routing (OpenRouter-compatible client,
//! Free vs. Pro model selection, Bearer/OpenRouter headers, `429`/`5xx` fallback retry,
//! cloud concurrency ceiling, missing-key HTTP `503`, and `LlmConfig` secret redaction).

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use futures_util::StreamExt;
use natalis::api::{ApiConfig, AppState, HealthResponse, build_router};
use natalis::astrology::{NatalChartOptions, NatalChartRequest, compute_natal_chart};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::ask::{AskEngine, ChartAskRequest, prepare_ask};
use natalis::interpreter::prompts::ReadingOptions;
use natalis::interpreter::{
    AiTier, DEFAULT_FREE_MODEL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter,
};
use natalis::time::LocalBirthInput;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;

#[derive(Debug, Clone)]
struct CapturedRequest {
    auth_header: Option<String>,
    referer: Option<String>,
    title: Option<String>,
    model: Option<String>,
    has_cache_prompt: bool,
    reasoning_disabled: bool,
}

#[derive(Clone)]
struct MockCloudState {
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    rate_limit_model: Option<String>,
    reasoning_only: bool,
}

async fn spawn_mock_cloud_llm(
    rate_limit_model: Option<String>,
) -> Result<
    (
        String,
        Arc<Mutex<Vec<CapturedRequest>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    spawn_mock_cloud_llm_with_mode(rate_limit_model, false).await
}

async fn spawn_mock_cloud_llm_with_mode(
    rate_limit_model: Option<String>,
    reasoning_only: bool,
) -> Result<
    (
        String,
        Arc<Mutex<Vec<CapturedRequest>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let state = MockCloudState {
        requests: Arc::clone(&requests),
        rate_limit_model,
        reasoning_only,
    };

    // Intentionally exposes NO `/health` route to prove cloud mode never probes `/health`.
    let app = Router::new()
        .route("/v1/chat/completions", post(mock_cloud_chat_completions))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((
        format!("http://{addr}/v1/chat/completions"),
        requests,
        handle,
    ))
}

async fn mock_cloud_chat_completions(
    State(state): State<MockCloudState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let model = body.get("model").and_then(|v| v.as_str()).map(String::from);
    let captured = CapturedRequest {
        auth_header: headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
        referer: headers
            .get("http-referer")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
        title: headers
            .get("x-title")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
        model: model.clone(),
        has_cache_prompt: body.get("cache_prompt").is_some(),
        reasoning_disabled: body
            .get("reasoning")
            .and_then(|r| r.get("enabled"))
            .and_then(serde_json::Value::as_bool)
            == Some(false),
    };
    state.requests.lock().await.push(captured);

    if let (Some(blocked), Some(actual)) = (state.rate_limit_model.as_deref(), model.as_deref())
        && blocked == actual
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [("content-type", "application/json")],
            r#"{"error":{"message":"rate limit exceeded"}}"#.to_string(),
        );
    }

    if state.reasoning_only {
        let sse = "data: {\"choices\":[{\"delta\":{\"reasoning\":\"thinking silently...\"}}]}\n\n\
                   data: [DONE]\n\n"
            .to_string();
        return (StatusCode::OK, [("content-type", "text/event-stream")], sse);
    }

    let model_label = model.unwrap_or_else(|| "unknown".to_string());
    let sse = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":\"ok:{model_label}\"}}}}]}}\n\n\
         data: [DONE]\n\n"
    );
    (StatusCode::OK, [("content-type", "text/event-stream")], sse)
}

async fn build_cloud_app(
    config: LlmConfig,
) -> Result<(Router, Arc<EphemerisEngine>, LlmInterpreter), Box<dyn std::error::Error>> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");

    let ephemeris = Arc::new(EphemerisEngine::new(&ephe_dir)?);
    let pool = connect_pool(&database_url).await?;
    run_migrations(&pool).await?;

    let interpreter = LlmInterpreter::from_config(config, reqwest::Client::new());
    let state = AppState {
        ephemeris: Arc::clone(&ephemeris),
        pool,
        interpreter: interpreter.clone(),
    };
    Ok((
        build_router(state, &ApiConfig::default()),
        ephemeris,
        interpreter,
    ))
}

fn sample_natal_request() -> Result<NatalChartRequest, Box<dyn std::error::Error>> {
    Ok(NatalChartRequest {
        birth: LocalBirthInput {
            date: "2000-01-01".parse()?,
            time: Some("12:00:00".parse()?),
            timezone: "Europe/London".to_string(),
            disambiguation: None,
        },
        latitude: 51.5074,
        longitude: -0.1278,
        options: NatalChartOptions::default(),
    })
}

#[test]
fn llm_config_debug_redacts_api_key() -> Result<(), Box<dyn std::error::Error>> {
    let secret = "sk-or-v1-super-secret-value-12345";
    let cfg = LlmConfig::cloud(
        "https://openrouter.ai/api/v1/chat/completions".to_string(),
        Some(secret.to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        Some(DEFAULT_FREE_MODEL.to_string()),
        32,
    );
    let dbg = format!("{cfg:?}");
    assert!(dbg.contains("[REDACTED]"));
    assert!(!dbg.contains(secret));
    Ok(())
}

#[tokio::test]
async fn cloud_mode_skips_health_probe_sends_headers_and_omits_cache_prompt()
-> Result<(), Box<dyn std::error::Error>> {
    let (mock_url, captured, _server) = spawn_mock_cloud_llm(None).await?;
    let mut cfg = LlmConfig::cloud(
        mock_url,
        Some("test-openrouter-key".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        16,
    );
    cfg.site_url = Some("https://natalis.app".to_string());
    cfg.app_name = Some("Natalis".to_string());

    let (app, _, interpreter) = build_cloud_app(cfg).await?;
    assert_eq!(interpreter.queue_snapshot().max_concurrency, 16);

    // Health succeeds in cloud mode without `/health` on upstream.
    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(health_resp.status(), StatusCode::OK);
    let health_bytes = axum::body::to_bytes(health_resp.into_body(), 1024 * 64).await?;
    let health: HealthResponse = serde_json::from_slice(&health_bytes)?;
    assert_eq!(health.status, "ok");
    assert!(health.llm.ok);
    assert!(health.llm.detail.contains("cloud ready"));

    // Natal interpret routes to Pro model with Bearer + OpenRouter headers and no `cache_prompt`.
    let body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278,
        "section_index": 1
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let raw = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    assert!(raw.contains(DEFAULT_PRO_MODEL));
    assert!(raw.contains("event: done"));

    let reqs = captured.lock().await;
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    assert_eq!(r.auth_header.as_deref(), Some("Bearer test-openrouter-key"));
    assert_eq!(r.referer.as_deref(), Some("https://natalis.app"));
    assert_eq!(r.title.as_deref(), Some("Natalis"));
    assert_eq!(r.model.as_deref(), Some(DEFAULT_PRO_MODEL));
    assert!(!r.has_cache_prompt);
    assert!(r.reasoning_disabled);
    Ok(())
}

#[tokio::test]
async fn cloud_mode_missing_api_key_returns_503_zero_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let (mock_url, captured, _server) = spawn_mock_cloud_llm(None).await?;
    let cfg = LlmConfig::cloud(
        mock_url,
        None,
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        32,
    );
    let (app, _, _) = build_cloud_app(cfg).await?;

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(health_resp.status(), StatusCode::OK);
    let health_bytes = axum::body::to_bytes(health_resp.into_body(), 1024 * 64).await?;
    let health: HealthResponse = serde_json::from_slice(&health_bytes)?;
    assert_eq!(health.status, "degraded_llm_offline");
    assert!(!health.llm.ok);

    let body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(captured.lock().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn free_and_pro_tier_routing_for_interpret_and_ask() -> Result<(), Box<dyn std::error::Error>>
{
    let (mock_url, captured, _server) = spawn_mock_cloud_llm(None).await?;
    let cfg = LlmConfig::cloud(
        mock_url,
        Some("sk-tier-test".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        8,
    );
    let (_, ephemeris, interpreter) = build_cloud_app(cfg).await?;
    let chart = compute_natal_chart(&ephemeris, &sample_natal_request()?)?;

    // Interpretation: Free tier -> DeepSeek Flash, Pro tier -> Claude Haiku.
    let mut free_stream = interpreter
        .start_interpretation_stream_for_tier(
            chart.clone(),
            ReadingOptions::default(),
            Some(1),
            AiTier::Free,
        )
        .await?;
    while free_stream.next().await.is_some() {}

    let mut pro_stream = interpreter
        .start_interpretation_stream_for_tier(
            chart.clone(),
            ReadingOptions::default(),
            Some(1),
            AiTier::Pro,
        )
        .await?;
    while pro_stream.next().await.is_some() {}

    // Q&A: Free tier -> DeepSeek Flash, Pro tier -> Claude Haiku.
    let chart_json = serde_json::to_value(&chart)?;
    let ask_free = prepare_ask(ChartAskRequest {
        engine: AskEngine::Natal,
        chart_data: chart_json.clone(),
        focus_context: None,
        history: Vec::new(),
        question: "What stands out most about my Sun?".to_string(),
    })?;
    let mut ask_free_stream = interpreter
        .start_ask_stream_for_tier(ask_free, AiTier::Free)
        .await?;
    while ask_free_stream.next().await.is_some() {}

    let ask_pro = prepare_ask(ChartAskRequest {
        engine: AskEngine::Natal,
        chart_data: chart_json,
        focus_context: None,
        history: Vec::new(),
        question: "Summarize my core tension.".to_string(),
    })?;
    let mut ask_pro_stream = interpreter
        .start_ask_stream_for_tier(ask_pro, AiTier::Pro)
        .await?;
    while ask_pro_stream.next().await.is_some() {}

    let reqs = captured.lock().await;
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].model.as_deref(), Some(DEFAULT_FREE_MODEL));
    assert_eq!(reqs[1].model.as_deref(), Some(DEFAULT_PRO_MODEL));
    assert_eq!(reqs[2].model.as_deref(), Some(DEFAULT_FREE_MODEL));
    assert_eq!(reqs[3].model.as_deref(), Some(DEFAULT_PRO_MODEL));
    Ok(())
}

#[tokio::test]
async fn cloud_mode_retries_fallback_model_on_429() -> Result<(), Box<dyn std::error::Error>> {
    let (mock_url, captured, _server) =
        spawn_mock_cloud_llm(Some(DEFAULT_PRO_MODEL.to_string())).await?;
    let cfg = LlmConfig::cloud(
        mock_url,
        Some("sk-fallback-test".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        Some(DEFAULT_FREE_MODEL.to_string()),
        8,
    );
    let (app, _, _) = build_cloud_app(cfg).await?;

    let body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278,
        "section_index": 1
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let raw = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    assert!(raw.contains(&format!("ok:{DEFAULT_FREE_MODEL}")));
    assert!(raw.contains("event: done"));

    let reqs = captured.lock().await;
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].model.as_deref(), Some(DEFAULT_PRO_MODEL));
    assert_eq!(reqs[1].model.as_deref(), Some(DEFAULT_FREE_MODEL));
    Ok(())
}

#[tokio::test]
async fn cloud_mode_reasoning_only_zero_content_emits_error_event()
-> Result<(), Box<dyn std::error::Error>> {
    let (mock_url, _captured, _server) = spawn_mock_cloud_llm_with_mode(None, true).await?;
    let cfg = LlmConfig::cloud(
        mock_url,
        Some("sk-reasoning-test".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        8,
    );
    let (app, _, _) = build_cloud_app(cfg).await?;

    let body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278,
        "section_index": 1
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let raw = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    assert!(raw.contains("event: error"));
    assert!(raw.contains("llm_empty_response"));
    assert!(!raw.contains("event: section_done"));
    assert!(!raw.contains("event: done"));
    Ok(())
}

#[tokio::test]
async fn length_truncated_section_auto_continues_to_completion()
-> Result<(), Box<dyn std::error::Error>> {
    use natalis::interpreter::prompts::SectionPrompt;

    let call_count = Arc::new(Mutex::new(0_usize));
    let call_count_srv = Arc::clone(&call_count);

    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(_body): Json<serde_json::Value>| {
            let counter = Arc::clone(&call_count_srv);
            async move {
                let n = {
                    let mut guard = counter.lock().await;
                    *guard += 1;
                    *guard
                };
                let sse = if n == 1 {
                    "data: {\"choices\":[{\"delta\":{\"content\":\"The Moon squares the Ascendant and op\"},\"finish_reason\":null}]}\n\n\
                     data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n\
                     data: [DONE]\n\n"
                } else {
                    "data: {\"choices\":[{\"delta\":{\"content\":\"poses the Part of Fortune, completing the triad.\"},\"finish_reason\":null}]}\n\n\
                     data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
                     data: [DONE]\n\n"
                };
                axum::response::Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "text/event-stream")
                    .body(Body::from(sse))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = LlmConfig::cloud(
        format!("http://{addr}/v1/chat/completions"),
        Some("sk-test".to_string()),
        DEFAULT_FREE_MODEL.to_string(),
        DEFAULT_PRO_MODEL.to_string(),
        None,
        4,
    );
    let interpreter = LlmInterpreter::from_config(cfg, reqwest::Client::new());
    let prompt = SectionPrompt {
        index: 1,
        id: "core_identity",
        title: "Core Identity & Angles",
        system: "Test system".to_string(),
        user: "Test user".to_string(),
        max_tokens: 100,
        cache_prompt: false,
    };

    let (cache_tx, cache_rx) = tokio::sync::oneshot::channel();
    let mut stream = interpreter
        .start_prompts_stream_for_tier(vec![prompt], AiTier::Pro, Some(cache_tx))
        .await?;
    while stream.next().await.is_some() {}

    let cached = cache_rx.await?;
    assert_eq!(cached.len(), 1);
    assert_eq!(
        cached[0].text,
        "The Moon squares the Ascendant and opposes the Part of Fortune, completing the triad."
    );
    assert_eq!(*call_count.lock().await, 2);
    Ok(())
}
