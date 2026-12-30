// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic planetary transits calculation engine (Phase 6 — Module 1).
//!
//! Computes exact geocentric transit positions for any target instant in `[1800, 2399]`
//! against a computed [`NatalChart`], assigns each transiting body to its transited natal
//! house (when birth time is known), and builds the transit-to-natal cross-aspect matrix
//! with exact applying/separating classification (handling direct, retrograde, and
//! `0° Aries` wraparound passes).

use crate::astrology::aspects::{AspectMotion, classify_aspect_motion};
use crate::astrology::config::{AspectNature, AspectType, BodyOrbTier, ChartPoint};
use crate::astrology::houses::assign_house;
use crate::astrology::{
    ChartError, ChartWarning, NatalChart, NatalChartRequest, compute_natal_chart,
};
use crate::ephemeris::{CelestialBody, EphemerisEngine, MotionStatus};
use crate::math::{ZodiacPosition, angular_distance};
use crate::time::{LocalBirthInput, ResolvedTime, resolve_birth_time};
use serde::{Deserialize, Serialize};

/// Threshold (`<= 1.0°`) marking a transit aspect as peak intensity.
pub const PEAK_TRANSIT_ORB_DEGREES: f64 = 1.0;

/// Explicit, auditable orb table specifically tightened for planetary transits.
///
/// Transits use narrower orbs than natal charts so only genuinely active influences appear.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitOrbTable {
    /// Major hard/conjunction/trine orb (`0°`, `90°`, `120°`, `180°`) for fast transiting bodies (`Sun..=Mars`).
    pub fast_major: f64,
    /// Sextile (`60°`) orb for fast transiting bodies (`Sun..=Mars`).
    pub fast_sextile: f64,
    /// Major orb (`0°`, `90°`, `120°`, `180°`) for social & outer transiting bodies (`Jupiter..=Pluto`).
    pub slow_major: f64,
    /// Sextile (`60°`) orb for social & outer transiting bodies (`Jupiter..=Pluto`).
    pub slow_sextile: f64,
    /// Major orb for transiting points (`NorthNode`, `Chiron`).
    pub point_major: f64,
    /// Sextile orb for transiting points (`NorthNode`, `Chiron`).
    pub point_sextile: f64,
    /// Optional minor transit aspects (`30°`, `45°`, `72°`, `135°`, `150°`).
    pub minor: f64,
}

impl Default for TransitOrbTable {
    fn default() -> Self {
        Self {
            fast_major: 3.0,
            fast_sextile: 2.0,
            slow_major: 2.0,
            slow_sextile: 1.5,
            point_major: 1.5,
            point_sextile: 1.0,
            minor: 1.0,
        }
    }
}

impl TransitOrbTable {
    /// Maximum allowed orb (degrees) for a transiting body forming `aspect` to a natal point.
    #[must_use]
    pub fn max_orb(&self, transit_body: ChartPoint, aspect: AspectType) -> f64 {
        if !aspect.is_major() {
            return self.minor;
        }
        let is_sextile = aspect == AspectType::Sextile;
        match transit_body.orb_tier() {
            BodyOrbTier::Luminary | BodyOrbTier::Personal => {
                if is_sextile {
                    self.fast_sextile
                } else {
                    self.fast_major
                }
            }
            BodyOrbTier::Social | BodyOrbTier::Outer => {
                if is_sextile {
                    self.slow_sextile
                } else {
                    self.slow_major
                }
            }
            BodyOrbTier::Point | BodyOrbTier::Angle => {
                if is_sextile {
                    self.point_sextile
                } else {
                    self.point_major
                }
            }
        }
    }
}

/// Request payload for computing deterministic transits against a natal birth chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitChartRequest {
    pub natal: NatalChartRequest,
    /// Target local date, time, and IANA timezone for the transiting sky.
    pub transit_time: LocalBirthInput,
    #[serde(default)]
    pub transit_orbs: TransitOrbTable,
}

/// A single transiting body's position overlaid onto the natal chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitPlacement {
    pub point: ChartPoint,
    pub name: String,
    pub longitude: f64,
    pub latitude: f64,
    pub speed_longitude: f64,
    pub is_retrograde: bool,
    pub motion: MotionStatus,
    pub zodiac: ZodiacPosition,
    pub formatted_position: String,
    /// Natal house (`1..=12`) currently being transited, or `None` when natal birth time is unknown.
    pub natal_house: Option<u8>,
}

/// A single active aspect between a moving transiting body and a fixed natal chart point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitAspect {
    pub transit_body: ChartPoint,
    pub natal_point: ChartPoint,
    pub aspect: AspectType,
    pub nature: AspectNature,
    pub exact_angle: f64,
    pub separation: f64,
    pub orb: f64,
    pub max_orb: f64,
    /// Strictly computed from `transit_body.speed_longitude` relative to fixed natal speed `0.0`.
    pub motion: AspectMotion,
    /// `true` when `orb <= 1.0°` (peak transit intensity).
    pub is_peak_intensity: bool,
}

/// Complete deterministic transit calculation output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitChart {
    pub natal: NatalChart,
    pub transit_time: ResolvedTime,
    pub transit_placements: Vec<TransitPlacement>,
    pub aspects: Vec<TransitAspect>,
    pub peak_aspect_count: usize,
    pub warnings: Vec<ChartWarning>,
}

/// Compute a complete deterministic [`TransitChart`] against a natal chart.
pub fn compute_transit_chart(
    engine: &EphemerisEngine,
    request: &TransitChartRequest,
) -> Result<TransitChart, ChartError> {
    let natal = compute_natal_chart(engine, &request.natal)?;
    let transit_time = resolve_birth_time(&request.transit_time)?;

    let mut warnings = natal.warnings.clone();
    for tw in &transit_time.warnings {
        warnings.push(ChartWarning::Time(tw.clone()));
    }

    let raw_transit = engine.calc_all_bodies(
        transit_time.julian_day_ut,
        request.natal.options.zodiac_mode,
    )?;
    let active_node = request.natal.options.node_mode.to_celestial_body();

    let mut transit_placements = Vec::with_capacity(12);
    for pos in &raw_transit {
        if matches!(pos.body, CelestialBody::MeanNode | CelestialBody::TrueNode)
            && pos.body != active_node
        {
            continue;
        }
        let point = ChartPoint::from_celestial_body(pos.body);
        let natal_house = natal
            .houses
            .as_ref()
            .map(|h| assign_house(pos.longitude, &h.cusps));

        transit_placements.push(TransitPlacement {
            point,
            name: point.display_name().to_string(),
            longitude: pos.longitude,
            latitude: pos.latitude,
            speed_longitude: pos.speed_longitude,
            is_retrograde: pos.is_retrograde,
            motion: pos.motion,
            zodiac: pos.zodiac,
            formatted_position: pos.zodiac.formatted(),
            natal_house,
        });
    }

    // Collect fixed natal targets (all natal placements + ASC & MC when birth time is known).
    let mut natal_targets: Vec<(ChartPoint, f64)> = natal
        .placements
        .iter()
        .map(|p| (p.point, p.longitude))
        .collect();
    if let Some(ref angles) = natal.angles {
        natal_targets.push((ChartPoint::Ascendant, angles.ascendant.longitude));
        natal_targets.push((ChartPoint::Midheaven, angles.midheaven.longitude));
    }

    let aspect_list: &[AspectType] = if request.natal.options.include_minor_aspects {
        &AspectType::ALL
    } else {
        &AspectType::MAJOR
    };

    let mut aspects = Vec::new();
    for t in &transit_placements {
        for &(natal_point, natal_lon) in &natal_targets {
            let separation = angular_distance(t.longitude, natal_lon);
            let mut best: Option<TransitAspect> = None;

            for &aspect in aspect_list {
                let target = aspect.exact_angle();
                let orb = (separation - target).abs();
                let max_orb = request.transit_orbs.max_orb(t.point, aspect);
                if orb <= max_orb && best.as_ref().is_none_or(|prev| orb < prev.orb) {
                    // Natal point is fixed in time (speed = 0.0); only transiting body moves.
                    let motion = classify_aspect_motion(
                        t.longitude,
                        t.speed_longitude,
                        natal_lon,
                        0.0,
                        target,
                    );
                    best = Some(TransitAspect {
                        transit_body: t.point,
                        natal_point,
                        aspect,
                        nature: aspect.nature(),
                        exact_angle: target,
                        separation,
                        orb,
                        max_orb,
                        motion,
                        is_peak_intensity: orb <= PEAK_TRANSIT_ORB_DEGREES,
                    });
                }
            }

            if let Some(found) = best {
                aspects.push(found);
            }
        }
    }

    aspects.sort_by(|lhs, rhs| {
        lhs.orb
            .total_cmp(&rhs.orb)
            .then_with(|| lhs.transit_body.cmp(&rhs.transit_body))
            .then_with(|| lhs.natal_point.cmp(&rhs.natal_point))
    });

    let peak_aspect_count = aspects.iter().filter(|a| a.is_peak_intensity).count();

    Ok(TransitChart {
        natal,
        transit_time,
        transit_placements,
        aspects,
        peak_aspect_count,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrograde_transit_approaching_natal_point_is_applying() {
        // Transiting Saturn retrograde at 11° Aries (-0.05°/d) approaching natal Sun at 10° Aries (0°/d)
        assert_eq!(
            classify_aspect_motion(11.0, -0.05, 10.0, 0.0, 0.0),
            AspectMotion::Applying
        );
        // Transiting Saturn retrograde at 9° Aries (-0.05°/d) moving away from natal Sun at 10° Aries
        assert_eq!(
            classify_aspect_motion(9.0, -0.05, 10.0, 0.0, 0.0),
            AspectMotion::Separating
        );
        // Transiting Mars direct at 359° Pisces (+0.7°/d) approaching natal Ascendant at 1° Aries
        assert_eq!(
            classify_aspect_motion(359.0, 0.7, 1.0, 0.0, 0.0),
            AspectMotion::Applying
        );
    }

    #[test]
    fn transit_orb_table_tighter_for_outer_planets_than_fast_planets() {
        let orbs = TransitOrbTable::default();
        assert!(
            orbs.max_orb(ChartPoint::Sun, AspectType::Conjunction)
                > orbs.max_orb(ChartPoint::Saturn, AspectType::Conjunction)
        );
        assert!(
            orbs.max_orb(ChartPoint::Saturn, AspectType::Square)
                > orbs.max_orb(ChartPoint::Chiron, AspectType::Square)
        );
    }
}
