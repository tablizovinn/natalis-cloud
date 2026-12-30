// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic transits verification suite (Phase 6 — Module 1):
//! - Oracle accuracy (`<= 2.0"` vs official C `swetest` for all 12 transiting bodies)
//! - Unknown natal birth time omission of transited natal houses & angle transits
//! - HTTP `POST /api/v1/charts/transits` validation & `< 50 ms` p95 latency
//! - HTTP `POST /api/v1/charts/transits/interpret` zero-fallback `503` & 3-section SSE streaming

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, ApiErrorBody, AppState, build_router};
use natalis::astrology::config::ChartPoint;
use natalis::astrology::transits::{
    TransitChart, TransitChartRequest, TransitOrbTable, compute_transit_chart,
};
use natalis::astrology::{NatalChartOptions, NatalChartRequest};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::{EphemerisEngine, ZodiacMode};
use natalis::interpreter::LlmInterpreter;
use natalis::math::{angular_distance, degrees_to_arcsec};
use natalis::time::LocalBirthInput;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;

#[derive(Debug, Deserialize)]
struct BenchmarkSuite {
    charts: Vec<BenchmarkChart>,
}

#[derive(Debug, Deserialize)]
struct BenchmarkChart {
    id: String,
    oracle: OracleData,
}

#[derive(Debug, Deserialize)]
struct OracleData {
    tropical: OracleSet,
    sidereal_lahiri: OracleSet,
}

#[derive(Debug, Deserialize)]
struct OracleSet {
    bodies: BTreeMap<String, OracleBody>,
}

#[derive(Debug, Deserialize)]
struct OracleBody {
    longitude: f64,
}

fn ephe_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe")
}

fn oracle_key(p: ChartPoint) -> Option<&'static str> {
    match p {
        ChartPoint::Sun => Some("sun"),
        ChartPoint::Moon => Some("moon"),
        ChartPoint::Mercury => Some("mercury"),
        ChartPoint::Venus => Some("venus"),
        ChartPoint::Mars => Some("mars"),
        ChartPoint::Jupiter => Some("jupiter"),
        ChartPoint::Saturn => Some("saturn"),
        ChartPoint::Uranus => Some("uranus"),
        ChartPoint::Neptune => Some("neptune"),
        ChartPoint::Pluto => Some("pluto"),
        ChartPoint::NorthNode => Some("true_node"),
        ChartPoint::Chiron => Some("chiron"),
        _ => None,
    }
}

#[test]
fn transit_positions_match_c_oracle_within_2_arcseconds_tropical_and_sidereal()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/benchmark_charts.json"),
    )?;
    let suite: BenchmarkSuite = serde_json::from_str(&raw)?;
    let c22 = suite
        .charts
        .iter()
        .find(|c| c.id == "C22-johannesburg-2026")
        .ok_or("missing C22 fixture")?;

    let engine = EphemerisEngine::new(ephe_dir())?;

    for (mode, oracle_set) in [
        (ZodiacMode::Tropical, &c22.oracle.tropical),
        (ZodiacMode::SiderealLahiri, &c22.oracle.sidereal_lahiri),
    ] {
        let req = TransitChartRequest {
            natal: NatalChartRequest {
                birth: LocalBirthInput {
                    date: "2000-01-01".parse()?,
                    time: Some("12:00:00".parse()?),
                    timezone: "Europe/London".to_string(),
                    disambiguation: None,
                },
                latitude: 51.5074,
                longitude: -0.1278,
                options: NatalChartOptions {
                    zodiac_mode: mode,
                    ..Default::default()
                },
            },
            transit_time: LocalBirthInput {
                date: "2026-03-01".parse()?,
                time: Some("08:00:00".parse()?),
                timezone: "Africa/Johannesburg".to_string(),
                disambiguation: None,
            },
            transit_orbs: TransitOrbTable::default(),
        };

        let chart = compute_transit_chart(&engine, &req)?;
        assert_eq!(chart.transit_placements.len(), 12);

        for tp in &chart.transit_placements {
            let h = tp
                .natal_house
                .ok_or("expected natal house for known birth time")?;
            assert!((1..=12).contains(&h));

            let key = oracle_key(tp.point).ok_or("unexpected transit body")?;
            let expected = oracle_set.bodies.get(key).ok_or("missing oracle body")?;
            let err_arcsec = degrees_to_arcsec(angular_distance(tp.longitude, expected.longitude));
            assert!(
                err_arcsec <= 2.0,
                "transit {:?} ({mode:?}) delta {err_arcsec:.4}\" exceeds 2.0\"",
                tp.point
            );
        }

        for win in chart.aspects.windows(2) {
            assert!(win[0].orb <= win[1].orb);
        }
        assert_eq!(
            chart.peak_aspect_count,
            chart.aspects.iter().filter(|a| a.is_peak_intensity).count()
        );
    }

    Ok(())
}

#[test]
fn unknown_natal_birth_time_omits_transited_houses_and_angle_aspects()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let req = TransitChartRequest {
        natal: NatalChartRequest {
            birth: LocalBirthInput {
                date: "2000-01-01".parse()?,
                time: None,
                timezone: "Europe/London".to_string(),
                disambiguation: None,
            },
            latitude: 51.5074,
            longitude: -0.1278,
            options: NatalChartOptions::default(),
        },
        transit_time: LocalBirthInput {
            date: "2026-03-01".parse()?,
            time: Some("08:00:00".parse()?),
            timezone: "Africa/Johannesburg".to_string(),
            disambiguation: None,
        },
        transit_orbs: TransitOrbTable::default(),
    };

    let chart = compute_transit_chart(&engine, &req)?;
    assert!(chart.natal.time.unknown_time);
    for tp in &chart.transit_placements {
        assert!(tp.natal_house.is_none());
    }
    for asp in &chart.aspects {
        assert!(!asp.natal_point.requires_birth_time());
    }
    Ok(())
}

async fn build_app(llm_url: String) -> Result<Router, Box<dyn std::error::Error>> {
    let _ = dotenvy::from_path(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".env"));
    let database_url = std::env::var("DATABASE_URL")?;
    let ephemeris = Arc::new(EphemerisEngine::new(ephe_dir())?);
    let pool = connect_pool(&database_url).await?;
    run_migrations(&pool).await?;

    let state = AppState {
        ephemeris,
        pool,
        interpreter: LlmInterpreter::new(
            llm_url,
            "test-model".to_string(),
            reqwest::Client::new(),
            1,
        ),
    };
    Ok(build_router(state, &ApiConfig::default()))
}

#[tokio::test]
async fn transits_http_endpoint_latency_validation_and_offline_503()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_app("http://127.0.0.1:18095/v1/chat/completions".to_string()).await?;

    let valid_payload = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "transit_date": "2026-12-19",
        "transit_time": "12:00:00",
        "transit_timezone": "Europe/London"
    });
    let body_str = valid_payload.to_string();

    // Verify 200 OK & JSON deserialization
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/transits")
                .header("content-type", "application/json")
                .body(Body::from(body_str.clone()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024).await?;
    let chart: TransitChart = serde_json::from_slice(&bytes)?;
    assert_eq!(chart.transit_placements.len(), 12);

    // Performance gate: 20 requests p95 < 50 ms
    let mut times_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/transits")
                    .header("content-type", "application/json")
                    .body(Body::from(body_str.clone()))?,
            )
            .await?;
        assert_eq!(r.status(), StatusCode::OK);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times_ms.sort_by(f64::total_cmp);
    let p95 = times_ms[18];
    eprintln!(
        "[BENCHMARK TRANSITS API] 20 HTTP POST /charts/transits p95 = {p95:.2} ms (gate < 50 ms)"
    );
    assert!(p95 < 50.0);

    // Offline LLM on /transits/interpret -> HTTP 503 with zero fallback
    let offline = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/transits/interpret")
                .header("content-type", "application/json")
                .body(Body::from(body_str))?,
        )
        .await?;
    assert_eq!(offline.status(), StatusCode::SERVICE_UNAVAILABLE);
    let err_bytes = axum::body::to_bytes(offline.into_body(), 1024 * 1024).await?;
    let err: ApiErrorBody = serde_json::from_slice(&err_bytes)?;
    assert_eq!(err.code, "llm_unavailable");
    Ok(())
}

#[tokio::test]
async fn transits_sse_streams_all_three_sections_against_mock_llm()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_llm = Router::new()
        .route("/health", get(|| async { Json(serde_json::json!({"status": "ok"})) }))
        .route(
            "/v1/chat/completions",
            post(|| async {
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Active transit insight\"}}]}\n\ndata: [DONE]\n\n";
                (StatusCode::OK, [("content-type", "text/event-stream")], body).into_response()
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_llm).await;
    });

    let app = build_app(format!("http://{addr}/v1/chat/completions")).await?;
    let payload = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "transit_date": "2026-12-19",
        "transit_time": "12:00:00",
        "transit_timezone": "Europe/London"
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/transits/interpret")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let text = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
            .await?
            .to_vec(),
    )?;

    assert!(text.contains("\"id\":\"outer_transits\""));
    assert!(text.contains("\"id\":\"personal_transits\""));
    assert!(text.contains("\"id\":\"transit_synthesis\""));
    assert!(text.contains("\"sections_completed\":3"));
    assert!(text.contains("Active transit insight"));

    handle.abort();
    Ok(())
}
