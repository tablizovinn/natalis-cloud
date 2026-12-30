// SPDX-License-Identifier: AGPL-3.0-or-later

//! End-to-end deterministic astrological logic verification suite (Milestone 2: FR-004, FR-005, FR-006).

use jiff::civil::{Date, Time};
use natalis::astrology::aspects::AspectMotion;
use natalis::astrology::config::{AspectType, ChartPoint, NodeMode};
use natalis::astrology::dignities::EssentialDignity;
use natalis::astrology::patterns::AspectPattern;
use natalis::astrology::{
    ChartWarning, NatalChart, NatalChartOptions, NatalChartRequest, compute_natal_chart,
};
use natalis::ephemeris::{EphemerisEngine, HouseWarning, NatalHouseSystem, ZodiacMode};
use natalis::math::ZodiacSign;
use natalis::time::{DstDisambiguation, LocalBirthInput, TimeWarning};
use serde::Deserialize;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Deserialize)]
struct BenchmarkSuite {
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
}

fn ephe_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe")
}

fn load_suite() -> Result<BenchmarkSuite, Box<dyn std::error::Error>> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/benchmark_charts.json");
    let raw = std::fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&raw)?)
}

fn build_request(
    c: &BenchmarkChart,
    options: NatalChartOptions,
) -> Result<NatalChartRequest, Box<dyn std::error::Error>> {
    let date: Date = c.local_date.parse()?;
    let time: Time = c.local_time.parse()?;
    Ok(NatalChartRequest {
        birth: LocalBirthInput {
            date,
            time: Some(time),
            timezone: c.tz.clone(),
            disambiguation: c.disambiguation,
        },
        latitude: c.latitude,
        longitude: c.longitude,
        options,
    })
}

#[test]
fn all_22_benchmark_charts_compute_complete_natal_charts_fast_and_valid()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    let engine = EphemerisEngine::new(ephe_dir())?;

    let start = Instant::now();
    let mut charts_computed = 0usize;

    for bc in &suite.charts {
        for mode in [ZodiacMode::Tropical, ZodiacMode::SiderealLahiri] {
            let req = build_request(
                bc,
                NatalChartOptions {
                    zodiac_mode: mode,
                    ..Default::default()
                },
            )?;
            let chart = compute_natal_chart(&engine, &req)?;

            // 10 planets + North Node + Chiron + Part of Fortune = 13 placements
            assert_eq!(
                chart.placements.len(),
                13,
                "{}: expected 13 placements",
                bc.id
            );
            for p in &chart.placements {
                let h = p
                    .house
                    .ok_or_else(|| format!("{}: missing house for {:?}", bc.id, p.point))?;
                assert!((1..=12).contains(&h), "{}: invalid house {h}", bc.id);
                assert!(!p.formatted_position.is_empty());
            }

            assert!(chart.angles.is_some());
            assert!(chart.houses.is_some());
            assert!(chart.part_of_fortune.is_some());
            assert!(chart.chart_ruler.is_some());

            // Element and modality planet counts must each sum to exactly 10.
            let el = &chart.synthesis.elements;
            assert_eq!(
                el.fire_planets + el.earth_planets + el.air_planets + el.water_planets,
                10,
                "{}: element planet sum != 10",
                bc.id
            );
            let mo = &chart.synthesis.modalities;
            assert_eq!(
                mo.cardinal_planets + mo.fixed_planets + mo.mutable_planets,
                10,
                "{}: modality planet sum != 10",
                bc.id
            );

            // Aspects must be sorted ascending by orb and strictly within max_orb.
            for win in chart.aspects.windows(2) {
                assert!(
                    win[0].orb <= win[1].orb,
                    "{}: aspects not sorted by orb",
                    bc.id
                );
            }
            for asp in &chart.aspects {
                assert!(asp.orb <= asp.max_orb);
                assert!(asp.aspect.is_major());
            }

            // JSON round-trip check.
            let json = serde_json::to_string(&chart)?;
            let decoded: NatalChart = serde_json::from_str(&json)?;
            assert_eq!(decoded.placements.len(), chart.placements.len());
            assert_eq!(decoded.aspects.len(), chart.aspects.len());

            charts_computed += 1;
        }
    }

    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let avg_ms = elapsed_ms / (charts_computed as f64);
    eprintln!(
        "[BENCHMARK FULL CHART] {charts_computed} full natal charts computed + JSON round-tripped in {elapsed_ms:.2} ms (avg {avg_ms:.3} ms/chart; NFR gate < 50 ms)"
    );
    assert!(
        avg_ms < 50.0,
        "average full chart latency {avg_ms:.2} ms exceeded 50 ms NFR target"
    );
    Ok(())
}

#[test]
fn c21_1962_aquarius_stellium_dignities_and_applying_aspects_verified()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    let engine = EphemerisEngine::new(ephe_dir())?;
    let c21 = suite
        .charts
        .iter()
        .find(|c| c.id == "C21-newdelhi-1962-stellium")
        .ok_or("missing C21")?;
    let chart = compute_natal_chart(&engine, &build_request(c21, NatalChartOptions::default())?)?;

    // Must detect the historic 7-planet Aquarius stellium (Mars, Saturn, Moon, Sun, Mercury, Venus, Jupiter).
    let aquarius_stellium = chart.patterns.iter().find(|p| {
        matches!(
            p,
            AspectPattern::Stellium {
                sign: Some(ZodiacSign::Aquarius),
                members,
                ..
            } if members.len() == 7
        )
    });
    assert!(
        aquarius_stellium.is_some(),
        "expected 7-planet Aquarius stellium in C21, got {:?}",
        chart.patterns
    );

    // Elements: 7 Air (Aquarius), 1 Fire (Uranus Leo), 1 Earth (Pluto Virgo), 1 Water (Neptune Scorpio).
    assert_eq!(chart.synthesis.elements.air_planets, 7);
    assert_eq!(chart.synthesis.elements.fire_planets, 1);
    assert_eq!(chart.synthesis.elements.earth_planets, 1);
    assert_eq!(chart.synthesis.elements.water_planets, 1);

    // Essential dignities: Sun in Aquarius -> Detriment, Saturn in Aquarius -> Domicile.
    let sun = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Sun)
        .ok_or("missing Sun")?;
    assert_eq!(sun.primary_dignity, Some(EssentialDignity::Detriment));

    let saturn = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Saturn)
        .ok_or("missing Saturn")?;
    assert_eq!(saturn.primary_dignity, Some(EssentialDignity::Domicile));

    // Hand-verified applying conjunctions on 1962-02-05 00:00 UT:
    // 1. Solar eclipse Sun (315.71°, +1.01) - Moon (315.61°, +15.05): orb ~0.10°, Applying
    let sun_moon = chart
        .aspects
        .iter()
        .find(|a| a.body_a == ChartPoint::Sun && a.body_b == ChartPoint::Moon)
        .ok_or("missing Sun-Moon conjunction")?;
    assert_eq!(sun_moon.aspect, AspectType::Conjunction);
    assert!(sun_moon.orb < 0.15);
    assert_eq!(sun_moon.motion, AspectMotion::Applying);

    // 2. Sun (315.71°, +1.01) - Mercury Rx (316.93°, -1.19): orb ~1.23°, Applying
    let sun_merc = chart
        .aspects
        .iter()
        .find(|a| a.body_a == ChartPoint::Sun && a.body_b == ChartPoint::Mercury)
        .ok_or("missing Sun-Mercury conjunction")?;
    assert_eq!(sun_merc.aspect, AspectType::Conjunction);
    assert_eq!(sun_merc.motion, AspectMotion::Applying);

    // 3. Mars (302.36°, +0.78) - Saturn (303.81°, +0.12): orb ~1.45°, Applying
    let mars_sat = chart
        .aspects
        .iter()
        .find(|a| a.body_a == ChartPoint::Mars && a.body_b == ChartPoint::Saturn)
        .ok_or("missing Mars-Saturn conjunction")?;
    assert_eq!(mars_sat.aspect, AspectType::Conjunction);
    assert_eq!(mars_sat.motion, AspectMotion::Applying);

    Ok(())
}

#[test]
fn c01_j2000_london_houses_dignities_pof_and_chart_ruler_verified()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    let engine = EphemerisEngine::new(ephe_dir())?;
    let c01 = suite
        .charts
        .iter()
        .find(|c| c.id == "C01-london-j2000")
        .ok_or("missing C01")?;
    let chart = compute_natal_chart(&engine, &build_request(c01, NatalChartOptions::default())?)?;

    // Local noon in London: Sun in Capricorn House 10, Day chart Part of Fortune.
    let sun = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Sun)
        .ok_or("missing Sun")?;
    assert_eq!(sun.zodiac.sign, ZodiacSign::Capricorn);
    assert_eq!(sun.house, Some(10));

    let moon = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Moon)
        .ok_or("missing Moon")?;
    assert_eq!(moon.zodiac.sign, ZodiacSign::Scorpio);
    assert_eq!(moon.house, Some(7));
    assert_eq!(moon.primary_dignity, Some(EssentialDignity::Fall));

    let pof = chart.part_of_fortune.ok_or("missing Part of Fortune")?;
    assert!(pof.is_day_chart);

    let ruler = chart.chart_ruler.ok_or("missing ChartRuler")?;
    assert_eq!(ruler.ascendant_sign, ZodiacSign::Aries);
    assert_eq!(ruler.traditional, ChartPoint::Mars);
    assert_eq!(ruler.modern, ChartPoint::Mars);

    assert!(
        chart
            .synthesis
            .retrograde_planets
            .contains(&ChartPoint::Saturn)
    );
    Ok(())
}

#[test]
fn unknown_birth_time_omits_all_house_angle_and_pof_data() -> Result<(), Box<dyn std::error::Error>>
{
    let engine = EphemerisEngine::new(ephe_dir())?;
    let req = NatalChartRequest {
        birth: LocalBirthInput {
            date: "1990-05-20".parse()?,
            time: None,
            timezone: "Asia/Kathmandu".to_string(),
            disambiguation: None,
        },
        latitude: 27.7172,
        longitude: 85.3240,
        options: NatalChartOptions {
            node_mode: NodeMode::Mean,
            ..Default::default()
        },
    };
    let chart = compute_natal_chart(&engine, &req)?;

    assert!(chart.time.unknown_time);
    assert!(chart.angles.is_none());
    assert!(chart.houses.is_none());
    assert!(chart.part_of_fortune.is_none());
    assert!(chart.chart_ruler.is_none());
    assert!(chart.meta.requested_house_system.is_none());
    assert!(chart.meta.effective_house_system.is_none());

    // 10 planets + North Node + Chiron = 12 placements (no Part of Fortune, no house numbers).
    assert_eq!(chart.placements.len(), 12);
    for p in &chart.placements {
        assert!(p.house.is_none(), "expected no house for {:?}", p.point);
        assert_ne!(p.point, ChartPoint::PartOfFortune);
    }

    // Zero angle or POF aspects.
    for asp in &chart.aspects {
        assert!(!asp.body_a.requires_birth_time());
        assert!(!asp.body_b.requires_birth_time());
    }

    assert!(
        chart
            .warnings
            .iter()
            .any(|w| matches!(w, ChartWarning::Time(TimeWarning::UnknownBirthTime { .. })))
    );
    Ok(())
}

#[test]
fn minor_aspects_toggle_and_arctic_fallback_warning_verified()
-> Result<(), Box<dyn std::error::Error>> {
    let suite = load_suite()?;
    let engine = EphemerisEngine::new(ephe_dir())?;
    let tromso = suite
        .charts
        .iter()
        .find(|c| c.id == "C11-tromso-1975-arctic")
        .ok_or("missing Tromso")?;

    let req = build_request(
        tromso,
        NatalChartOptions {
            house_system: NatalHouseSystem::Placidus,
            include_minor_aspects: true,
            ..Default::default()
        },
    )?;
    let chart = compute_natal_chart(&engine, &req)?;

    assert_eq!(
        chart.meta.requested_house_system,
        Some(NatalHouseSystem::Placidus)
    );
    assert_eq!(
        chart.meta.effective_house_system,
        Some(NatalHouseSystem::Porphyry)
    );
    assert!(chart.warnings.iter().any(|w| matches!(
        w,
        ChartWarning::House(HouseWarning::HighLatitudeFallback {
            requested: NatalHouseSystem::Placidus,
            effective: NatalHouseSystem::Porphyry,
            ..
        })
    )));
    // Minor aspects enabled should include at least one non-major aspect on this chart.
    assert!(
        chart.aspects.iter().any(|a| !a.aspect.is_major()),
        "expected minor aspects when include_minor_aspects=true"
    );
    Ok(())
}
