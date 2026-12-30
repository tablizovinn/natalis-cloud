// SPDX-License-Identifier: AGPL-3.0-or-later

//! End-to-end Axum HTTP + PostgreSQL 17 integration & latency tests.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use natalis::api::{
    ApiConfig, ApiErrorBody, AppState, HealthResponse, LocationSearchResponse, build_router,
};
use natalis::astrology::NatalChart;
use natalis::astrology::config::ChartPoint;
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::LlmInterpreter;
use natalis::math::ZodiacSign;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;

async fn build_test_app() -> Result<axum::Router, Box<dyn std::error::Error>> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");

    let ephemeris = Arc::new(EphemerisEngine::new(&ephe_dir)?);
    let pool = connect_pool(&database_url).await?;
    run_migrations(&pool).await?;

    let interpreter = LlmInterpreter::new(
        // Point to an unused loopback port so health check verifies offline LLM behavior cleanly.
        "http://127.0.0.1:18089/v1/chat/completions".to_string(),
        "test-model".to_string(),
        reqwest::Client::new(),
        1,
    );

    let state = AppState {
        ephemeris,
        pool,
        interpreter,
    };
    Ok(build_router(state, &ApiConfig::default()))
}

async fn read_body_bytes(
    response: axum::response::Response,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024).await?;
    Ok(bytes.to_vec())
}

fn p95(mut samples_ms: Vec<f64>) -> f64 {
    samples_ms.sort_by(f64::total_cmp);
    if samples_ms.is_empty() {
        return 0.0;
    }
    let idx = ((samples_ms.len() as f64) * 0.95).ceil() as usize;
    samples_ms[idx.saturating_sub(1).min(samples_ms.len() - 1)]
}

#[tokio::test]
async fn health_endpoint_reports_db_ephemeris_llm_and_security_headers()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_test_app().await?;
    let req = Request::builder()
        .uri("/api/v1/health")
        .body(Body::empty())?;

    let resp = app.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);

    // Security headers (Section 7 #4)
    assert_eq!(
        resp.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        resp.headers()
            .get("x-frame-options")
            .and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert_eq!(
        resp.headers()
            .get("referrer-policy")
            .and_then(|v| v.to_str().ok()),
        Some("no-referrer")
    );
    assert!(
        resp.headers()
            .get("content-security-policy")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("default-src 'self'"))
    );
    assert!(
        resp.headers()
            .get("strict-transport-security")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("max-age="))
    );

    let body: HealthResponse = serde_json::from_slice(&read_body_bytes(resp).await?)?;
    assert!(body.database.ok, "DB health failed: {:?}", body.database);
    assert_eq!(body.ephemeris.source, "swiss_ephemeris_se1");
    assert!(!body.llm.ok);
    assert_eq!(body.status, "degraded_llm_offline");
    Ok(())
}

#[tokio::test]
async fn location_search_prefix_diacritics_fuzzy_country_validation_and_p95_latency()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_test_app().await?;

    // 1. Short query (< 2 chars) rejected with 422
    let short_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/locations/search?q=a")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(short_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let err: ApiErrorBody = serde_json::from_slice(&read_body_bytes(short_resp).await?)?;
    assert_eq!(err.code, "query_too_short");

    // 2. Exact prefix prioritized by population: "London" -> London, GB first
    let london_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/locations/search?q=London")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(london_resp.status(), StatusCode::OK);
    let london: LocationSearchResponse =
        serde_json::from_slice(&read_body_bytes(london_resp).await?)?;
    assert!(!london.locations.is_empty());
    assert_eq!(london.locations[0].asciiname, "London");
    assert_eq!(london.locations[0].country_code, "GB");
    assert_eq!(london.locations[0].timezone, "Europe/London");

    // 3. Diacritics-insensitive match: "Zürich" (%C3%BC) -> Zurich, CH
    let zurich_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/locations/search?q=Z%C3%BCrich")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(zurich_resp.status(), StatusCode::OK);
    let zurich: LocationSearchResponse =
        serde_json::from_slice(&read_body_bytes(zurich_resp).await?)?;
    assert!(
        zurich
            .locations
            .iter()
            .any(|c| c.country_code == "CH" && c.timezone == "Europe/Zurich"),
        "expected Zurich, CH in {:?}",
        zurich.locations
    );

    // 4. Country suffix filter: "Paris, US" -> all results in US
    let paris_us_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/locations/search?q=Paris,%20US")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(paris_us_resp.status(), StatusCode::OK);
    let paris_us: LocationSearchResponse =
        serde_json::from_slice(&read_body_bytes(paris_us_resp).await?)?;
    assert!(!paris_us.locations.is_empty());
    assert!(paris_us.locations.iter().all(|c| c.country_code == "US"));

    // 5. Fuzzy typo match (`pg_trgm`): "Kathmndu" -> Kathmandu, NP
    let fuzzy_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/locations/search?q=Kathmndu")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(fuzzy_resp.status(), StatusCode::OK);
    let fuzzy: LocationSearchResponse =
        serde_json::from_slice(&read_body_bytes(fuzzy_resp).await?)?;
    assert!(
        fuzzy
            .locations
            .iter()
            .any(|c| c.asciiname == "Kathmandu" && c.timezone == "Asia/Kathmandu"),
        "expected fuzzy Kathmandu hit, got {:?}",
        fuzzy.locations
    );

    // 6. Latency benchmark: 30 diverse queries (p95 must be < 50 ms per FR-001)
    let queries = [
        "lo",
        "ne",
        "to",
        "pa",
        "sy",
        "mu",
        "be",
        "ka",
        "sa",
        "au",
        "London",
        "New%20York",
        "Tokyo",
        "Paris",
        "Sydney",
        "Mumbai",
        "Berlin",
        "Kathmandu",
        "Sao%20Paulo",
        "Auckland",
        "Singapore",
        "Tromso",
        "Honolulu",
        "Johannesburg",
        "Chicago",
        "Toronto",
        "Manila",
        "Lagos",
        "Cairo",
        "Kathmndu",
    ];
    let mut times_ms = Vec::with_capacity(queries.len());
    for q in queries {
        let t0 = Instant::now();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/locations/search?q={q}"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let p95_ms = p95(times_ms);
    eprintln!(
        "[BENCHMARK LOCATIONS API] 30 autocomplete queries p95 = {p95_ms:.2} ms (FR-001 gate < 50 ms)"
    );
    assert!(
        p95_ms < 50.0,
        "location autocomplete p95 latency {p95_ms:.2} ms exceeded 50 ms gate"
    );
    Ok(())
}

#[tokio::test]
async fn natal_chart_endpoint_accuracy_validation_edge_cases_and_p95_latency()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_test_app().await?;

    // 1. Valid J2000 London request
    let j2000_body = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 51.5074,
        "longitude": -0.1278
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(j2000_body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let chart: NatalChart = serde_json::from_slice(&read_body_bytes(resp).await?)?;
    let sun = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Sun)
        .ok_or("missing Sun")?;
    assert_eq!(sun.zodiac.sign, ZodiacSign::Capricorn);
    assert_eq!(sun.house, Some(10));

    // 2. Unknown birth time mode (FR-005)
    let unknown_body = serde_json::json!({
        "date": "1990-05-20",
        "unknown_time": true,
        "timezone": "Asia/Kathmandu",
        "latitude": 27.7172,
        "longitude": 85.3240
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(unknown_body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let unknown_chart: NatalChart = serde_json::from_slice(&read_body_bytes(resp).await?)?;
    assert!(unknown_chart.time.unknown_time);
    assert!(unknown_chart.houses.is_none());
    assert!(unknown_chart.angles.is_none());

    // 3. Ambiguous DST fall-back fold without disambiguation -> 422 structured prompt
    let fold_body = serde_json::json!({
        "date": "2021-11-07",
        "time": "01:30:00",
        "timezone": "America/New_York",
        "latitude": 40.7128,
        "longitude": -74.0060
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(fold_body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let fold_err: ApiErrorBody = serde_json::from_slice(&read_body_bytes(resp).await?)?;
    assert_eq!(fold_err.code, "ambiguous_local_time");
    assert!(fold_err.details.is_some());

    // 4. Non-existent DST spring-forward gap -> 422 structured error
    let gap_body = serde_json::json!({
        "date": "2021-03-14",
        "time": "02:30:00",
        "timezone": "America/New_York",
        "latitude": 40.7128,
        "longitude": -74.0060
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(gap_body.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let gap_err: ApiErrorBody = serde_json::from_slice(&read_body_bytes(resp).await?)?;
    assert_eq!(gap_err.code, "non_existent_local_time");

    // 5. Invalid manual coordinates -> 422 (FR-001)
    let bad_coord = serde_json::json!({
        "date": "2000-01-01",
        "time": "12:00:00",
        "timezone": "Europe/London",
        "latitude": 95.0,
        "longitude": -0.1278
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/natal")
                .header("content-type", "application/json")
                .body(Body::from(bad_coord.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let coord_err: ApiErrorBody = serde_json::from_slice(&read_body_bytes(resp).await?)?;
    assert_eq!(coord_err.code, "invalid_coordinates");

    // 6. Latency benchmark: 30 full HTTP POST /api/v1/charts/natal requests (p95 < 50 ms)
    let payload_str = j2000_body.to_string();
    let mut times_ms = Vec::with_capacity(30);
    for _ in 0..30 {
        let t0 = Instant::now();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/natal")
                    .header("content-type", "application/json")
                    .body(Body::from(payload_str.clone()))?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let p95_ms = p95(times_ms);
    eprintln!(
        "[BENCHMARK NATAL API] 30 HTTP POST /charts/natal p95 = {p95_ms:.2} ms (NFR gate < 50 ms)"
    );
    assert!(
        p95_ms < 50.0,
        "natal chart API p95 latency {p95_ms:.2} ms exceeded 50 ms gate"
    );
    Ok(())
}

#[tokio::test]
async fn rate_limiter_returns_http_429_with_retry_after_when_exceeded()
-> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");

    let state = AppState {
        ephemeris: Arc::new(EphemerisEngine::new(&ephe_dir)?),
        pool: connect_pool(&database_url).await?,
        interpreter: LlmInterpreter::new(
            "http://127.0.0.1:18089/v1/chat/completions".to_string(),
            "test-model".to_string(),
            reqwest::Client::new(),
            1,
        ),
    };
    let app = build_router(
        state,
        &ApiConfig {
            api_rate_burst: 2,
            api_rate_per_sec: 0.1,
            ..Default::default()
        },
    );

    for _ in 0..2 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/locations/search?q=London")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let throttled = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/locations/search?q=London")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(throttled.headers().contains_key("retry-after"));
    let err: ApiErrorBody = serde_json::from_slice(&read_body_bytes(throttled).await?)?;
    assert_eq!(err.code, "rate_limited");
    Ok(())
}
