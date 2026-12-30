// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic astrological logic engine and complete natal chart aggregator (FR-004, FR-005, FR-006).
//!
//! Combines resolved time (`crate::time`), Swiss Ephemeris positions (`crate::ephemeris`),
//! house placement assignment, essential dignities, pairwise aspects with exact applying/separating
//! motion, element/modality synthesis, and geometric pattern detection into a single serializable
//! [`NatalChart`] payload.

pub mod aspects;
pub mod composite;
pub mod config;
pub mod dignities;
pub mod houses;
pub mod patterns;
pub mod progressions;
pub mod solar_return;
pub mod synastry;
pub mod transits;

use crate::astrology::aspects::{AspectBodyInput, ChartAspect, compute_aspects};
use crate::astrology::config::{ChartPoint, NodeMode, OrbTable};
use crate::astrology::dignities::{
    ChartRuler, ElementBalance, EssentialDignity, ModalityBalance, chart_ruler_for_sign,
    compute_balance, essential_dignities, primary_dignity,
};
use crate::astrology::houses::assign_house;
use crate::astrology::patterns::{AspectPattern, PatternPlanet, detect_patterns};
use crate::ephemeris::{
    BodyPosition, CelestialBody, EphemerisEngine, EphemerisError, HouseCusps, HouseWarning,
    MotionStatus, NatalHouseSystem, PartOfFortune, PolarHouseFallback, ZodiacMode,
};
use crate::math::ZodiacPosition;
use crate::time::{LocalBirthInput, ResolvedTime, TimeError, TimeWarning, resolve_birth_time};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Options controlling astrological conventions for a natal chart request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NatalChartOptions {
    pub zodiac_mode: ZodiacMode,
    pub house_system: NatalHouseSystem,
    pub polar_fallback: PolarHouseFallback,
    pub node_mode: NodeMode,
    pub include_minor_aspects: bool,
    pub orb_table: OrbTable,
}

impl Default for NatalChartOptions {
    fn default() -> Self {
        Self {
            zodiac_mode: ZodiacMode::Tropical,
            house_system: NatalHouseSystem::Placidus,
            polar_fallback: PolarHouseFallback::Porphyry,
            node_mode: NodeMode::True,
            include_minor_aspects: false,
            orb_table: OrbTable::default(),
        }
    }
}

/// Complete validated input required to calculate a deterministic natal birth chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NatalChartRequest {
    pub birth: LocalBirthInput,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub options: NatalChartOptions,
}

/// Unified error type returned by [`compute_natal_chart`] and overlay engines.
#[derive(Debug, Error)]
pub enum ChartError {
    #[error(transparent)]
    Time(#[from] TimeError),
    #[error(transparent)]
    Ephemeris(#[from] EphemerisError),
    #[error(
        "target date ({target_utc}) precedes birth date ({birth_utc}): secondary progressions require a target date on or after birth"
    )]
    TargetBeforeBirth {
        target_utc: String,
        birth_utc: String,
    },
    #[error("solar return year {year} is outside supported ephemeris bounds ({min}..={max})")]
    SolarReturnYearOutOfRange { year: i16, min: i16, max: i16 },
    #[error("solar return root-finder did not converge within tolerance: {detail}")]
    SolarReturnConvergenceFailed { detail: String },
}

/// Structured non-fatal chart warnings (unknown birth time, DST disambiguation, Arctic fallback).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "category", rename_all = "snake_case")]
pub enum ChartWarning {
    Time(TimeWarning),
    House(HouseWarning),
}

/// Metadata describing the exact calculation parameters applied to a chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartMetadata {
    pub zodiac_mode: ZodiacMode,
    pub requested_house_system: Option<NatalHouseSystem>,
    pub effective_house_system: Option<NatalHouseSystem>,
    pub node_mode: NodeMode,
    pub include_minor_aspects: bool,
    /// Lahiri ayanamsa in degrees when `zodiac_mode == ZodiacMode::SiderealLahiri`.
    pub ayanamsa_degrees: Option<f64>,
    pub latitude: f64,
    pub longitude: f64,
}

/// A single placed body or calculated point in the natal chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartPlacement {
    pub point: ChartPoint,
    pub name: String,
    pub longitude: f64,
    pub latitude: f64,
    pub distance_au: Option<f64>,
    pub speed_longitude: f64,
    pub is_retrograde: bool,
    pub motion: MotionStatus,
    pub zodiac: ZodiacPosition,
    pub formatted_position: String,
    /// House number (`1..=12`), or `None` when `unknown_time == true` (FR-005).
    pub house: Option<u8>,
    pub primary_dignity: Option<EssentialDignity>,
    pub dignities: Vec<EssentialDignity>,
}

/// Named angular point with both numeric longitude and formatted zodiac position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnglePoint {
    pub longitude: f64,
    pub zodiac: ZodiacPosition,
    pub formatted_position: String,
}

impl AnglePoint {
    fn from_longitude(longitude: f64) -> Self {
        let zodiac = ZodiacPosition::from_longitude(longitude);
        let formatted_position = zodiac.formatted();
        Self {
            longitude: zodiac.longitude,
            zodiac,
            formatted_position,
        }
    }
}

/// Cardinal chart angles (omitted when `unknown_time == true`, FR-005).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartAngles {
    pub ascendant: AnglePoint,
    pub midheaven: AnglePoint,
    pub descendant: AnglePoint,
    pub imum_coeli: AnglePoint,
    pub armc: f64,
    pub vertex: AnglePoint,
}

/// Aggregated synthesis metrics for quick summary tables and AI interpretation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartSynthesis {
    pub elements: ElementBalance,
    pub modalities: ModalityBalance,
    pub retrograde_planets: Vec<ChartPoint>,
}

/// Complete deterministic natal chart JSON output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NatalChart {
    pub meta: ChartMetadata,
    pub time: ResolvedTime,
    pub placements: Vec<ChartPlacement>,
    pub angles: Option<ChartAngles>,
    pub houses: Option<HouseCusps>,
    pub part_of_fortune: Option<PartOfFortune>,
    pub chart_ruler: Option<ChartRuler>,
    pub aspects: Vec<ChartAspect>,
    pub patterns: Vec<AspectPattern>,
    pub synthesis: ChartSynthesis,
    pub warnings: Vec<ChartWarning>,
}

/// Compute a complete, 100% deterministic natal birth chart from `request`.
///
/// Enforces:
/// - Coordinate validation (`[-90, 90]` lat, `[-180, 180]` lon)
/// - Historical IANA tzdb resolution with explicit DST fold/gap error handling (FR-002)
/// - Swiss Ephemeris `.se1` planetary positions in Tropical or Sidereal Lahiri mode (FR-003)
/// - High-latitude house fallback at `|lat| >= 66.5°` (FR-004)
/// - Unknown birth time mode omitting ASC, MC, houses, Part of Fortune, and angle aspects (FR-005)
/// - Pairwise aspect matrix, applying/separating motion, dignities, and geometric patterns (FR-006)
pub fn compute_natal_chart(
    engine: &EphemerisEngine,
    request: &NatalChartRequest,
) -> Result<NatalChart, ChartError> {
    let resolved_time = resolve_birth_time(&request.birth)?;
    compute_chart_at_resolved_time(
        engine,
        resolved_time,
        request.latitude,
        request.longitude,
        &request.options,
    )
}

/// Assemble a complete deterministic [`NatalChart`] at an already-resolved [`ResolvedTime`].
///
/// Reused by both [`compute_natal_chart`] and exact astronomical event charts such as
/// [`solar_return::compute_solar_return`].
pub(crate) fn compute_chart_at_resolved_time(
    engine: &EphemerisEngine,
    resolved_time: ResolvedTime,
    latitude: f64,
    longitude: f64,
    opts: &NatalChartOptions,
) -> Result<NatalChart, ChartError> {
    if !latitude.is_finite()
        || !longitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return Err(ChartError::Ephemeris(EphemerisError::InvalidCoordinates {
            latitude,
            longitude,
        }));
    }

    let ayanamsa_degrees = match opts.zodiac_mode {
        ZodiacMode::Tropical => None,
        ZodiacMode::SiderealLahiri => Some(engine.ayanamsa_lahiri_ut(resolved_time.julian_day_ut)?),
    };

    let raw_bodies = engine.calc_all_bodies(resolved_time.julian_day_ut, opts.zodiac_mode)?;

    let mut warnings: Vec<ChartWarning> = resolved_time
        .warnings
        .iter()
        .cloned()
        .map(ChartWarning::Time)
        .collect();

    let houses = if resolved_time.unknown_time {
        None
    } else {
        let computed_houses = engine.calc_houses(
            resolved_time.julian_day_ut,
            latitude,
            longitude,
            opts.house_system,
            opts.zodiac_mode,
            opts.polar_fallback,
        )?;
        for hw in &computed_houses.warnings {
            warnings.push(ChartWarning::House(hw.clone()));
        }
        Some(computed_houses)
    };

    let active_node = opts.node_mode.to_celestial_body();
    let mut placements = Vec::with_capacity(13);
    let mut sun_lon = 0.0_f64;
    let mut moon_lon = 0.0_f64;

    for pos in &raw_bodies {
        if pos.body == CelestialBody::Sun {
            sun_lon = pos.longitude;
        } else if pos.body == CelestialBody::Moon {
            moon_lon = pos.longitude;
        }

        // Skip the non-selected Lunar Node so placements and aspects contain one canonical North Node.
        if matches!(pos.body, CelestialBody::MeanNode | CelestialBody::TrueNode)
            && pos.body != active_node
        {
            continue;
        }

        placements.push(build_body_placement(pos, houses.as_ref()));
    }

    let (angles, part_of_fortune, chart_ruler) = if let Some(ref h) = houses {
        let pof = EphemerisEngine::calc_part_of_fortune(h.ascendant, sun_lon, moon_lon);
        let pof_house = assign_house(pof.longitude, &h.cusps);
        placements.push(ChartPlacement {
            point: ChartPoint::PartOfFortune,
            name: ChartPoint::PartOfFortune.display_name().to_string(),
            longitude: pof.longitude,
            latitude: 0.0,
            distance_au: None,
            speed_longitude: 0.0,
            is_retrograde: false,
            motion: MotionStatus::Direct,
            zodiac: pof.zodiac,
            formatted_position: pof.zodiac.formatted(),
            house: Some(pof_house),
            primary_dignity: None,
            dignities: Vec::new(),
        });

        let asc_point = AnglePoint::from_longitude(h.ascendant);
        let ruler = chart_ruler_for_sign(asc_point.zodiac.sign);
        let chart_angles = ChartAngles {
            ascendant: asc_point,
            midheaven: AnglePoint::from_longitude(h.midheaven),
            descendant: AnglePoint::from_longitude(h.descendant),
            imum_coeli: AnglePoint::from_longitude(h.imum_coeli),
            armc: h.armc,
            vertex: AnglePoint::from_longitude(h.vertex),
        };
        (Some(chart_angles), Some(pof), Some(ruler))
    } else {
        (None, None, None)
    };

    // Build aspect inputs: all placed points + ASC and MC when birth time is known.
    let mut aspect_inputs: Vec<AspectBodyInput> = placements
        .iter()
        .map(|p| AspectBodyInput {
            point: p.point,
            longitude: p.longitude,
            speed_longitude: p.speed_longitude,
        })
        .collect();

    if let Some(ref a) = angles {
        aspect_inputs.push(AspectBodyInput {
            point: ChartPoint::Ascendant,
            longitude: a.ascendant.longitude,
            speed_longitude: 0.0,
        });
        aspect_inputs.push(AspectBodyInput {
            point: ChartPoint::Midheaven,
            longitude: a.midheaven.longitude,
            speed_longitude: 0.0,
        });
    }

    let aspects = compute_aspects(&aspect_inputs, &opts.orb_table, opts.include_minor_aspects);

    let pattern_planets: Vec<PatternPlanet> = placements
        .iter()
        .filter(|p| p.point.is_planet())
        .map(|p| PatternPlanet {
            point: p.point,
            longitude: p.longitude,
            sign: p.zodiac.sign,
        })
        .collect();
    let patterns = detect_patterns(&pattern_planets, &aspects, &opts.orb_table);

    let mut balance_entries: Vec<(ChartPoint, crate::math::ZodiacSign)> = placements
        .iter()
        .map(|p| (p.point, p.zodiac.sign))
        .collect();
    if let Some(ref a) = angles {
        balance_entries.push((ChartPoint::Ascendant, a.ascendant.zodiac.sign));
        balance_entries.push((ChartPoint::Midheaven, a.midheaven.zodiac.sign));
    }
    let (elements, modalities) = compute_balance(&balance_entries);

    let retrograde_planets: Vec<ChartPoint> = placements
        .iter()
        .filter(|p| p.point.is_planet() && p.is_retrograde)
        .map(|p| p.point)
        .collect();

    let meta = ChartMetadata {
        zodiac_mode: opts.zodiac_mode,
        requested_house_system: (!resolved_time.unknown_time).then_some(opts.house_system),
        effective_house_system: houses.as_ref().map(|h| h.effective_system),
        node_mode: opts.node_mode,
        include_minor_aspects: opts.include_minor_aspects,
        ayanamsa_degrees,
        latitude,
        longitude,
    };

    Ok(NatalChart {
        meta,
        time: resolved_time,
        placements,
        angles,
        houses,
        part_of_fortune,
        chart_ruler,
        aspects,
        patterns,
        synthesis: ChartSynthesis {
            elements,
            modalities,
            retrograde_planets,
        },
        warnings,
    })
}

fn build_body_placement(pos: &BodyPosition, houses: Option<&HouseCusps>) -> ChartPlacement {
    let point = ChartPoint::from_celestial_body(pos.body);
    let house = houses.map(|h| assign_house(pos.longitude, &h.cusps));
    let all_dignities = essential_dignities(point, pos.zodiac.sign).unwrap_or_default();
    let primary = primary_dignity(point, pos.zodiac.sign);

    ChartPlacement {
        point,
        name: point.display_name().to_string(),
        longitude: pos.longitude,
        latitude: pos.latitude,
        distance_au: Some(pos.distance_au),
        speed_longitude: pos.speed_longitude,
        is_retrograde: pos.is_retrograde,
        motion: pos.motion,
        zodiac: pos.zodiac,
        formatted_position: pos.zodiac.formatted(),
        house,
        primary_dignity: primary,
        dignities: all_dignities,
    }
}
