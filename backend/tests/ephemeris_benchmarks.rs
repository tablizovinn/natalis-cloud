// SPDX-License-Identifier: AGPL-3.0-or-later

//! Astronomical accuracy and fail-fast verification suite for Milestone 1.
//!
//! Compares Natalis's pure-Rust `time` and `ephemeris` modules against:
//! 1. Hand-derived IANA tzdb 2026f historical timezone/DST records (`benchmark_inputs.json`).
//! 2. Official Astrodienst C Swiss Ephemeris `swetest.exe` (SE 2.10.04) reference values
//!    (`benchmark_charts.json`) generated from the same DE441 `.se1` files.
//!
//! Mandatory quality gate (FR-003, FR-004): every calculated body longitude, house cusp,
//! Ascendant, and Midheaven must match the independent C oracle within `<= 2.0` arcseconds.

use jiff::civil::{Date, Time};
use natalis::ephemeris::{
    CelestialBody, EphemerisEngine, EphemerisError, HouseWarning, NatalHouseSystem,
    PolarHouseFallback, REQUIRED_EPHEMERIS_FILES, ZodiacMode,
};
use natalis::math::{angular_distance, degrees_to_arcsec};
use natalis::time::{DstDisambiguation, LocalBirthInput, resolve_birth_time};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

#[derive(Debug, Deserialize)]
struct BenchmarkSuite {
    tolerance_arcsec: f64,
    charts: Vec<BenchmarkChart>,
}

#[derive(Debug, Deserialize)]
struct BenchmarkChart {
    id: String,
    local_date: String,
    local_time: String,
    tz: String,
    disambiguation: Option<DstDisambiguation>,
    latitude: f64,
    longitude: f64,
    expected_offset_seconds: i32,
    expected_dst: bool,
    expected_utc: String,
    oracle: OracleData,
}

#[derive(Debug, Deserialize)]
struct OracleData {
    jd_ut: f64,
    tropical: OracleZodiacSet,
    sidereal_lahiri: OracleZodiacSet,
}

#[derive(Debug, Deserialize)]
struct OracleZodiacSet {
    bodies: BTreeMap<String, OracleBody>,
    houses: BTreeMap<String, OracleHouses>,
}

#[derive(Debug, Deserialize)]
struct OracleBody {
    longitude: f64,
    latitude: f64,
    #[allow(dead_code)]
    distance_au: f64,
    speed_longitude: f64,
}

#[derive(Debug, Deserialize)]
struct OracleHouses {
    cusps: [f64; 12],
    ascendant: f64,
    mc: f64,
    armc: f64,
    vertex: f64,
    oracle_warning: Option<String>,
}

fn ephe_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe")
}

fn load_suite() -> Result<BenchmarkSuite, Box<dyn std::error::Error>> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/benchmark_charts.json");
    let raw = std::fs::read_to_string(&path)?;
    let suite: BenchmarkSuite = serde_json::from_str(&raw)?;
    assert!(
        suite.charts.len() >= 20,
        "benchmark suite must contain at least 20 diverse charts, found {}",
        suite.charts.len()
    );
    Ok(suite)
}

fn resolve_chart_time(
    chart: &BenchmarkChart,
) -> Result<natalis::time::ResolvedTime, Box<dyn std::error::Error>> {
    let date: Date = chart.local_date.parse()?;
    let time: Time = chart.local_time.parse()?;
    let resolved = resolve_birth_time(&LocalBirthInput {
        date,
        time: Some(time),
        timezone: chart.tz.clone(),
        disambiguation: chart.disambiguation,
    })?;
    Ok(resolved)
}

fn body_key(body: CelestialBody) -> &'static str {
    match body {
        CelestialBody::Sun => "sun",
        CelestialBody::Moon => "moon",
        CelestialBody::Mercury => "mercury",
        CelestialBody::Venus => "venus",
        CelestialBody::Mars => "mars",
        CelestialBody::Jupiter => "jupiter",
        CelestialBody::Saturn => "saturn",
        CelestialBody::Uranus => "uranus",
        CelestialBody::Neptune => "neptune",
        CelestialBody::Pluto => "pluto",
        CelestialBody::MeanNode => "mean_node",
        CelestialBody::TrueNode => "true_node",
        CelestialBody::Chiron => "chiron",
    }
}

fn house_systems() -> [(&'static str, NatalHouseSystem); 5] {
    [
        ("placidus", NatalHouseSystem::Placidus),
        ("koch", NatalHouseSystem::Koch),
        ("porphyry", NatalHouseSystem::Porphyry),
        ("equal", NatalHouseSystem::Equal),
        ("whole_sign", NatalHouseSystem::WholeSign),
    ]
}

#[test]
fn time_resolution_matches_iana_tzdb_2026f_for_all_22_charts()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    for chart in &suite.charts {
        let resolved = resolve_chart_time(chart)?;
        assert_eq!(
            resolved.utc_offset_seconds, chart.expected_offset_seconds,
            "{}: UTC offset mismatch",
            chart.id
        );
        assert_eq!(
            resolved.is_dst, chart.expected_dst,
            "{}: DST status mismatch",
            chart.id
        );
        assert_eq!(
            resolved.utc_timestamp, chart.expected_utc,
            "{}: UTC timestamp mismatch",
            chart.id
        );
        // swetest prints JD with 5 fractional digits (max rounding error 5e-6 days = 0.43s)
        let jd_diff = (resolved.julian_day_ut - chart.oracle.jd_ut).abs();
        assert!(
            jd_diff < 1e-5,
            "{}: JD(UT) mismatch: got {}, oracle {}, diff {}",
            chart.id,
            resolved.julian_day_ut,
            chart.oracle.jd_ut,
            jd_diff
        );
    }
    Ok(())
}

#[test]
fn bodies_tropical_and_sidereal_within_2_arcseconds_of_c_oracle()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    let engine = EphemerisEngine::new(ephe_dir())?;
    let tol = suite.tolerance_arcsec;

    let mut max_lon_arcsec = 0.0_f64;
    let mut max_lat_arcsec = 0.0_f64;
    let mut max_lon_label = String::new();
    let mut checks = 0usize;

    for chart in &suite.charts {
        let resolved = resolve_chart_time(chart)?;

        for (mode, oracle_set) in [
            (ZodiacMode::Tropical, &chart.oracle.tropical),
            (ZodiacMode::SiderealLahiri, &chart.oracle.sidereal_lahiri),
        ] {
            let computed = engine.calc_all_bodies(resolved.julian_day_ut, mode)?;
            assert_eq!(computed.len(), CelestialBody::ALL.len());

            for pos in computed {
                let key = body_key(pos.body);
                let expected = oracle_set
                    .bodies
                    .get(key)
                    .ok_or_else(|| format!("missing oracle body '{key}' for {}", chart.id))?;

                let lon_err_arcsec =
                    degrees_to_arcsec(angular_distance(pos.longitude, expected.longitude));
                let lat_err_arcsec = degrees_to_arcsec((pos.latitude - expected.latitude).abs());
                let speed_err = (pos.speed_longitude - expected.speed_longitude).abs();

                if lon_err_arcsec > max_lon_arcsec {
                    max_lon_arcsec = lon_err_arcsec;
                    max_lon_label = format!("{} {:?} {:?}", chart.id, mode, pos.body);
                }
                if lat_err_arcsec > max_lat_arcsec {
                    max_lat_arcsec = lat_err_arcsec;
                }

                assert!(
                    lon_err_arcsec <= tol,
                    "{} ({mode:?}) {:?} longitude error {lon_err_arcsec:.4}\" exceeds {tol}\": got {:.7}°, oracle {:.7}°",
                    chart.id,
                    pos.body,
                    pos.longitude,
                    expected.longitude
                );
                assert!(
                    lat_err_arcsec <= tol,
                    "{} ({mode:?}) {:?} latitude error {lat_err_arcsec:.4}\" exceeds {tol}\": got {:.7}°, oracle {:.7}°",
                    chart.id,
                    pos.body,
                    pos.latitude,
                    expected.latitude
                );
                // Retrograde sign must agree on non-stationary speeds.
                if expected.speed_longitude.abs() > 0.005 {
                    assert_eq!(
                        pos.is_retrograde,
                        expected.speed_longitude < 0.0,
                        "{} ({mode:?}) {:?} retrograde mismatch (got {}, oracle {})",
                        chart.id,
                        pos.body,
                        pos.speed_longitude,
                        expected.speed_longitude
                    );
                }
                // SE3 refined apparent speed differences vs SE 2.10.04 are tiny (< 1e-3 deg/day).
                assert!(
                    speed_err < 0.01,
                    "{} ({mode:?}) {:?} speed error {speed_err:.6}°/d too large (got {}, oracle {})",
                    chart.id,
                    pos.body,
                    pos.speed_longitude,
                    expected.speed_longitude
                );

                checks += 1;
            }
        }
    }

    eprintln!(
        "[BENCHMARK BODIES] {checks} body evaluations passed; max lon delta = {max_lon_arcsec:.6}\" ({max_lon_label}), max lat delta = {max_lat_arcsec:.6}\""
    );
    Ok(())
}

#[test]
fn houses_all_five_systems_within_2_arcseconds_of_c_oracle()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    let engine = EphemerisEngine::new(ephe_dir())?;
    let tol = suite.tolerance_arcsec;

    let mut max_cusp_arcsec = 0.0_f64;
    let mut max_angle_arcsec = 0.0_f64;
    let mut max_label = String::new();
    let mut house_sets_checked = 0usize;

    for chart in &suite.charts {
        let resolved = resolve_chart_time(chart)?;

        for (mode, oracle_set) in [
            (ZodiacMode::Tropical, &chart.oracle.tropical),
            (ZodiacMode::SiderealLahiri, &chart.oracle.sidereal_lahiri),
        ] {
            for (sys_key, sys) in house_systems() {
                let expected = oracle_set
                    .houses
                    .get(sys_key)
                    .ok_or_else(|| format!("missing oracle houses '{sys_key}' for {}", chart.id))?;

                let computed = engine.calc_houses(
                    resolved.julian_day_ut,
                    chart.latitude,
                    chart.longitude,
                    sys,
                    mode,
                    PolarHouseFallback::Porphyry,
                )?;

                if expected.oracle_warning.is_some() {
                    assert_eq!(
                        computed.effective_system,
                        NatalHouseSystem::Porphyry,
                        "{} ({mode:?}, {sys:?}): expected Porphyry fallback on Arctic chart",
                        chart.id
                    );
                    assert!(
                        matches!(
                            computed.warnings.as_slice(),
                            [HouseWarning::HighLatitudeFallback {
                                requested,
                                effective: NatalHouseSystem::Porphyry,
                                ..
                            }] if *requested == sys
                        ),
                        "{} ({mode:?}, {sys:?}): expected HighLatitudeFallback warning, got {:?}",
                        chart.id,
                        computed.warnings
                    );
                } else {
                    assert_eq!(computed.effective_system, sys);
                    assert!(computed.warnings.is_empty());
                }

                for (idx, (&got, &want)) in
                    computed.cusps.iter().zip(expected.cusps.iter()).enumerate()
                {
                    let err = degrees_to_arcsec(angular_distance(got, want));
                    if err > max_cusp_arcsec {
                        max_cusp_arcsec = err;
                        max_label = format!("{} {:?} {:?} house {}", chart.id, mode, sys, idx + 1);
                    }
                    assert!(
                        err <= tol,
                        "{} ({mode:?}, {sys:?}) house {} error {err:.4}\" exceeds {tol}\": got {got:.7}°, oracle {want:.7}°",
                        chart.id,
                        idx + 1
                    );
                }

                for (name, got, want) in [
                    ("ASC", computed.ascendant, expected.ascendant),
                    ("MC", computed.midheaven, expected.mc),
                    ("ARMC", computed.armc, expected.armc),
                    ("Vertex", computed.vertex, expected.vertex),
                ] {
                    let err = degrees_to_arcsec(angular_distance(got, want));
                    if err > max_angle_arcsec {
                        max_angle_arcsec = err;
                    }
                    assert!(
                        err <= tol,
                        "{} ({mode:?}, {sys:?}) {name} error {err:.4}\" exceeds {tol}\": got {got:.7}°, oracle {want:.7}°",
                        chart.id
                    );
                }

                house_sets_checked += 1;
            }
        }
    }

    eprintln!(
        "[BENCHMARK HOUSES] {house_sets_checked} house sets (2640 cusps + 880 angles) passed; max cusp delta = {max_cusp_arcsec:.6}\" ({max_label}), max angle delta = {max_angle_arcsec:.6}\""
    );
    Ok(())
}

#[test]
fn arctic_whole_sign_fallback_option_works_cleanly() -> Result<(), Box<dyn std::error::Error>> {
    let engine = EphemerisEngine::new(ephe_dir())?;
    let suite = load_suite()?;
    let tromso = suite
        .charts
        .iter()
        .find(|c| c.id == "C11-tromso-1975-arctic")
        .ok_or("missing Tromso chart")?;
    let resolved = resolve_chart_time(tromso)?;

    let res = engine.calc_houses(
        resolved.julian_day_ut,
        tromso.latitude,
        tromso.longitude,
        NatalHouseSystem::Placidus,
        ZodiacMode::Tropical,
        PolarHouseFallback::WholeSign,
    )?;

    assert_eq!(res.requested_system, NatalHouseSystem::Placidus);
    assert_eq!(res.effective_system, NatalHouseSystem::WholeSign);
    assert!(matches!(
        res.warnings.as_slice(),
        [HouseWarning::HighLatitudeFallback {
            requested: NatalHouseSystem::Placidus,
            effective: NatalHouseSystem::WholeSign,
            ..
        }]
    ));
    // Whole Sign house cusps must fall on exact 30° sign boundaries.
    for cusp in res.cusps {
        assert!((cusp % 30.0).abs() < 1e-9 || (30.0 - (cusp % 30.0)).abs() < 1e-9);
    }
    Ok(())
}

#[test]
fn ephemeris_startup_fails_loudly_on_missing_or_corrupt_files()
-> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::temp_dir().join(format!("natalis_ephe_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base)?;

    // 1. Non-existent directory
    let missing_dir = base.join("does_not_exist");
    assert!(matches!(
        EphemerisEngine::new(&missing_dir),
        Err(EphemerisError::DirectoryNotFound { .. })
    ));

    // 2. Empty directory
    let empty_dir = base.join("empty");
    std::fs::create_dir_all(&empty_dir)?;
    assert!(matches!(
        EphemerisEngine::new(&empty_dir),
        Err(EphemerisError::MissingRequiredFile { .. })
    ));

    // 3. Partial file set (missing semo_18.se1)
    let partial_dir = base.join("partial");
    std::fs::create_dir_all(&partial_dir)?;
    let real_ephe = ephe_dir();
    std::fs::copy(
        real_ephe.join("sepl_18.se1"),
        partial_dir.join("sepl_18.se1"),
    )?;
    std::fs::copy(
        real_ephe.join("seas_18.se1"),
        partial_dir.join("seas_18.se1"),
    )?;
    assert!(matches!(
        EphemerisEngine::new(&partial_dir),
        Err(EphemerisError::MissingRequiredFile { .. })
    ));

    // 4. Corrupted sepl_18.se1 (must fail startup self-probe, never silently fall back to Moshier)
    let corrupt_dir = base.join("corrupt");
    std::fs::create_dir_all(&corrupt_dir)?;
    for f in REQUIRED_EPHEMERIS_FILES {
        std::fs::copy(real_ephe.join(f), corrupt_dir.join(f))?;
    }
    std::fs::write(
        corrupt_dir.join("sepl_18.se1"),
        b"NOT_A_VALID_SWISSEPH_FILE_1234567890",
    )?;
    assert!(
        EphemerisEngine::new(&corrupt_dir).is_err(),
        "corrupted sepl_18.se1 must fail initialization loudly"
    );

    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}

#[test]
fn concurrent_threads_produce_identical_ephemeris_results() -> Result<(), Box<dyn std::error::Error>>
{
    let engine = Arc::new(EphemerisEngine::new(ephe_dir())?);
    let jd_ut = 2_451_545.0;
    let baseline = engine.calc_all_bodies(jd_ut, ZodiacMode::Tropical)?;

    let mut handles = Vec::new();
    for _ in 0..8 {
        let eng = Arc::clone(&engine);
        let expected = baseline.clone();
        handles.push(thread::spawn(move || -> Result<(), String> {
            for _ in 0..25 {
                let got = eng
                    .calc_all_bodies(jd_ut, ZodiacMode::Tropical)
                    .map_err(|e| e.to_string())?;
                for (a, b) in got.iter().zip(expected.iter()) {
                    if a.longitude.to_bits() != b.longitude.to_bits()
                        || a.speed_longitude.to_bits() != b.speed_longitude.to_bits()
                    {
                        return Err(format!("non-deterministic result for {:?}", a.body));
                    }
                }
            }
            Ok(())
        }));
    }

    for h in handles {
        let res = h.join().map_err(|_| "worker thread panicked")?;
        res.map_err(|e| format!("worker failed: {e}"))?;
    }
    Ok(())
}
