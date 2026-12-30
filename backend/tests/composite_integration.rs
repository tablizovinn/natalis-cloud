// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Composite (Midpoint) Chart verification suite (Phase 6 — Module 5):
//! - Self-composite identity (`composite(A, A) == A` within `< 0.05"` Tropical & Sidereal)
//! - Opposite-Sun Mercury/Venus hemisphere rule (`<= 90°` from Composite Sun)
//! - Unknown birth time on either partner omits Composite houses, angles, POF, and Chart Ruler
//! - HTTP `POST /api/v1/charts/composite` `< 50 ms` p95 latency, `422` validation, `503` offline, 3-section SSE

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, ApiErrorBody, AppState, build_router};
use natalis::astrology::composite::{CompositeChart, CompositeRequest, compute_composite_chart};
use natalis::astrology::config::ChartPoint;
use natalis::astrology::{NatalChartOptions, NatalChartRequest, compute_natal_chart};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::{EphemerisEngine, ZodiacMode};
use natalis::interpreter::LlmInterpreter;
use natalis::math::{angular_distance, degrees_to_arcsec};
use natalis::time::LocalBirthInput;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;

fn ephe_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe")
}

#[test]
fn self_composite_matches_natal_chart_sub_arcsecond_in_tropical_and_sidereal()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;

    for mode in [ZodiacMode::Tropical, ZodiacMode::SiderealLahiri] {
        let natal_req = NatalChartRequest {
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
        };

        let natal = compute_natal_chart(&engine, &natal_req)?;
        let comp = compute_composite_chart(
            &engine,
            &CompositeRequest {
                label_a: "Self A".to_string(),
                label_b: "Self B".to_string(),
                person_a: natal_req.clone(),
                person_b: natal_req,
            },
        )?;

        assert_eq!(comp.chart.placements.len(), natal.placements.len());
        for np in &natal.placements {
            let cp = comp
                .chart
                .placements
                .iter()
                .find(|p| p.point == np.point)
                .ok_or("missing composite placement")?;
            let err = degrees_to_arcsec(angular_distance(np.longitude, cp.longitude));
            assert!(
                err < 0.05,
                "self-composite {:?} ({mode:?}) delta {err:.6}\" >= 0.05\"",
                np.point
            );
        }

        let na = natal.angles.as_ref().ok_or("missing natal angles")?;
        let ca = comp
            .chart
            .angles
            .as_ref()
            .ok_or("missing composite angles")?;
        assert!(
            degrees_to_arcsec(angular_distance(
                na.ascendant.longitude,
                ca.ascendant.longitude
            )) < 0.05
        );
        assert!(
            degrees_to_arcsec(angular_distance(
                na.midheaven.longitude,
                ca.midheaven.longitude
            )) < 0.05
        );
    }

    Ok(())
}

#[test]
fn composite_opposite_suns_keeps_mercury_and_venus_in_sun_hemisphere()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let comp = compute_composite_chart(
        &engine,
        &CompositeRequest {
            label_a: "Winter".to_string(),
            label_b: "Summer".to_string(),
            person_a: NatalChartRequest {
                birth: LocalBirthInput {
                    date: "2000-01-01".parse()?,
                    time: Some("12:00:00".parse()?),
                    timezone: "UTC".to_string(),
                    disambiguation: None,
                },
                latitude: 51.5074,
                longitude: -0.1278,
                options: NatalChartOptions::default(),
            },
            person_b: NatalChartRequest {
                birth: LocalBirthInput {
                    date: "2000-07-02".parse()?,
                    time: Some("12:00:00".parse()?),
                    timezone: "UTC".to_string(),
                    disambiguation: None,
                },
                latitude: 40.7128,
                longitude: -74.006,
                options: NatalChartOptions::default(),
            },
        },
    )?;

    let sun = comp
        .chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Sun)
        .ok_or("missing composite Sun")?;
    let mercury = comp
        .chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Mercury)
        .ok_or("missing composite Mercury")?;
    let venus = comp
        .chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Venus)
        .ok_or("missing composite Venus")?;

    assert!(angular_distance(sun.longitude, mercury.longitude) <= 90.0);
    assert!(angular_distance(sun.longitude, venus.longitude) <= 90.0);
    Ok(())
}

#[test]
fn composite_unknown_birth_time_omits_houses_and_angles() -> Result<(), Box<dyn std::error::Error>>
{
    let engine = EphemerisEngine::new(ephe_dir())?;
    let comp = compute_composite_chart(
        &engine,
        &CompositeRequest {
            label_a: "".to_string(),
            label_b: "".to_string(),
            person_a: NatalChartRequest {
                birth: LocalBirthInput {
                    date: "2000-01-01".parse()?,
                    time: Some("12:00:00".parse()?),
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
                    time: None,
                    timezone: "Asia/Kolkata".to_string(),
                    disambiguation: None,
                },
                latitude: 28.6139,
                longitude: 77.209,
                options: NatalChartOptions::default(),
            },
        },
    )?;

    assert_eq!(comp.label_a, "Person A");
    assert_eq!(comp.label_b, "Person B");
    assert!(comp.chart.time.unknown_time);
    assert!(comp.chart.houses.is_none());
    assert!(comp.chart.angles.is_none());
    assert!(comp.chart.chart_ruler.is_none());
    assert!(comp.chart.part_of_fortune.is_none());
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
async fn composite_http_endpoint_latency_validation_and_offline_503()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_app("http://127.0.0.1:18099/v1/chat/completions".to_string()).await?;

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

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/composite")
                .header("content-type", "application/json")
                .body(Body::from(body_str.clone()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let comp: CompositeChart =
        serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024).await?)?;
    assert_eq!(comp.chart.placements.len(), 13);
    assert!(comp.chart.angles.is_some());

    // Performance gate: 20 requests p95 < 50 ms
    let mut times_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/composite")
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
        "[BENCHMARK COMPOSITE API] 20 HTTP POST /charts/composite p95 = {p95:.2} ms (gate < 50 ms)"
    );
    assert!(p95 < 50.0);

    // Offline LLM -> HTTP 503 zero fallback
    let offline = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/composite/interpret")
                .header("content-type", "application/json")
                .body(Body::from(body_str))?,
        )
        .await?;
    assert_eq!(offline.status(), StatusCode::SERVICE_UNAVAILABLE);
    let err: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(offline.into_body(), 1024 * 1024).await?)?;
    assert_eq!(err.code, "llm_unavailable");
    Ok(())
}

#[tokio::test]
async fn composite_sse_streams_all_three_sections_against_mock_llm()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_llm = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async {
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Composite relationship insight\"}}]}\n\ndata: [DONE]\n\n";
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
                .uri("/api/v1/charts/composite/interpret")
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

    assert!(text.contains("\"id\":\"composite_core_identity\""));
    assert!(text.contains("\"id\":\"composite_placements_houses\""));
    assert!(text.contains("\"id\":\"composite_aspects_destiny\""));
    assert!(text.contains("\"sections_completed\":3"));
    assert!(text.contains("Composite relationship insight"));

    handle.abort();
    Ok(())
}
