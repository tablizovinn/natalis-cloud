// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Solar Return verification suite (Phase 6 — Module 4):
//! - Sub-milliarcsecond Newton-Raphson root convergence (`< 0.001"`) + ±1s sign-change bracket proof
//! - Both Tropical and Sidereal Lahiri modes verified
//! - Relocation invariance (universal UTC instant unchanged; SR ASC/MC shift cleanly)
//! - Unknown natal birth time omits natal house overlays & natal-angle cross-aspects
//! - HTTP `POST /api/v1/charts/solar-return` `< 50 ms` p95 latency, `422` year bounds, `503` offline, 3-section SSE

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use natalis::api::{ApiConfig, ApiErrorBody, AppState, build_router};
use natalis::astrology::config::ChartPoint;
use natalis::astrology::solar_return::{
    SolarReturnChart, SolarReturnOrbTable, SolarReturnRequest, compute_solar_return,
};
use natalis::astrology::{NatalChartOptions, NatalChartRequest};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::{CelestialBody, EphemerisEngine, ZodiacMode};
use natalis::interpreter::LlmInterpreter;
use natalis::math::{angular_distance, degrees_to_arcsec, signed_angle_diff};
use natalis::time::LocalBirthInput;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;

fn ephe_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe")
}

#[test]
fn solar_return_converges_sub_milliarcsecond_and_brackets_root_in_tropical_and_sidereal()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;

    for mode in [ZodiacMode::Tropical, ZodiacMode::SiderealLahiri] {
        let req = SolarReturnRequest {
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
            return_year: 2026,
            return_latitude: None,
            return_longitude: None,
            return_timezone: None,
            sr_orbs: SolarReturnOrbTable::default(),
        };

        let sr = compute_solar_return(&engine, &req)?;
        assert_eq!(sr.return_year, 2026);
        assert!(!sr.is_relocated);
        assert!(
            sr.sun_convergence_arcsec < 0.001,
            "SR ({mode:?}) residual {:.6}\" >= 0.001\"",
            sr.sun_convergence_arcsec
        );
        assert!(sr.convergence_iterations <= 10);

        let natal_sun = sr
            .natal
            .placements
            .iter()
            .find(|p| p.point == ChartPoint::Sun)
            .ok_or("missing natal Sun")?;
        let sr_sun = sr
            .solar_return
            .placements
            .iter()
            .find(|p| p.point == ChartPoint::Sun)
            .ok_or("missing SR Sun")?;
        let exact_err = degrees_to_arcsec(angular_distance(natal_sun.longitude, sr_sun.longitude));
        assert!(exact_err < 0.001);

        // Independent mathematical proof: Sun is strictly behind natal Sun at jd_sr - 1s
        // and strictly ahead of natal Sun at jd_sr + 1s.
        let one_sec_days = 1.0 / 86_400.0;
        let jd_sr = sr.solar_return.time.julian_day_ut;
        let before = engine.calc_body(jd_sr - one_sec_days, CelestialBody::Sun, mode)?;
        let after = engine.calc_body(jd_sr + one_sec_days, CelestialBody::Sun, mode)?;
        assert!(signed_angle_diff(before.longitude, natal_sun.longitude) < 0.0);
        assert!(signed_angle_diff(after.longitude, natal_sun.longitude) > 0.0);

        let asc_h = sr
            .sr_asc_in_natal_house
            .ok_or("missing sr_asc_in_natal_house")?;
        let mc_h = sr
            .sr_mc_in_natal_house
            .ok_or("missing sr_mc_in_natal_house")?;
        assert!((1..=12).contains(&asc_h));
        assert!((1..=12).contains(&mc_h));

        for asp in &sr.aspects_to_natal {
            assert!(!(asp.sr_point == ChartPoint::Sun && asp.natal_point == ChartPoint::Sun));
        }
        for win in sr.aspects_to_natal.windows(2) {
            assert!(win[0].orb <= win[1].orb);
        }
    }

    Ok(())
}

#[test]
fn relocated_solar_return_preserves_universal_instant_while_shifting_angles()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let base_natal = NatalChartRequest {
        birth: LocalBirthInput {
            date: "2000-01-01".parse()?,
            time: Some("12:00:00".parse()?),
            timezone: "Europe/London".to_string(),
            disambiguation: None,
        },
        latitude: 51.5074,
        longitude: -0.1278,
        options: NatalChartOptions::default(),
    };

    let london = compute_solar_return(
        &engine,
        &SolarReturnRequest {
            natal: base_natal.clone(),
            return_year: 2026,
            return_latitude: None,
            return_longitude: None,
            return_timezone: None,
            sr_orbs: SolarReturnOrbTable::default(),
        },
    )?;

    let tokyo = compute_solar_return(
        &engine,
        &SolarReturnRequest {
            natal: base_natal,
            return_year: 2026,
            return_latitude: Some(35.6762),
            return_longitude: Some(139.6503),
            return_timezone: Some("Asia/Tokyo".to_string()),
            sr_orbs: SolarReturnOrbTable::default(),
        },
    )?;

    assert!(!london.is_relocated);
    assert!(tokyo.is_relocated);
    assert_eq!(
        london.solar_return.time.utc_timestamp,
        tokyo.solar_return.time.utc_timestamp
    );
    assert_eq!(tokyo.solar_return.time.timezone, "Asia/Tokyo");
    assert!(
        (london.solar_return.time.julian_day_ut - tokyo.solar_return.time.julian_day_ut).abs()
            < 1e-12
    );

    let london_asc = london
        .solar_return
        .angles
        .as_ref()
        .ok_or("missing London SR angles")?
        .ascendant
        .longitude;
    let tokyo_asc = tokyo
        .solar_return
        .angles
        .as_ref()
        .ok_or("missing Tokyo SR angles")?
        .ascendant
        .longitude;
    assert!(angular_distance(london_asc, tokyo_asc) > 30.0);
    Ok(())
}

#[test]
fn solar_return_unknown_natal_birth_time_omits_natal_house_overlays()
-> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let sr = compute_solar_return(
        &engine,
        &SolarReturnRequest {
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
            return_year: 2026,
            return_latitude: None,
            return_longitude: None,
            return_timezone: None,
            sr_orbs: SolarReturnOrbTable::default(),
        },
    )?;

    assert!(sr.sr_asc_in_natal_house.is_none());
    assert!(sr.sr_mc_in_natal_house.is_none());
    assert!(sr.sr_in_natal_houses.is_none());
    for asp in &sr.aspects_to_natal {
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
async fn solar_return_http_latency_validation_and_offline_503()
-> Result<(), Box<dyn std::error::Error>> {
    let app = build_app("http://127.0.0.1:18098/v1/chat/completions".to_string()).await?;

    let valid_payload = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "return_year": 2026
    });
    let body_str = valid_payload.to_string();

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/solar-return")
                .header("content-type", "application/json")
                .body(Body::from(body_str.clone()))?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let chart: SolarReturnChart =
        serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024).await?)?;
    assert_eq!(chart.return_year, 2026);
    assert!(chart.sun_convergence_arcsec < 0.001);

    // Out-of-range return year -> HTTP 422
    let bad_year = serde_json::json!({
        "natal": {
            "date": "2000-01-01",
            "time": "12:00:00",
            "timezone": "Europe/London",
            "latitude": 51.5074,
            "longitude": -0.1278
        },
        "return_year": 1700
    });
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/solar-return")
                .header("content-type", "application/json")
                .body(Body::from(bad_year.to_string()))?,
        )
        .await?;
    assert_eq!(bad_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bad_err: ApiErrorBody =
        serde_json::from_slice(&axum::body::to_bytes(bad_resp.into_body(), 1024 * 1024).await?)?;
    assert_eq!(bad_err.code, "solar_return_year_out_of_range");

    // Performance gate: 20 requests p95 < 50 ms
    let mut times_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/charts/solar-return")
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
        "[BENCHMARK SOLAR RETURN API] 20 HTTP POST /charts/solar-return p95 = {p95:.2} ms (gate < 50 ms)"
    );
    assert!(p95 < 50.0);

    // Offline LLM -> HTTP 503 zero fallback
    let offline = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/solar-return/interpret")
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
async fn solar_return_sse_streams_all_three_sections_against_mock_llm()
-> Result<(), Box<dyn std::error::Error>> {
    let mock_llm = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async {
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Solar Return annual insight\"}}]}\n\ndata: [DONE]\n\n";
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
        "return_year": 2026
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/charts/solar-return/interpret")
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

    assert!(text.contains("\"id\":\"sr_angles_sun\""));
    assert!(text.contains("\"id\":\"sr_placements_houses\""));
    assert!(text.contains("\"id\":\"sr_aspects_year_forecast\""));
    assert!(text.contains("\"sections_completed\":3"));
    assert!(text.contains("Solar Return annual insight"));

    handle.abort();
    Ok(())
}
