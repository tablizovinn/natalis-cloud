// SPDX-License-Identifier: AGPL-3.0-or-later

//! Integration tests for the local AI interpretation orchestrator (Milestone 4: FR-008).
//!
//! Verifies:
//! 1. Offline LLM returns HTTP `503 Service Unavailable` with zero canned fallback text.
//! 2. Upstream LLM HTTP 500 error returns HTTP `503` (zero fallback).
//! 3. Full 4-section SSE pipeline streams `meta`, `queue`, 4× (`section_start`, `token`, `section_done`),
//!    and `done`, while feeding every single placement and aspect from the deterministic Rust chart.
//! 4. Unknown birth time mode omits houses/angles/Part of Fortune from LLM prompts.
//! 5. GPU concurrency semaphore (`max_concurrency = 1`) serializes overlapping LLM streams,
//!    emits `queue` status events, never blocks `/api/v1/charts/natal`, and releases permits on completion.
//! 6. Mid-stream upstream error emits `event: error` with zero canned text and releases GPU permit.

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, ApiErrorBody, AppState, build_router};
use natalis::astrology::NatalChart;
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::LlmInterpreter;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tower::ServiceExt;

#[derive(Clone)]
struct MockLlmState {
    captured_prompts: Arc<Mutex<Vec<String>>>,
    call_counter: Arc<AtomicUsize>,
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    fail_on_call: usize,
    delay_ms: u64,
}

impl MockLlmState {
    fn new(fail_on_call: usize, delay_ms: u64) -> Self {
        Self {
            captured_prompts: Arc::new(Mutex::new(Vec::new())),
            call_counter: Arc::new(AtomicUsize::new(0)),
            in_flight: Arc::new(AtomicUsize::new(0)),
            max_in_flight: Arc::new(AtomicUsize::new(0)),
            fail_on_call,
            delay_ms,
        }
    }
}

async fn spawn_mock_llm(
    state: MockLlmState,
) -> Result<(String, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let app = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/v1/chat/completions", post(mock_chat_completions))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/v1/chat/completions"), handle))
}

async fn mock_chat_completions(
    State(state): State<MockLlmState>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let cur = state.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
    state.max_in_flight.fetch_max(cur, Ordering::SeqCst);

    let call_num = state.call_counter.fetch_add(1, Ordering::SeqCst) + 1;
    let user_prompt = body
        .get("messages")
        .and_then(|m| m.get(1))
        .and_then(|u| u.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .to_string();
    state.captured_prompts.lock().await.push(user_prompt);

    if state.delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(state.delay_ms)).await;
    }

    state.in_flight.fetch_sub(1, Ordering::SeqCst);

    if state.fail_on_call == call_num {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            [("content-type", "application/json")],
            r#"{"error":"simulated GPU backend failure"}"#.to_string(),
        );
    }

    let sse_payload = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":\"Chunk-A-call-{call_num} \"}}}}]}}\n\n\
         data: {{\"choices\":[{{\"delta\":{{\"content\":\"Chunk-B-call-{call_num}\"}}}}]}}\n\n\
         data: [DONE]\n\n"
    );

    (
        StatusCode::OK,
        [("content-type", "text/event-stream")],
        sse_payload,
    )
}

async fn build_app_with_llm(
    llm_api_url: String,
    max_concurrency: usize,
) -> Result<(Router, LlmInterpreter), Box<dyn std::error::Error>> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");

    let ephemeris = Arc::new(EphemerisEngine::new(&ephe_dir)?);
    let pool = connect_pool(&database_url).await?;
    run_migrations(&pool).await?;

    let interpreter = LlmInterpreter::new(
        llm_api_url,
        "test-uncensored-model".to_string(),
        reqwest::Client::new(),
        max_concurrency,
    );
    let state = AppState {
        ephemeris,
        pool,
        interpreter: interpreter.clone(),
    };
    Ok((build_router(state, &ApiConfig::default()), interpreter))
}

fn parse_sse_events(raw: &str) -> Vec<(String, serde_json::Value)> {
    let mut out = Vec::new();
    for block in raw.split("\n\n") {
        let mut evt = String::new();
        let mut data = String::new();
        for line in block.lines() {
            if let Some(e) = line.strip_prefix("event:") {
                evt = e.trim().to_string();
            } else if let Some(d) = line.strip_prefix("data:") {
                data.push_str(d.trim());
            }
        }
        if !evt.is_empty()
            && !data.is_empty()
            && let Ok(val) = serde_json::from_str(&data)
        {
            out.push((evt, val));
        }
    }
    out
}

#[tokio::test]
async fn offline_llm_returns_http_503_with_zero_fallback_text()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, _interp) =
        build_app_with_llm("http://127.0.0.1:18091/v1/chat/completions".to_string(), 1).await?;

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
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await?;
    let err: ApiErrorBody = serde_json::from_slice(&bytes)?;
    assert_eq!(err.code, "llm_unavailable");
    assert_eq!(
        err.details
            .as_ref()
            .and_then(|d| d.get("fallback_policy"))
            .and_then(|v| v.as_str()),
        Some("zero_fallback")
    );
    Ok(())
}

#[tokio::test]
async fn upstream_section1_http_500_returns_503_with_zero_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_state = MockLlmState::new(1, 0);
    let (url, handle) = spawn_mock_llm(mock_state).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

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
    assert_eq!(interp.queue_snapshot().active, 0);
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn full_four_section_sse_stream_covers_all_placements_aspects_and_patterns()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_state = MockLlmState::new(0, 0);
    let (url, handle) = spawn_mock_llm(mock_state.clone()).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

    // Use C21 (1962 Aquarius Solar Eclipse stellium) to verify exhaustive prompt coverage.
    let req_json = serde_json::json!({
        "date": "1962-02-05",
        "time": "05:30:00",
        "timezone": "Asia/Kolkata",
        "latitude": 28.6139,
        "longitude": 77.2090
    });

    // Fetch deterministic chart first for exact cross-verification.
    let chart_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(req_json.to_string()))?,
        )
        .await?;
    assert_eq!(chart_resp.status(), StatusCode::OK);
    let chart_bytes = axum::body::to_bytes(chart_resp.into_body(), 2 * 1024 * 1024).await?;
    let chart: NatalChart = serde_json::from_slice(&chart_bytes)?;

    let sse_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(req_json.to_string()))?,
        )
        .await?;
    assert_eq!(sse_resp.status(), StatusCode::OK);
    let ct = sse_resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(
        ct.starts_with("text/event-stream"),
        "unexpected content-type: {ct}"
    );

    let raw_bytes = axum::body::to_bytes(sse_resp.into_body(), 4 * 1024 * 1024).await?;
    let raw_text = String::from_utf8(raw_bytes.to_vec())?;
    let events = parse_sse_events(&raw_text);

    let section_starts: Vec<&str> = events
        .iter()
        .filter(|(e, _)| e == "section_start")
        .filter_map(|(_, v)| v.get("id").and_then(|s| s.as_str()))
        .collect();
    assert_eq!(
        section_starts,
        vec![
            "core_identity",
            "planetary_placements",
            "aspect_matrix",
            "patterns_synthesis"
        ]
    );

    let done_evt = events
        .iter()
        .find(|(e, _)| e == "done")
        .ok_or("missing done SSE event")?;
    assert_eq!(
        done_evt
            .1
            .get("sections_completed")
            .and_then(|v| v.as_u64()),
        Some(4)
    );
    assert_eq!(
        done_evt
            .1
            .get("total_chunks_emitted")
            .and_then(|v| v.as_u64()),
        Some(8)
    );

    // Inspect the 4 prompts actually sent to the LLM: every placement & every aspect must be listed.
    let prompts = mock_state.captured_prompts.lock().await;
    assert_eq!(prompts.len(), 4);
    for p in &chart.placements {
        assert!(
            prompts[1].contains(&p.formatted_position) && prompts[1].contains(&p.name),
            "Section 2 prompt missing placement {} {}",
            p.name,
            p.formatted_position
        );
    }
    for asp in &chart.aspects {
        let needle = format!(
            "{} {} {}",
            asp.body_a.display_name(),
            asp.aspect.display_name(),
            asp.body_b.display_name()
        );
        assert!(
            prompts[2].contains(&needle),
            "Section 3 prompt missing aspect '{needle}'"
        );
    }
    assert!(prompts[3].contains("stellium"));

    assert_eq!(interp.queue_snapshot().active, 0);
    assert_eq!(interp.queue_snapshot().queued, 0);
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn unknown_birth_time_omits_houses_and_angles_from_llm_prompts()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_state = MockLlmState::new(0, 0);
    let (url, handle) = spawn_mock_llm(mock_state.clone()).await?;
    let (app, _interp) = build_app_with_llm(url, 1).await?;

    let req_json = serde_json::json!({
        "date": "1990-05-20",
        "unknown_time": true,
        "timezone": "Asia/Kathmandu",
        "latitude": 27.7172,
        "longitude": 85.3240
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(req_json.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024).await?;

    let prompts = mock_state.captured_prompts.lock().await;
    assert_eq!(prompts.len(), 4);
    assert!(prompts[0].contains("UNKNOWN BIRTH TIME MODE"));
    assert!(prompts[0].contains("±6.5°"));
    assert!(!prompts[1].contains("Part of Fortune"));
    assert!(!prompts[2].contains("Ascendant"));
    assert!(!prompts[2].contains("Midheaven"));
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn gpu_semaphore_queues_concurrent_streams_without_blocking_math_endpoint()
-> Result<(), Box<dyn std::error::Error>> {
    // 35 ms per section * 4 sections = ~140 ms per stream, ensuring genuine overlap.
    let mock_state = MockLlmState::new(0, 35);
    let (url, handle) = spawn_mock_llm(mock_state.clone()).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

    let req_body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278
    })
    .to_string();

    let app1 = app.clone();
    let body1 = req_body.clone();
    let t1 = tokio::spawn(async move {
        let resp = app1
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/natal/interpret")
                    .header("content-type", "application/json")
                    .body(Body::from(body1))
                    .ok()?,
            )
            .await
            .ok()?;
        let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
            .await
            .ok()?;
        String::from_utf8(bytes.to_vec()).ok()
    });

    // Give Stream 1 a tiny head start so it holds the single GPU semaphore permit.
    tokio::time::sleep(Duration::from_millis(20)).await;

    let app2 = app.clone();
    let body2 = req_body.clone();
    let t2 = tokio::spawn(async move {
        let resp = app2
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/natal/interpret")
                    .header("content-type", "application/json")
                    .body(Body::from(body2))
                    .ok()?,
            )
            .await
            .ok()?;
        let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
            .await
            .ok()?;
        String::from_utf8(bytes.to_vec()).ok()
    });

    // While both AI streams are active/queued, `/api/v1/charts/natal` MUST remain instant (< 50 ms).
    let t0 = Instant::now();
    let math_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(req_body))?,
        )
        .await?;
    let math_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(math_resp.status(), StatusCode::OK);
    assert!(
        math_ms < 50.0,
        "/charts/natal was blocked during LLM streaming ({math_ms:.2} ms)"
    );

    let s1 = t1.await?.ok_or("stream 1 failed")?;
    let s2 = t2.await?.ok_or("stream 2 failed")?;

    let e1 = parse_sse_events(&s1);
    let e2 = parse_sse_events(&s2);
    assert!(
        e1.iter()
            .any(|(e, v)| e == "done" && v["sections_completed"] == 4)
    );
    assert!(
        e2.iter()
            .any(|(e, v)| e == "done" && v["sections_completed"] == 4)
    );

    // At least one of the two concurrent streams must have observed queued status.
    let saw_queued = e1
        .iter()
        .chain(e2.iter())
        .any(|(e, v)| e == "queue" && v["status"] == "queued");
    assert!(
        saw_queued,
        "expected second concurrent stream to emit queue=queued event"
    );

    // Semaphore MUST have prevented overlapping GPU execution.
    assert_eq!(
        mock_state.max_in_flight.load(Ordering::SeqCst),
        1,
        "GPU semaphore allowed concurrent LLM calls > 1"
    );
    assert_eq!(interp.queue_snapshot().active, 0);
    assert_eq!(interp.queue_snapshot().queued, 0);
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn mid_stream_section2_failure_emits_sse_error_and_releases_permit()
-> Result<(), Box<dyn std::error::Error>> {
    // Succeed on Section 1, fail with HTTP 500 on Section 2.
    let mock_state = MockLlmState::new(2, 0);
    let (url, handle) = spawn_mock_llm(mock_state).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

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
    assert_eq!(resp.status(), StatusCode::OK);
    let raw = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    let events = parse_sse_events(&raw);

    assert!(
        events
            .iter()
            .any(|(e, v)| e == "section_done" && v["id"] == "core_identity")
    );
    assert!(
        events
            .iter()
            .any(|(e, v)| e == "error" && v["code"] == "llm_stream_error")
    );
    assert!(!events.iter().any(|(e, _)| e == "done"));
    assert_eq!(interp.queue_snapshot().active, 0);
    handle.abort();
    Ok(())
}

// -----------------------------------------------------------------------------
// POST /api/ai/ask Grounded Q&A Integration Tests
// -----------------------------------------------------------------------------

#[derive(Clone)]
struct MockAskState {
    captured_bodies: Arc<Mutex<Vec<serde_json::Value>>>,
    chunk_count: usize,
    chunk_delay_ms: u64,
}

impl MockAskState {
    fn new(chunk_count: usize, chunk_delay_ms: u64) -> Self {
        Self {
            captured_bodies: Arc::new(Mutex::new(Vec::new())),
            chunk_count,
            chunk_delay_ms,
        }
    }
}

async fn spawn_mock_ask_llm(
    state: MockAskState,
) -> Result<(String, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let app = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/v1/chat/completions", post(mock_ask_completions))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/v1/chat/completions"), handle))
}

async fn mock_ask_completions(
    State(state): State<MockAskState>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    state.captured_bodies.lock().await.push(body);
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<String, std::convert::Infallible>>(16);
    let chunk_count = state.chunk_count;
    let chunk_delay_ms = state.chunk_delay_ms;

    tokio::spawn(async move {
        for idx in 1..=chunk_count {
            let chunk = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"qa-token-{idx} \"}}}}]}}\n\n"
            );
            if tx.send(Ok(chunk)).await.is_err() {
                return;
            }
            if chunk_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(chunk_delay_ms)).await;
            }
        }
        let _ = tx.send(Ok("data: [DONE]\n\n".to_string())).await;
    });

    (
        StatusCode::OK,
        [("content-type", "text/event-stream")],
        Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx)),
    )
}

#[tokio::test]
async fn ask_endpoint_validates_empty_and_overlong_questions()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, _interp) =
        build_app_with_llm("http://127.0.0.1:18092/v1/chat/completions".to_string(), 1).await?;

    let empty_payload = serde_json::json!({
        "engine": "natal",
        "chart_data": { "time": { "unknown_time": false }, "placements": [] },
        "question": "   "
    });
    let resp_empty = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(empty_payload.to_string()))?,
        )
        .await?;
    assert_eq!(resp_empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let err_empty: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(resp_empty.into_body(), 64 * 1024).await?)?;
    assert_eq!(err_empty.code, "empty_question");

    let long_payload = serde_json::json!({
        "engine": "natal",
        "chart_data": { "time": { "unknown_time": false }, "placements": [] },
        "question": "x".repeat(601)
    });
    let resp_long = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(long_payload.to_string()))?,
        )
        .await?;
    assert_eq!(resp_long.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let err_long: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(resp_long.into_body(), 64 * 1024).await?)?;
    assert_eq!(err_long.code, "question_too_long");
    Ok(())
}

#[tokio::test]
async fn ask_endpoint_offline_llm_returns_http_503_zero_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let (app, _interp) =
        build_app_with_llm("http://127.0.0.1:18093/v1/chat/completions".to_string(), 1).await?;

    let payload = serde_json::json!({
        "engine": "natal",
        "chart_data": { "time": { "unknown_time": false }, "angles": {} },
        "question": "Explain my tightest aspect."
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    let err: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 64 * 1024).await?)?;
    assert_eq!(err.code, "llm_unavailable");
    assert_eq!(
        err.details
            .as_ref()
            .and_then(|d| d.get("fallback_policy"))
            .and_then(|v| v.as_str()),
        Some("zero_fallback")
    );
    Ok(())
}

#[tokio::test]
async fn ask_endpoint_streams_grounded_sse_with_kv_cache_and_history_cap()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_state = MockAskState::new(3, 0);
    let (url, handle) = spawn_mock_ask_llm(mock_state.clone()).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

    let chart_data = serde_json::json!({
        "time": { "unknown_time": false },
        "placements": [{ "name": "Sun", "formatted_position": "10° Cap 22' 08\"" }],
        "angles": { "ascendant": { "formatted_position": "24° Ari 00' 53\"" } }
    });

    let mut history = Vec::new();
    for i in 0..5 {
        history.push(serde_json::json!({ "role": "user", "content": format!("q{i}") }));
        history.push(serde_json::json!({ "role": "assistant", "content": format!("a{i}") }));
    }

    let req_1 = serde_json::json!({
        "engine": "natal",
        "chart_data": chart_data,
        "history": history,
        "question": "What drives my Sun?"
    });
    let resp_1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(req_1.to_string()))?,
        )
        .await?;
    assert_eq!(resp_1.status(), StatusCode::OK);
    let raw_1 = String::from_utf8(
        axum::body::to_bytes(resp_1.into_body(), 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    let events_1 = parse_sse_events(&raw_1);
    assert!(
        events_1
            .iter()
            .any(|(e, v)| e == "token" && v["section"] == "qa")
    );
    assert!(
        events_1
            .iter()
            .any(|(e, v)| e == "done" && v["total_chunks_emitted"] == 3)
    );

    // Turn 2 with focus context: system message MUST remain byte-identical for KV cache reuse.
    let req_2 = serde_json::json!({
        "engine": "natal",
        "chart_data": chart_data,
        "focus_context": {
            "label": "Sun",
            "payload_key": "sun",
            "summary": "10° Cap 22' 08\""
        },
        "history": [{ "role": "user", "content": "q0" }, { "role": "assistant", "content": "a0" }],
        "question": "How does that tie to my ASC?"
    });
    let resp_2 = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(req_2.to_string()))?,
        )
        .await?;
    assert_eq!(resp_2.status(), StatusCode::OK);
    let _ = axum::body::to_bytes(resp_2.into_body(), 1024 * 1024).await?;

    let bodies = mock_state.captured_bodies.lock().await;
    assert_eq!(bodies.len(), 2);
    assert_eq!(
        bodies[0].get("cache_prompt").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        bodies[1].get("cache_prompt").and_then(|v| v.as_bool()),
        Some(true)
    );

    let sys_1 = bodies[0]["messages"][0]["content"]
        .as_str()
        .unwrap_or_default();
    let sys_2 = bodies[1]["messages"][0]["content"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(sys_1, sys_2);
    assert!(sys_1.contains("IMMUTABLE_CHART_DATA (engine=natal)"));
    assert!(sys_1.contains("10° Cap 22' 08\\\"") || sys_1.contains("10° Cap 22' 08"));

    // 10 history turns must be capped to <= 8 turns (+ 1 system + 1 current user = <= 10 total).
    let msg_count = bodies[0]["messages"].as_array().map_or(0, Vec::len);
    assert!(msg_count <= 10, "expected <= 10 messages, got {msg_count}");

    assert_eq!(interp.queue_snapshot().active, 0);
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn ask_endpoint_unknown_birth_time_blocks_houses_in_system_prompt()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_state = MockAskState::new(1, 0);
    let (url, handle) = spawn_mock_ask_llm(mock_state.clone()).await?;
    let (app, _interp) = build_app_with_llm(url, 1).await?;

    let payload = serde_json::json!({
        "engine": "natal",
        "chart_data": {
            "time": { "unknown_time": true },
            "angles": null,
            "placements": [{ "name": "Moon", "formatted_position": "04° Sco 10' 00\"" }]
        },
        "question": "Tell me about my Rising sign and Moon."
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await?;

    let bodies = mock_state.captured_bodies.lock().await;
    let sys_prompt = bodies[0]["messages"][0]["content"]
        .as_str()
        .unwrap_or_default();
    assert!(sys_prompt.contains("UNKNOWN BIRTH TIME GUARD"));
    assert!(sys_prompt.contains("Ascendant"));
    assert!(sys_prompt.contains("±6.5°"));
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn ask_endpoint_client_disconnect_aborts_upstream_and_releases_semaphore()
-> Result<(), Box<dyn std::error::Error>> {
    use futures_util::StreamExt;

    let mock_state = MockAskState::new(20, 200);
    let (url, handle) = spawn_mock_ask_llm(mock_state).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

    let payload = serde_json::json!({
        "engine": "natal",
        "chart_data": { "time": { "unknown_time": false }, "angles": {} },
        "question": "Give me a very long reading."
    });
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);

    // Read the first chunk, then immediately drop the client body stream (simulates Stop button).
    let mut stream = resp.into_body().into_data_stream();
    let _ = stream.next().await;
    drop(stream);

    let mut freed = false;
    for _ in 0..20 {
        if interp.queue_snapshot().active == 0 {
            freed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        freed,
        "semaphore permit was not released promptly after client disconnect"
    );
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn ask_endpoint_queues_behind_active_stream_and_emits_queue_ahead()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_state = MockLlmState::new(0, 45);
    let (url, handle) = spawn_mock_llm(mock_state).await?;
    let (app, interp) = build_app_with_llm(url, 1).await?;

    let natal_req = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278
    })
    .to_string();

    let app1 = app.clone();
    let t1 = tokio::spawn(async move {
        let resp = app1
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/natal/interpret")
                    .header("content-type", "application/json")
                    .body(Body::from(natal_req))
                    .ok()?,
            )
            .await
            .ok()?;
        axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
            .await
            .ok()
    });

    tokio::time::sleep(Duration::from_millis(20)).await;

    let ask_req = serde_json::json!({
        "engine": "natal",
        "chart_data": { "time": { "unknown_time": false }, "angles": {} },
        "question": "Quick follow-up question?"
    })
    .to_string();

    let resp_ask = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(ask_req))?,
        )
        .await?;
    assert_eq!(resp_ask.status(), StatusCode::OK);
    let raw_ask = String::from_utf8(
        axum::body::to_bytes(resp_ask.into_body(), 2 * 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    let events = parse_sse_events(&raw_ask);

    let queued_evt = events
        .iter()
        .find(|(e, v)| e == "queue" && v["status"] == "queued");
    assert!(
        queued_evt.is_some(),
        "expected Q&A to emit queue=queued event behind active reading"
    );
    if let Some((_, val)) = queued_evt {
        assert!(val["position"].as_u64().unwrap_or(0) >= 2);
        assert!(val["ahead"].as_u64().unwrap_or(0) >= 1);
    }
    assert!(events.iter().any(|(e, _)| e == "done"));

    let _ = t1.await?;
    assert_eq!(interp.queue_snapshot().active, 0);
    assert_eq!(interp.queue_snapshot().queued, 0);
    handle.abort();
    Ok(())
}

#[tokio::test]
async fn section_endpoint_supports_style_tone_kv_cache_validation_and_offline_503()
-> Result<(), Box<dyn std::error::Error>> {
    // 1. Offline LLM returns HTTP 503 zero-fallback on /api/ai/section.
    let (offline_app, _) =
        build_app_with_llm("http://127.0.0.1:1/v1/chat/completions".to_string(), 1).await?;
    let bad_section_body = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "style": "digest",
        "tone": "plain",
        "section_index": 9
    })
    .to_string();
    let resp_422 = offline_app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/section")
                .header("content-type", "application/json")
                .body(Body::from(bad_section_body))?,
        )
        .await?;
    assert_eq!(resp_422.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let err_422: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(resp_422.into_body(), 1024 * 1024).await?)?;
    assert_eq!(err_422.code, "invalid_section_index");

    let interpret_bad_idx = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278,
        "style": "digest",
        "tone": "plain",
        "section_index": 0
    })
    .to_string();
    let resp_422_interp = offline_app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(interpret_bad_idx))?,
        )
        .await?;
    assert_eq!(resp_422_interp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let offline_section_body = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "style": "digest",
        "tone": "plain",
        "section_index": 2
    })
    .to_string();
    let resp_503 = offline_app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/section")
                .header("content-type", "application/json")
                .body(Body::from(offline_section_body))?,
        )
        .await?;
    assert_eq!(resp_503.status(), StatusCode::SERVICE_UNAVAILABLE);
    let err_503: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(resp_503.into_body(), 1024 * 1024).await?)?;
    assert_eq!(err_503.code, "llm_unavailable");

    // 2. Capture full upstream requests to verify style, tone, cache_prompt: true,
    //    byte-identical system prefix across sections, unknown time guard, and single-section regen.
    let captured: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let cap_clone = Arc::clone(&captured);
    let mock_router = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route(
            "/v1/chat/completions",
            post(move |Json(body): Json<serde_json::Value>| {
                let cap = Arc::clone(&cap_clone);
                async move {
                    cap.lock().await.push(body);
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Single ok\"}}]}\n\ndata: [DONE]\n\n",
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/v1/chat/completions", listener.local_addr()?);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let (app, _) = build_app_with_llm(url, 1).await?;

    let full_req = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278,
        "style": "digest",
        "tone": "plain"
    })
    .to_string();
    let resp_full = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal/interpret")
                .header("content-type", "application/json")
                .body(Body::from(full_req))?,
        )
        .await?;
    assert_eq!(resp_full.status(), StatusCode::OK);
    let raw_full = String::from_utf8(
        axum::body::to_bytes(resp_full.into_body(), 4 * 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    let events_full = parse_sse_events(&raw_full);
    assert_eq!(
        events_full
            .iter()
            .find(|(e, _)| e == "done")
            .and_then(|(_, v)| v["sections_completed"].as_u64()),
        Some(4)
    );

    let regen_req = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "style": "digest",
        "tone": "plain",
        "section_index": 2
    })
    .to_string();
    let resp_regen = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/section")
                .header("content-type", "application/json")
                .body(Body::from(regen_req))?,
        )
        .await?;
    assert_eq!(resp_regen.status(), StatusCode::OK);
    let raw_regen = String::from_utf8(
        axum::body::to_bytes(resp_regen.into_body(), 2 * 1024 * 1024)
            .await?
            .to_vec(),
    )?;
    let events_regen = parse_sse_events(&raw_regen);
    assert_eq!(
        events_regen
            .iter()
            .find(|(e, _)| e == "done")
            .and_then(|(_, v)| v["sections_completed"].as_u64()),
        Some(1)
    );
    assert!(
        events_regen
            .iter()
            .any(|(e, v)| e == "section_start" && v["id"] == "planetary_placements")
    );

    let calls = captured.lock().await.clone();
    assert_eq!(calls.len(), 5);
    let sys0 = calls[0]["messages"][0]["content"]
        .as_str()
        .unwrap_or_default();
    assert!(sys0.contains("STYLE (Visual Digest)"));
    assert!(sys0.contains("TONE (Plain English)"));
    assert!(sys0.contains("CANONICAL_CHART_JSON"));
    for call in &calls {
        assert_eq!(call["cache_prompt"].as_bool(), Some(true));
        assert_eq!(call["messages"][0]["content"].as_str(), Some(sys0));
    }

    let unknown_req = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "unknown_time": true,
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "style": "deep",
        "tone": "traditional",
        "section_index": 1
    })
    .to_string();
    let resp_unk = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/section")
                .header("content-type", "application/json")
                .body(Body::from(unknown_req))?,
        )
        .await?;
    assert_eq!(resp_unk.status(), StatusCode::OK);
    let _ = axum::body::to_bytes(resp_unk.into_body(), 2 * 1024 * 1024).await?;

    let ask_sel_req = serde_json::json!({
        "engine": "natal",
        "chart_data": { "time": { "unknown_time": false }, "angles": {} },
        "focus_context": {
            "source": "selection",
            "label": "Selected text",
            "excerpt": "Saturn trine Sun builds discipline."
        },
        "question": "Expand on this excerpt."
    })
    .to_string();
    let resp_ask = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/ai/ask")
                .header("content-type", "application/json")
                .body(Body::from(ask_sel_req))?,
        )
        .await?;
    assert_eq!(resp_ask.status(), StatusCode::OK);
    let _ = axum::body::to_bytes(resp_ask.into_body(), 2 * 1024 * 1024).await?;

    let all_calls = captured.lock().await;
    let unk_sys = all_calls[5]["messages"][0]["content"]
        .as_str()
        .unwrap_or_default();
    assert!(unk_sys.contains("UNKNOWN BIRTH TIME GUARD"));
    assert!(unk_sys.contains("±6.5°"));
    let ask_user = all_calls[6]["messages"][1]["content"]
        .as_str()
        .unwrap_or_default();
    assert!(ask_user.contains("[FOCUS CONTEXT (selection): Selected text]"));
    assert!(ask_user.contains("Saturn trine Sun builds discipline."));

    handle.abort();
    Ok(())
}
