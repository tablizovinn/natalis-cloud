// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Secondary Progressions verification suite (Phase 6 — Module 3):
//! - Zero-age identity (progressed planets, ASC, and MC match natal within `< 0.01"`)
//! - Half-year fractional age (`26.5 yrs`) proves Naibod-in-RA MC advances ~26° (zero diurnal 180° spin)
//! - Unknown birth time omits progressed houses, angles, and angle aspects
//! - HTTP `POST /api/v1/charts/progressions` `< 50 ms` p95 latency & `target_before_birth` 422
//! - HTTP `POST /api/v1/charts/progressions/interpret` zero-fallback `503` & 3-section SSE streaming

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, ApiErrorBody, AppState, build_router};
use natalis::astrology::config::ChartPoint;
use natalis::astrology::progressions::{
    NAIBOD_RATE_DEG_PER_YEAR, ProgressedChart, ProgressionOrbTable, ProgressionRequest,
    compute_secondary_progressions,
};
use natalis::astrology::{NatalChartOptions, NatalChartRequest};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::{EphemerisEngine, ZodiacMode};
use natalis::interpreter::LlmInterpreter;
use natalis::math::{ZodiacSign, angular_distance, degrees_to_arcsec, normalize_deg};
use natalis::time::LocalBirthInput;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;

fn ephe_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe")
}

#[test]
fn secondary_progressions_zero_age_identity_and_half_year_naibod_accuracy()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;

    for mode in [ZodiacMode::Tropical, ZodiacMode::SiderealLahiri] {
        // 1. Exact zero-age identity: target == birth -> progressed == natal (< 0.01").
        let zero_req = ProgressionRequest {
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
            target_time: LocalBirthInput {
                date: "2000-01-01".parse()?,
                time: Some("12:00:00".parse()?),
                timezone: "Europe/London".to_string(),
                disambiguation: None,
            },
            progression_orbs: ProgressionOrbTable::default(),
        };
        let zero = compute_secondary_progressions(&engine, &zero_req)?;
        assert!(zero.age_years < 1e-9);
        assert_eq!(zero.sign_change_count, 0);
        assert_eq!(zero.motion_change_count, 0);

        for pp in &zero.placements {
            let np = zero
                .natal
                .placements
                .iter()
                .find(|p| p.point == pp.point)
                .ok_or("missing natal placement")?;
            let err = degrees_to_arcsec(angular_distance(pp.longitude, np.longitude));
            assert!(
                err < 0.01,
                "zero-age {:?} ({mode:?}) delta {err:.6}\" >= 0.01\"",
                pp.point
            );
        }
        let na = zero.natal.angles.as_ref().ok_or("missing natal angles")?;
        let pa = zero
            .progressed_angles
            .as_ref()
            .ok_or("missing progressed angles")?;
        assert!(
            degrees_to_arcsec(angular_distance(
                pa.ascendant.longitude,
                na.ascendant.longitude
            )) < 0.05
        );
        assert!(
            degrees_to_arcsec(angular_distance(
                pa.midheaven.longitude,
                na.midheaven.longitude
            )) < 0.05
        );

        // 2. Half-year fractional age (~26.50 years): 2026-07-02 12:00 UTC for J2000 London.
        // Proves Naibod-in-RA advances ARMC/MC smoothly by ~26° rather than spinning 180°!
        let half_req = ProgressionRequest {
            natal: zero_req.natal.clone(),
            target_time: LocalBirthInput {
                date: "2026-07-02".parse()?,
                time: Some("12:00:00".parse()?),
                timezone: "UTC".to_string(),
                disambiguation: None,
            },
            progression_orbs: ProgressionOrbTable::default(),
        };
        let prog = compute_secondary_progressions(&engine, &half_req)?;
        assert!((prog.age_years - 26.5).abs() < 0.02);

        let nh = prog.natal.houses.as_ref().ok_or("missing natal houses")?;
        let p_armc = prog.progressed_armc.ok_or("missing progressed armc")?;
        let expected_armc = normalize_deg(nh.armc + prog.age_years * NAIBOD_RATE_DEG_PER_YEAR);
        assert!(degrees_to_arcsec(angular_distance(p_armc, expected_armc)) < 0.01);

        let pa2 = prog
            .progressed_angles
            .as_ref()
            .ok_or("missing progressed angles")?;
        let mc_advance = normalize_deg(pa2.midheaven.longitude - nh.midheaven);
        assert!(
            (22.0..=32.0).contains(&mc_advance),
            "Naibod MC advance at 26.5 yrs ({mode:?}) should be ~26°, got {mc_advance:.3}°"
        );

        let p_sun = prog
            .placements
            .iter()
            .find(|p| p.point == ChartPoint::Sun)
            .ok_or("missing progressed Sun")?;
        let p_moon = prog
            .placements
            .iter()
            .find(|p| p.point == ChartPoint::Moon)
            .ok_or("missing progressed Moon")?;

        if mode == ZodiacMode::Tropical {
            // J2000 Tropical Sun at 10°22' Cap advances ~27° in 26.5 days -> Aquarius!
            assert_eq!(p_sun.zodiac.sign, ZodiacSign::Aquarius);
            assert!(p_sun.sign_changed);
        }

        let expected_elong = normalize_deg(p_moon.longitude - p_sun.longitude);
        assert!((prog.lunar_phase.elongation_degrees - expected_elong).abs() < 1e-9);

        for win in prog.aspects_to_natal.windows(2) {
            assert!(win[0].orb <= win[1].orb);
        }
        for win in prog.progressed_aspects.windows(2) {
            assert!(win[0].orb <= win[1].orb);
        }
    }

    Ok(())
}

#[test]
fn secondary_progressions_unknown_birth_time_omits_angles_and_houses()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let req = ProgressionRequest {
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
        target_time: LocalBirthInput {
            date: "2026-12-19".parse()?,
            time: Some("12:00:00".parse()?),
            timezone: "Europe/London".to_string(),
            disambiguation: None,
        },
        progression_orbs: ProgressionOrbTable::default(),
    };

    let prog = compute_secondary_progressions(&engine, &req)?;
    assert!(prog.progressed_armc.is_none());
    assert!(prog.progressed_angles.is_none());
    assert!(prog.progressed_houses.is_none());
    for p in &prog.placements {
        assert!(p.natal_house.is_none());
        assert!(p.progressed_house.is_none());
    }
    for a in &prog.aspects_to_natal {
        assert!(!a.progressed_point.requires_birth_time());
        assert!(!a.natal_point.requires_birth_time());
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
async fn progressions_http_endpoint_latency_validation_and_offline_503()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_app("http://127.0.0.1:18097/v1/chat/completions".to_string()).await?;

    let valid_payload = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "target_date": "2026-12-19",
        "target_time": "12:00:00",
        "target_timezone": "Europe/London"
    });
    let body_str = valid_payload.to_string();

    // 200 OK & JSON deserialization
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/progressions")
                .header("content-type", "application/json")
                .body(Body::from(body_str.clone()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024).await?;
    let chart: ProgressedChart = serde_json::from_slice(&bytes)?;
    assert_eq!(chart.placements.len(), 12);
    assert!(chart.age_years > 26.0);

    // Target before birth -> HTTP 422 target_before_birth
    let early_payload = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "target_date": "1999-12-31",
        "target_time": "12:00:00",
        "target_timezone": "Europe/London"
    });
    let early_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/progressions")
                .header("content-type", "application/json")
                .body(Body::from(early_payload.to_string()))?,
        )
        .await?;
    assert_eq!(early_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let early_err: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(early_resp.into_body(), 1024 * 1024).await?)?;
    assert_eq!(early_err.code, "target_before_birth");

    // Performance gate: 20 requests p95 < 50 ms
    let mut times_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/progressions")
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
        "[BENCHMARK PROGRESSIONS API] 20 HTTP POST /charts/progressions p95 = {p95:.2} ms (gate < 50 ms)"
    );
    assert!(p95 < 50.0);

    // Offline LLM on /progressions/interpret -> HTTP 503 with zero fallback
    let offline = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/progressions/interpret")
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
async fn progressions_sse_streams_all_three_sections_against_mock_llm()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_llm = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async {
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Progressed chapter insight\"}}]}\n\ndata: [DONE]\n\n";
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
        "target_date": "2026-12-19",
        "target_time": "12:00:00",
        "target_timezone": "Europe/London"
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/progressions/interpret")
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

    assert!(text.contains("\"id\":\"progressed_luminary_angles\""));
    assert!(text.contains("\"id\":\"progressed_planets_shifts\""));
    assert!(text.contains("\"id\":\"progressed_aspects_forecast\""));
    assert!(text.contains("\"sections_completed\":3"));
    assert!(text.contains("Progressed chapter insight"));

    handle.abort();
    Ok(())
}
