// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic pairwise aspect matrix with exact orb and applying/separating detection (FR-006).

use crate::astrology::config::{AspectNature, AspectType, ChartPoint, OrbTable};
use crate::math::{angular_distance, signed_angle_diff};
use serde::{Deserialize, Serialize};

/// Threshold below which an orb is treated as instantaneously exact (0.036").
const EXACT_ORB_EPSILON: f64 = 1e-5;

/// Threshold below which relative daily speed is treated as stationary (`0.000001°/day`).
const RELATIVE_SPEED_EPSILON: f64 = 1e-6;

/// Motion state of an aspect computed strictly from relative longitudinal speeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectMotion {
    /// Orb is shrinking toward exactness as time advances forward.
    Applying,
    /// Orb is widening away from exactness as time advances forward.
    Separating,
    /// Instantaneously exact (`orb < 1e-5°`) or zero relative longitudinal velocity.
    Exact,
}

/// Minimal kinematics input required for a point to participate in pairwise aspects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AspectBodyInput {
    pub point: ChartPoint,
    /// Ecliptic longitude in `[0.0, 360.0)`.
    pub longitude: f64,
    /// Longitudinal speed in degrees/day (`0.0` for fixed natal angles such as ASC/MC/POF).
    pub speed_longitude: f64,
}

/// A single detected pairwise aspect in the natal chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartAspect {
    pub body_a: ChartPoint,
    pub body_b: ChartPoint,
    pub aspect: AspectType,
    pub nature: AspectNature,
    /// Target exact angle in degrees (`0`, `60`, `90`, `120`, `180`, etc.).
    pub exact_angle: f64,
    /// Actual shortest ecliptic separation between `body_a` and `body_b` in `[0.0, 180.0]`.
    pub separation: f64,
    /// Unsigned deviation `|separation - exact_angle|` in degrees.
    pub orb: f64,
    /// Maximum allowed orb from the active [`OrbTable`] for this pair and aspect.
    pub max_orb: f64,
    /// Whether the aspect is applying, separating, or instantaneously exact.
    pub motion: AspectMotion,
}

/// Determine whether an aspect at `target_angle` between two bodies is applying, separating,
/// or exact using the exact analytical derivative of `orb(t) = |d(t) - target_angle|`.
///
/// Derivation:
/// - Let `delta = signed_angle_diff(lon_a, lon_b)` in `[-180°, 180°)`.
/// - Separation `d = |delta|`, relative velocity `v_rel = speed_a - speed_b`.
/// - `d'(t) = sign(delta) * v_rel`.
/// - If `d > target_angle`, orb shrinks (applying) iff `d'(t) < 0`.
/// - If `d < target_angle`, orb shrinks (applying) iff `d'(t) > 0`.
///
/// Symmetric under swapping `(a, b)`, handles `0° Aries` wraparound and retrograde motion.
#[must_use]
pub fn classify_aspect_motion(
    lon_a: f64,
    speed_a: f64,
    lon_b: f64,
    speed_b: f64,
    target_angle: f64,
) -> AspectMotion {
    let delta = signed_angle_diff(lon_a, lon_b);
    let separation = delta.abs();
    let orb = (separation - target_angle).abs();

    if orb < EXACT_ORB_EPSILON {
        return AspectMotion::Exact;
    }

    let v_rel = speed_a - speed_b;
    if v_rel.abs() < RELATIVE_SPEED_EPSILON {
        return AspectMotion::Exact;
    }

    let sign_delta = if delta > 0.0 { 1.0 } else { -1.0 };
    let d_sep_dt = sign_delta * v_rel;

    let d_orb_dt = if separation > target_angle {
        d_sep_dt
    } else {
        -d_sep_dt
    };

    if d_orb_dt < 0.0 {
        AspectMotion::Applying
    } else if d_orb_dt > 0.0 {
        AspectMotion::Separating
    } else {
        AspectMotion::Exact
    }
}

/// Compute the complete pairwise aspect list for `bodies` using `orb_table`.
///
/// - When `include_minor` is `false`, evaluates the 5 Ptolemaic major aspects (`0°`, `60°`,
///   `90°`, `120°`, `180°`). When `true`, evaluates all 10 aspects in [`AspectType::ALL`].
/// - Skips the geometric coordinate-frame pair `(Ascendant, Midheaven)`.
/// - Returns aspects sorted deterministically by `(orb ascending, body_a, body_b)` so the
///   tightest, most influential aspects appear first (FR-008).
#[must_use]
pub fn compute_aspects(
    bodies: &[AspectBodyInput],
    orb_table: &OrbTable,
    include_minor: bool,
) -> Vec<ChartAspect> {
    let aspect_list: &[AspectType] = if include_minor {
        &AspectType::ALL
    } else {
        &AspectType::MAJOR
    };

    let mut results = Vec::new();

    for i in 0..bodies.len() {
        for j in (i + 1)..bodies.len() {
            let a = bodies[i];
            let b = bodies[j];

            if is_skipped_angle_pair(a.point, b.point) {
                continue;
            }

            let separation = angular_distance(a.longitude, b.longitude);

            let mut best_match: Option<ChartAspect> = None;
            for &aspect in aspect_list {
                let target = aspect.exact_angle();
                let orb = (separation - target).abs();
                let max_orb = orb_table.max_orb(a.point, b.point, aspect);

                if orb <= max_orb {
                    let is_tighter = best_match.as_ref().is_none_or(|prev| orb < prev.orb);
                    if is_tighter {
                        let motion = classify_aspect_motion(
                            a.longitude,
                            a.speed_longitude,
                            b.longitude,
                            b.speed_longitude,
                            target,
                        );
                        best_match = Some(ChartAspect {
                            body_a: a.point,
                            body_b: b.point,
                            aspect,
                            nature: aspect.nature(),
                            exact_angle: target,
                            separation,
                            orb,
                            max_orb,
                            motion,
                        });
                    }
                }
            }

            if let Some(found) = best_match {
                results.push(found);
            }
        }
    }

    results.sort_by(|lhs, rhs| {
        lhs.orb
            .total_cmp(&rhs.orb)
            .then_with(|| lhs.body_a.cmp(&rhs.body_a))
            .then_with(|| lhs.body_b.cmp(&rhs.body_b))
    });

    results
}

const fn is_skipped_angle_pair(a: ChartPoint, b: ChartPoint) -> bool {
    matches!(
        (a, b),
        (ChartPoint::Ascendant, ChartPoint::Midheaven)
            | (ChartPoint::Midheaven, ChartPoint::Ascendant)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conjunction_applying_and_separating_direct_and_retrograde() {
        // Direct faster Moon (5°, +13°/d) catching up to Sun (10°, +1°/d) -> Applying
        assert_eq!(
            classify_aspect_motion(10.0, 1.0, 5.0, 13.0, 0.0),
            AspectMotion::Applying
        );
        // Symmetry check when swapping A and B
        assert_eq!(
            classify_aspect_motion(5.0, 13.0, 10.0, 1.0, 0.0),
            AspectMotion::Applying
        );
        // Moon passed Sun (15°, +13°/d vs 10°, +1°/d) -> Separating
        assert_eq!(
            classify_aspect_motion(10.0, 1.0, 15.0, 13.0, 0.0),
            AspectMotion::Separating
        );
        // Retrograde Mercury (15°, -1°/d) moving back toward direct Sun (10°, +1°/d) -> Applying
        assert_eq!(
            classify_aspect_motion(10.0, 1.0, 15.0, -1.0, 0.0),
            AspectMotion::Applying
        );
        // Across 0° Aries: Moon at 358° (+13°/d) catching up to Sun at 1° (+1°/d) -> Applying
        assert_eq!(
            classify_aspect_motion(1.0, 1.0, 358.0, 13.0, 0.0),
            AspectMotion::Applying
        );
    }

    #[test]
    fn opposition_and_square_applying_and_separating() {
        // Sun 0° (+1), Moon 175° (+13): separation 175° growing toward 180° -> Applying
        assert_eq!(
            classify_aspect_motion(0.0, 1.0, 175.0, 13.0, 180.0),
            AspectMotion::Applying
        );
        // Sun 0° (+1), Moon 185° (+13): separation 175° shrinking away from 180° -> Separating
        assert_eq!(
            classify_aspect_motion(0.0, 1.0, 185.0, 13.0, 180.0),
            AspectMotion::Separating
        );
        // Sun 0° (+1), Moon 85° (+13): separation 85° growing toward 90° -> Applying
        assert_eq!(
            classify_aspect_motion(0.0, 1.0, 85.0, 13.0, 90.0),
            AspectMotion::Applying
        );
        // Sun 0° (+1), Moon 95° (+13): separation 95° growing away from 90° -> Separating
        assert_eq!(
            classify_aspect_motion(0.0, 1.0, 95.0, 13.0, 90.0),
            AspectMotion::Separating
        );
        // Exact aspect -> Exact
        assert_eq!(
            classify_aspect_motion(10.0, 1.0, 130.0, 0.2, 120.0),
            AspectMotion::Exact
        );
    }

    #[test]
    fn orb_tiers_enforce_wider_luminary_and_tighter_outer_orbs() {
        let orbs = OrbTable::default();
        // 6.5° conjunction: allowed for Sun-Pluto (luminary max 8°), rejected for Uranus-Pluto (outer max 5°)
        let inputs = [
            AspectBodyInput {
                point: ChartPoint::Sun,
                longitude: 100.0,
                speed_longitude: 1.0,
            },
            AspectBodyInput {
                point: ChartPoint::Uranus,
                longitude: 100.0,
                speed_longitude: 0.05,
            },
            AspectBodyInput {
                point: ChartPoint::Pluto,
                longitude: 106.5,
                speed_longitude: 0.02,
            },
        ];

        let aspects = compute_aspects(&inputs, &orbs, false);
        assert!(aspects.iter().any(|a| {
            a.body_a == ChartPoint::Sun
                && a.body_b == ChartPoint::Pluto
                && a.aspect == AspectType::Conjunction
        }));
        assert!(
            !aspects
                .iter()
                .any(|a| { a.body_a == ChartPoint::Uranus && a.body_b == ChartPoint::Pluto })
        );
    }

    #[test]
    fn skips_asc_mc_pair_and_sorts_by_tightest_orb() {
        let orbs = OrbTable::default();
        let inputs = [
            AspectBodyInput {
                point: ChartPoint::Sun,
                longitude: 10.0,
                speed_longitude: 1.0,
            },
            AspectBodyInput {
                point: ChartPoint::Moon,
                longitude: 132.0, // Trine orb 2.0°
                speed_longitude: 12.0,
            },
            AspectBodyInput {
                point: ChartPoint::Ascendant,
                longitude: 10.5, // Conjunct Sun orb 0.5°
                speed_longitude: 0.0,
            },
            AspectBodyInput {
                point: ChartPoint::Midheaven,
                longitude: 100.5, // 90° from ASC (must be skipped), Square Sun orb 0.5°
                speed_longitude: 0.0,
            },
        ];
        let aspects = compute_aspects(&inputs, &orbs, false);
        assert!(!aspects.iter().any(|a| {
            (a.body_a == ChartPoint::Ascendant && a.body_b == ChartPoint::Midheaven)
                || (a.body_a == ChartPoint::Midheaven && a.body_b == ChartPoint::Ascendant)
        }));
        // Tightest orbs (0.5°) must precede wider orb (2.0°).
        assert!(aspects.len() >= 3);
        assert!(aspects[0].orb <= aspects[1].orb);
        assert!(aspects[1].orb <= aspects[2].orb);
    }
}
