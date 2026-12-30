// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic synastry verification suite (Phase 6 — Module 2):
//! - Oracle accuracy (`<= 2.0"` vs official C `swetest` for both Partner A & Partner B)
//! - Mutual house overlays, aspect sorting, double-whammy & summary invariant checks
//! - Unknown birth time asymmetry (omits only the unknown partner's houses & angles)
//! - HTTP `POST /api/v1/charts/synastry` validation & `< 50 ms` p95 latency
//! - HTTP `POST /api/v1/charts/synastry/interpret` zero-fallback `503` & 4-section SSE streaming

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, ApiErrorBody, AppState, build_router};
use natalis::astrology::config::{AspectNature, ChartPoint};
use natalis::astrology::synastry::{
    SynastryChart, SynastryOrbTable, SynastryRequest, compute_synastry,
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
fn synastry_charts_match_c_oracle_and_compute_mutual_overlays_and_summary()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/benchmark_charts.json"),
    )?;
    let suite: BenchmarkSuite = serde_json::from_str(&raw)?;
    let c01 = suite
        .charts
        .iter()
        .find(|c| c.id == "C01-london-j2000")
        .ok_or("missing C01 fixture")?;
    let c21 = suite
        .charts
        .iter()
        .find(|c| c.id == "C21-newdelhi-1962-stellium")
        .ok_or("missing C21 fixture")?;

    let engine = EphemerisEngine::new(ephe_dir())?;

    for (mode, oracle_a, oracle_b) in [
        (
            ZodiacMode::Tropical,
            &c01.oracle.tropical,
            &c21.oracle.tropical,
        ),
        (
            ZodiacMode::SiderealLahiri,
            &c01.oracle.sidereal_lahiri,
            &c21.oracle.sidereal_lahiri,
        ),
    ] {
        // Deliberately pass a mismatched zodiac_mode for person_b to verify alignment to person_a.
        let mismatched_b = match mode {
            ZodiacMode::Tropical => ZodiacMode::SiderealLahiri,
            ZodiacMode::SiderealLahiri => ZodiacMode::Tropical,
        };
        let req = SynastryRequest {
            label_a: "London J2000".to_string(),
            label_b: "New Delhi 1962".to_string(),
            person_a: NatalChartRequest {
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
            person_b: NatalChartRequest {
                birth: LocalBirthInput {
                    date: "1962-02-05".parse()?,
                    time: Some("05:30:00".parse()?),
                    timezone: "Asia/Kolkata".to_string(),
                    disambiguation: None,
                },
                latitude: 28.6139,
                longitude: 77.2090,
                options: NatalChartOptions {
                    zodiac_mode: mismatched_b,
                    ..Default::default()
                },
            },
            synastry_orbs: SynastryOrbTable::default(),
        };

        let syn = compute_synastry(&engine, &req)?;
        assert_eq!(syn.chart_a.meta.zodiac_mode, mode);
        assert_eq!(syn.chart_b.meta.zodiac_mode, mode);
        assert_eq!(syn.label_a, "London J2000");
        assert_eq!(syn.label_b, "New Delhi 1962");

        for (placements, oracle_set, who) in [
            (&syn.chart_a.placements, oracle_a, "A"),
            (&syn.chart_b.placements, oracle_b, "B"),
        ] {
            for p in placements {
                if let Some(key) = oracle_key(p.point) {
                    let expected = oracle_set.bodies.get(key).ok_or("missing oracle body")?;
                    let err_arcsec =
                        degrees_to_arcsec(angular_distance(p.longitude, expected.longitude));
                    assert!(
                        err_arcsec <= 2.0,
                        "synastry partner {who} {:?} ({mode:?}) delta {err_arcsec:.4}\" exceeds 2.0\"",
                        p.point
                    );
                }
            }
        }

        let b_in_a = syn
            .b_in_a_houses
            .as_ref()
            .ok_or("expected b_in_a_houses for known birth time")?;
        let a_in_b = syn
            .a_in_b_houses
            .as_ref()
            .ok_or("expected a_in_b_houses for known birth time")?;
        assert_eq!(b_in_a.len(), syn.chart_b.placements.len());
        assert_eq!(a_in_b.len(), syn.chart_a.placements.len());
        for ov in b_in_a.iter().chain(a_in_b.iter()) {
            assert!((1..=12).contains(&ov.house));
        }

        // Aspects strictly sorted by ascending orb and summary matches exact counts.
        assert!(!syn.aspects.is_empty());
        for win in syn.aspects.windows(2) {
            assert!(win[0].orb <= win[1].orb);
        }
        assert_eq!(syn.summary.total_aspects, syn.aspects.len());
        assert_eq!(
            syn.summary.tight_contacts,
            syn.aspects.iter().filter(|a| a.is_tight).count()
        );
        assert_eq!(
            syn.summary.conjunction_count,
            syn.aspects
                .iter()
                .filter(|a| a.nature == AspectNature::MajorNeutral)
                .count()
        );
        assert_eq!(
            syn.summary.harmonious_count,
            syn.aspects
                .iter()
                .filter(|a| a.nature == AspectNature::Harmonious)
                .count()
        );
        assert_eq!(
            syn.summary.challenging_count,
            syn.aspects
                .iter()
                .filter(|a| a.nature == AspectNature::Challenging)
                .count()
        );
        assert_eq!(syn.summary.double_whammy_count, syn.double_whammies.len());
    }

    Ok(())
}

#[test]
fn synastry_unknown_birth_time_omits_only_unknown_partners_houses()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let req = SynastryRequest {
        label_a: "".to_string(),
        label_b: "".to_string(),
        person_a: NatalChartRequest {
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
        person_b: NatalChartRequest {
            birth: LocalBirthInput {
                date: "1962-02-05".parse()?,
                time: Some("05:30:00".parse()?),
                timezone: "Asia/Kolkata".to_string(),
                disambiguation: None,
            },
            latitude: 28.6139,
            longitude: 77.2090,
            options: NatalChartOptions::default(),
        },
        synastry_orbs: SynastryOrbTable::default(),
    };

    let syn = compute_synastry(&engine, &req)?;
    assert_eq!(syn.label_a, "Person A");
    assert_eq!(syn.label_b, "Person B");
    assert!(syn.b_in_a_houses.is_none());
    assert!(syn.a_in_b_houses.is_some());
    for asp in &syn.aspects {
        assert!(!asp.point_a.requires_birth_time());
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
async fn synastry_http_endpoint_latency_validation_and_offline_503()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_app("http://127.0.0.1:18096/v1/chat/completions".to_string()).await?;

    let valid_payload = serde_json::json!({
        "label_a": "London J2000",
        "label_b": "New Delhi 1962",
        "person_a": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "person_b": {
            "date": "1962-02-05",
            "time": "05:30:00",
            "timezone": "Asia/Kolkata",
            "latitude": 28.6139,
            "longitude": 77.2090
        }
    });
    let body_str = valid_payload.to_string();

    // Verify 200 OK & JSON deserialization
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/synastry")
                .header("content-type", "application/json")
                .body(Body::from(body_str.clone()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024).await?;
    let syn: SynastryChart = serde_json::from_slice(&bytes)?;
    assert_eq!(syn.label_a, "London J2000");
    assert_eq!(syn.label_b, "New Delhi 1962");
    assert!(syn.summary.total_aspects > 0);

    // Invalid partner latitude -> HTTP 422
    let invalid_payload = serde_json::json!({
        "person_a": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "person_b": {
            "date": "1962-02-05",
            "time": "05:30:00",
            "timezone": "Asia/Kolkata",
            "latitude": 120.0,
            "longitude": 77.2090
        }
    });
    let invalid_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/synastry")
                .header("content-type", "application/json")
                .body(Body::from(invalid_payload.to_string()))?,
        )
        .await?;
    assert_eq!(invalid_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Performance gate: 20 requests p95 < 50 ms
    let mut times_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/synastry")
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
        "[BENCHMARK SYNASTRY API] 20 HTTP POST /charts/synastry p95 = {p95:.2} ms (gate < 50 ms)"
    );
    assert!(p95 < 50.0);

    // Offline LLM on /synastry/interpret -> HTTP 503 with zero fallback
    let offline = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/synastry/interpret")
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
async fn synastry_sse_streams_all_four_sections_against_mock_llm()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_llm = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async {
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Unfiltered synastry insight\"}}]}\n\ndata: [DONE]\n\n";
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
        "label_a": "London J2000",
        "label_b": "New Delhi 1962",
        "person_a": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "person_b": {
            "date": "1962-02-05",
            "time": "05:30:00",
            "timezone": "Asia/Kolkata",
            "latitude": 28.6139,
            "longitude": 77.2090
        }
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/synastry/interpret")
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

    assert!(text.contains("\"id\":\"core_chemistry\""));
    assert!(text.contains("\"id\":\"house_overlays\""));
    assert!(text.contains("\"id\":\"friction_karmic\""));
    assert!(text.contains("\"id\":\"synastry_synthesis\""));
    assert!(text.contains("\"sections_completed\":4"));
    assert!(text.contains("Unfiltered synastry insight"));

    handle.abort();
    Ok(())
}
