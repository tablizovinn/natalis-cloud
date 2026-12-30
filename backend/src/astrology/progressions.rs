// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Secondary Progressions engine ("day-for-a-year", Phase 6 — Module 3).
//!
//! Uses exact tropical-year scaling (`1 ephemeris day = 365.24219878 tropical days`) and
//! **Naibod-in-RA** angle progression (`ARMC_prog = ARMC_natal + age_years * 0.985647338°/yr`)
//! so Progressed MC, Progressed Ascendant, and all 12 Progressed House Cusps advance smoothly
//! (~1°/year) in both Tropical and Sidereal Lahiri modes without diurnal spin distortion.

use crate::astrology::aspects::{AspectMotion, classify_aspect_motion};
use crate::astrology::config::{AspectNature, AspectType, BodyOrbTier, ChartPoint};
use crate::astrology::houses::assign_house;
use crate::astrology::{
    AnglePoint, ChartAngles, ChartError, ChartWarning, NatalChart, NatalChartRequest,
    compute_natal_chart,
};
use crate::ephemeris::{CelestialBody, EphemerisEngine, HouseCusps, MotionStatus};
use crate::math::{ZodiacPosition, angular_distance, normalize_deg};
use crate::time::{LocalBirthInput, ResolvedTime, resolve_birth_time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Mean tropical year in mean solar days (IAU / standard secondary progression scale).
pub const TROPICAL_YEAR_DAYS: f64 = 365.242_198_78;

/// Mean daily solar motion in Right Ascension (Naibod rate: `360° / 365.24219878` ≈ `0° 59' 08.33"`/yr).
pub const NAIBOD_RATE_DEG_PER_YEAR: f64 = 360.0 / TROPICAL_YEAR_DAYS;

/// Tight orb threshold (`<= 0.5°`) marking a progressed aspect at exact peak intensity.
pub const EXACT_PROGRESSION_ORB_DEGREES: f64 = 0.5;

/// Auditable, tight orb table specifically calibrated for Secondary Progressions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressionOrbTable {
    /// Conjunction & Opposition orb for progressed luminaries (Sun, Moon) or natal luminaries.
    pub luminary_conjunction_opposition: f64,
    /// Standard major Ptolemaic aspect orb (`0°`, `60°`, `90°`, `120°`, `180°`).
    pub major: f64,
    /// Optional minor aspect orb (`30°`, `45°`, `72°`, `135°`, `150°`).
    pub minor: f64,
}

impl Default for ProgressionOrbTable {
    fn default() -> Self {
        Self {
            luminary_conjunction_opposition: 1.5,
            major: 1.0,
            minor: 0.5,
        }
    }
}

impl ProgressionOrbTable {
    #[must_use]
    pub fn max_orb(&self, a: ChartPoint, b: ChartPoint, aspect: AspectType) -> f64 {
        if !aspect.is_major() {
            return self.minor;
        }
        let is_conj_opp = matches!(aspect, AspectType::Conjunction | AspectType::Opposition);
        let involves_luminary =
            a.orb_tier() == BodyOrbTier::Luminary || b.orb_tier() == BodyOrbTier::Luminary;
        if is_conj_opp && involves_luminary {
            self.luminary_conjunction_opposition
        } else {
            self.major
        }
    }
}

/// Classical 8-phase Secondary Progressed Lunation Cycle (`(P.Moon - P.Sun) mod 360°`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressedLunarPhase {
    New,
    Crescent,
    FirstQuarter,
    Gibbous,
    Full,
    Disseminating,
    LastQuarter,
    Balsamic,
}

impl ProgressedLunarPhase {
    /// Classify a progressed lunar elongation in `[0, 360)` into its exact 45° lunation phase.
    #[must_use]
    pub fn from_elongation(elongation_deg: f64) -> Self {
        let e = normalize_deg(elongation_deg);
        if e < 45.0 {
            Self::New
        } else if e < 90.0 {
            Self::Crescent
        } else if e < 135.0 {
            Self::FirstQuarter
        } else if e < 180.0 {
            Self::Gibbous
        } else if e < 225.0 {
            Self::Full
        } else if e < 270.0 {
            Self::Disseminating
        } else if e < 315.0 {
            Self::LastQuarter
        } else {
            Self::Balsamic
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::New => "Progressed New Moon (0°–45°)",
            Self::Crescent => "Progressed Crescent Moon (45°–90°)",
            Self::FirstQuarter => "Progressed First Quarter (90°–135°)",
            Self::Gibbous => "Progressed Gibbous Moon (135°–180°)",
            Self::Full => "Progressed Full Moon (180°–225°)",
            Self::Disseminating => "Progressed Disseminating Moon (225°–270°)",
            Self::LastQuarter => "Progressed Last Quarter (270°–315°)",
            Self::Balsamic => "Progressed Balsamic Moon (315°–360°)",
        }
    }
}

/// Summary of the active ~29.5-year Secondary Progressed Lunation Cycle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressedLunarPhaseInfo {
    pub phase: ProgressedLunarPhase,
    pub label: String,
    /// Exact elongation `(progressed_moon - progressed_sun) mod 360°`.
    pub elongation_degrees: f64,
}

/// Request payload for computing deterministic Secondary Progressions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressionRequest {
    pub natal: NatalChartRequest,
    /// Target local date, time, and IANA timezone for which to compute the progressed chart.
    pub target_time: LocalBirthInput,
    #[serde(default)]
    pub progression_orbs: ProgressionOrbTable,
}

/// A single secondary-progressed planet/point placement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressedPlacement {
    pub point: ChartPoint,
    pub name: String,
    pub longitude: f64,
    pub latitude: f64,
    /// Progressed speed in degrees per ephemeris day (= degrees per tropical year).
    pub speed_longitude: f64,
    pub is_retrograde: bool,
    pub motion: MotionStatus,
    pub zodiac: ZodiacPosition,
    pub formatted_position: String,
    /// Natal house (`1..=12`) occupied by this progressed body (`None` if unknown birth time).
    pub natal_house: Option<u8>,
    /// Progressed house (`1..=12`) occupied by this progressed body (`None` if unknown birth time).
    pub progressed_house: Option<u8>,
    /// `true` when the progressed body has entered a different zodiac sign from its natal sign.
    pub sign_changed: bool,
    /// `true` when retrograde/direct direction reversed compared to natal motion.
    pub motion_changed: bool,
}

/// An active aspect between a progressed point and a natal point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressedAspect {
    pub progressed_point: ChartPoint,
    pub natal_point: ChartPoint,
    pub aspect: AspectType,
    pub nature: AspectNature,
    pub exact_angle: f64,
    pub separation: f64,
    pub orb: f64,
    pub max_orb: f64,
    pub motion: AspectMotion,
    /// `true` when `orb <= 0.5°` (peak developmental trigger).
    pub is_exact_peak: bool,
}

/// An active aspect between two progressed bodies (e.g. Progressed New Moon or Full Moon).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressedToProgressedAspect {
    pub body_a: ChartPoint,
    pub body_b: ChartPoint,
    pub aspect: AspectType,
    pub nature: AspectNature,
    pub exact_angle: f64,
    pub separation: f64,
    pub orb: f64,
    pub max_orb: f64,
    pub motion: AspectMotion,
    pub is_exact_peak: bool,
}

/// Complete deterministic Secondary Progressions chart payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressedChart {
    pub natal: NatalChart,
    pub target_time: ResolvedTime,
    /// Exact elapsed age in tropical years (`(jd_target - jd_natal) / 365.24219878`).
    pub age_years: f64,
    /// Exact day-for-a-year ephemeris Julian Day (UT) (`jd_natal + age_years`).
    pub progressed_julian_day_ut: f64,
    /// Naibod-progressed ARMC (`None` when natal birth time is unknown).
    pub progressed_armc: Option<f64>,
    /// Naibod-progressed ASC/MC/DSC/IC/Vertex (`None` when natal birth time is unknown).
    pub progressed_angles: Option<ChartAngles>,
    /// Naibod-progressed house cusps (`None` when natal birth time is unknown).
    pub progressed_houses: Option<HouseCusps>,
    pub lunar_phase: ProgressedLunarPhaseInfo,
    pub placements: Vec<ProgressedPlacement>,
    /// Active Progressed-to-Natal aspects sorted deterministically by ascending orb.
    pub aspects_to_natal: Vec<ProgressedAspect>,
    /// Active Progressed-to-Progressed internal aspects sorted deterministically by ascending orb.
    pub progressed_aspects: Vec<ProgressedToProgressedAspect>,
    pub exact_peak_count: usize,
    pub sign_change_count: usize,
    pub motion_change_count: usize,
    pub warnings: Vec<ChartWarning>,
}

/// Compute a deterministic Secondary Progressions chart ("day-for-a-year", Naibod-in-RA angles).
pub fn compute_secondary_progressions(
    engine: &EphemerisEngine,
    request: &ProgressionRequest,
) -> Result<ProgressedChart, ChartError> {
    let natal = compute_natal_chart(engine, &request.natal)?;
    let target_time = resolve_birth_time(&request.target_time)?;

    let delta_days = target_time.julian_day_ut - natal.time.julian_day_ut;
    if delta_days < -1e-6 {
        return Err(ChartError::TargetBeforeBirth {
            target_utc: target_time.utc_timestamp,
            birth_utc: natal.time.utc_timestamp,
        });
    }
    let age_years = (delta_days / TROPICAL_YEAR_DAYS).max(0.0);
    let progressed_julian_day_ut = natal.time.julian_day_ut + age_years;

    let mut warnings = natal.warnings.clone();
    for w in &target_time.warnings {
        warnings.push(ChartWarning::Time(w.clone()));
    }

    // Naibod-in-RA progressed angles & houses when natal birth time is known.
    let (progressed_armc, progressed_houses, progressed_angles) = match natal.houses.as_ref() {
        Some(nh) => {
            let p_armc = normalize_deg(nh.armc + age_years * NAIBOD_RATE_DEG_PER_YEAR);
            let p_houses = engine.calc_houses_from_armc(
                progressed_julian_day_ut,
                p_armc,
                natal.meta.latitude,
                request.natal.options.house_system,
                natal.meta.zodiac_mode,
                request.natal.options.polar_fallback,
            )?;
            let p_angles = ChartAngles {
                ascendant: AnglePoint::from_longitude(p_houses.ascendant),
                midheaven: AnglePoint::from_longitude(p_houses.midheaven),
                descendant: AnglePoint::from_longitude(p_houses.descendant),
                imum_coeli: AnglePoint::from_longitude(p_houses.imum_coeli),
                armc: p_houses.armc,
                vertex: AnglePoint::from_longitude(p_houses.vertex),
            };
            (Some(p_armc), Some(p_houses), Some(p_angles))
        }
        None => (None, None, None),
    };

    let natal_lookup: BTreeMap<ChartPoint, (crate::math::ZodiacSign, bool)> = natal
        .placements
        .iter()
        .map(|p| (p.point, (p.zodiac.sign, p.is_retrograde)))
        .collect();

    let node_body = request.natal.options.node_mode.to_celestial_body();
    let ordered_bodies: [(ChartPoint, CelestialBody); 12] = [
        (ChartPoint::Sun, CelestialBody::Sun),
        (ChartPoint::Moon, CelestialBody::Moon),
        (ChartPoint::Mercury, CelestialBody::Mercury),
        (ChartPoint::Venus, CelestialBody::Venus),
        (ChartPoint::Mars, CelestialBody::Mars),
        (ChartPoint::Jupiter, CelestialBody::Jupiter),
        (ChartPoint::Saturn, CelestialBody::Saturn),
        (ChartPoint::Uranus, CelestialBody::Uranus),
        (ChartPoint::Neptune, CelestialBody::Neptune),
        (ChartPoint::Pluto, CelestialBody::Pluto),
        (ChartPoint::NorthNode, node_body),
        (ChartPoint::Chiron, CelestialBody::Chiron),
    ];

    let mut placements = Vec::with_capacity(ordered_bodies.len());
    let mut p_sun_lon = 0.0;
    let mut p_moon_lon = 0.0;

    for (point, body) in ordered_bodies {
        let pos = engine.calc_body(progressed_julian_day_ut, body, natal.meta.zodiac_mode)?;
        if point == ChartPoint::Sun {
            p_sun_lon = pos.longitude;
        } else if point == ChartPoint::Moon {
            p_moon_lon = pos.longitude;
        }

        let natal_house = natal
            .houses
            .as_ref()
            .map(|h| assign_house(pos.longitude, &h.cusps));
        let progressed_house = progressed_houses
            .as_ref()
            .map(|h| assign_house(pos.longitude, &h.cusps));

        let (sign_changed, motion_changed) = match natal_lookup.get(&point) {
            Some(&(n_sign, n_rx)) => (pos.zodiac.sign != n_sign, pos.is_retrograde != n_rx),
            None => (false, false),
        };

        let name = if point == ChartPoint::NorthNode {
            format!("North Node ({})", body.display_name())
        } else {
            point.display_name().to_string()
        };

        placements.push(ProgressedPlacement {
            point,
            name,
            longitude: pos.longitude,
            latitude: pos.latitude,
            speed_longitude: pos.speed_longitude,
            is_retrograde: pos.is_retrograde,
            motion: pos.motion,
            zodiac: pos.zodiac,
            formatted_position: pos.zodiac.formatted(),
            natal_house,
            progressed_house,
            sign_changed,
            motion_changed,
        });
    }

    let elongation_degrees = normalize_deg(p_moon_lon - p_sun_lon);
    let phase = ProgressedLunarPhase::from_elongation(elongation_degrees);
    let lunar_phase = ProgressedLunarPhaseInfo {
        phase,
        label: phase.label().to_string(),
        elongation_degrees,
    };

    // Build progressed points list (planets + progressed ASC/MC when birth time is known).
    let mut progressed_points: Vec<(ChartPoint, f64, f64)> = placements
        .iter()
        .map(|p| (p.point, p.longitude, p.speed_longitude))
        .collect();
    if let Some(ref pa) = progressed_angles {
        progressed_points.push((
            ChartPoint::Ascendant,
            pa.ascendant.longitude,
            NAIBOD_RATE_DEG_PER_YEAR,
        ));
        progressed_points.push((
            ChartPoint::Midheaven,
            pa.midheaven.longitude,
            NAIBOD_RATE_DEG_PER_YEAR,
        ));
    }

    // Build natal targets list (placements + natal ASC/MC when birth time is known).
    let mut natal_targets: Vec<(ChartPoint, f64)> = natal
        .placements
        .iter()
        .map(|p| (p.point, p.longitude))
        .collect();
    if let Some(ref na) = natal.angles {
        natal_targets.push((ChartPoint::Ascendant, na.ascendant.longitude));
        natal_targets.push((ChartPoint::Midheaven, na.midheaven.longitude));
    }

    let aspect_list: &[AspectType] = if request.natal.options.include_minor_aspects {
        &AspectType::ALL
    } else {
        &AspectType::MAJOR
    };

    // 1. Progressed-to-Natal cross-aspects.
    let mut aspects_to_natal = Vec::new();
    for &(pp, p_lon, p_speed) in &progressed_points {
        for &(np, n_lon) in &natal_targets {
            let separation = angular_distance(p_lon, n_lon);
            let mut best: Option<ProgressedAspect> = None;

            for &aspect in aspect_list {
                let target = aspect.exact_angle();
                let orb = (separation - target).abs();
                let max_orb = request.progression_orbs.max_orb(pp, np, aspect);
                if orb <= max_orb && best.as_ref().is_none_or(|prev| orb < prev.orb) {
                    let motion = classify_aspect_motion(p_lon, p_speed, n_lon, 0.0, target);
                    best = Some(ProgressedAspect {
                        progressed_point: pp,
                        natal_point: np,
                        aspect,
                        nature: aspect.nature(),
                        exact_angle: target,
                        separation,
                        orb,
                        max_orb,
                        motion,
                        is_exact_peak: orb <= EXACT_PROGRESSION_ORB_DEGREES,
                    });
                }
            }

            if let Some(found) = best {
                aspects_to_natal.push(found);
            }
        }
    }

    aspects_to_natal.sort_by(|lhs, rhs| {
        lhs.orb
            .total_cmp(&rhs.orb)
            .then_with(|| lhs.progressed_point.cmp(&rhs.progressed_point))
            .then_with(|| lhs.natal_point.cmp(&rhs.natal_point))
    });

    // 2. Progressed-to-Progressed internal aspects (planets & angles).
    let mut progressed_aspects = Vec::new();
    for i in 0..progressed_points.len() {
        let (pa, lon_a, spd_a) = progressed_points[i];
        for &(pb, lon_b, spd_b) in &progressed_points[(i + 1)..] {
            if matches!(pa, ChartPoint::Ascendant | ChartPoint::Midheaven)
                && matches!(pb, ChartPoint::Ascendant | ChartPoint::Midheaven)
            {
                continue;
            }
            let separation = angular_distance(lon_a, lon_b);
            let mut best: Option<ProgressedToProgressedAspect> = None;

            for &aspect in aspect_list {
                let target = aspect.exact_angle();
                let orb = (separation - target).abs();
                let max_orb = request.progression_orbs.max_orb(pa, pb, aspect);
                if orb <= max_orb && best.as_ref().is_none_or(|prev| orb < prev.orb) {
                    let motion = classify_aspect_motion(lon_a, spd_a, lon_b, spd_b, target);
                    best = Some(ProgressedToProgressedAspect {
                        body_a: pa,
                        body_b: pb,
                        aspect,
                        nature: aspect.nature(),
                        exact_angle: target,
                        separation,
                        orb,
                        max_orb,
                        motion,
                        is_exact_peak: orb <= EXACT_PROGRESSION_ORB_DEGREES,
                    });
                }
            }

            if let Some(found) = best {
                progressed_aspects.push(found);
            }
        }
    }

    progressed_aspects.sort_by(|lhs, rhs| {
        lhs.orb
            .total_cmp(&rhs.orb)
            .then_with(|| lhs.body_a.cmp(&rhs.body_a))
            .then_with(|| lhs.body_b.cmp(&rhs.body_b))
    });

    let exact_peak_count = aspects_to_natal.iter().filter(|a| a.is_exact_peak).count();
    let sign_change_count = placements.iter().filter(|p| p.sign_changed).count();
    let motion_change_count = placements.iter().filter(|p| p.motion_changed).count();

    Ok(ProgressedChart {
        natal,
        target_time,
        age_years,
        progressed_julian_day_ut,
        progressed_armc,
        progressed_angles,
        progressed_houses,
        lunar_phase,
        placements,
        aspects_to_natal,
        progressed_aspects,
        exact_peak_count,
        sign_change_count,
        motion_change_count,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progressed_lunar_phase_classifies_all_eight_octants() {
        assert_eq!(
            ProgressedLunarPhase::from_elongation(10.0),
            ProgressedLunarPhase::New
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(60.0),
            ProgressedLunarPhase::Crescent
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(95.0),
            ProgressedLunarPhase::FirstQuarter
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(150.0),
            ProgressedLunarPhase::Gibbous
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(182.0),
            ProgressedLunarPhase::Full
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(240.0),
            ProgressedLunarPhase::Disseminating
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(280.0),
            ProgressedLunarPhase::LastQuarter
        );
        assert_eq!(
            ProgressedLunarPhase::from_elongation(355.0),
            ProgressedLunarPhase::Balsamic
        );
    }

    #[test]
    fn progression_orb_table_gives_wider_orb_to_luminary_conjunctions() {
        let orbs = ProgressionOrbTable::default();
        assert!(
            orbs.max_orb(ChartPoint::Moon, ChartPoint::Sun, AspectType::Conjunction)
                > orbs.max_orb(ChartPoint::Mercury, ChartPoint::Venus, AspectType::Trine)
        );
        assert!(
            orbs.max_orb(ChartPoint::Sun, ChartPoint::Mars, AspectType::Square)
                > orbs.max_orb(ChartPoint::Sun, ChartPoint::Mars, AspectType::Quincunx)
        );
    }
}
