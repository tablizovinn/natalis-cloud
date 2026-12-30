// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic synastry (inter-chart relationship comparison) engine (Phase 6 — Module 2).
//!
//! Compares two independently computed [`NatalChart`]s in the same zodiac frame:
//! - Mutual house overlays (`person_b` planets in `person_a`'s houses and vice versa,
//!   strictly omitted for any partner whose birth time is unknown)
//! - Complete inter-chart cross-aspect matrix using tightened auditable [`SynastryOrbTable`]
//! - Automatic **Double-Whammy** detection (`A.X` aspects `B.Y` AND `A.Y` aspects `B.X`)
//! - Summary counts of tight contacts (`<= 1.5°`), harmonious vs. challenging aspects

use crate::astrology::config::{AspectNature, AspectType, BodyOrbTier, ChartPoint, TierOrbs};
use crate::astrology::houses::assign_house;
use crate::astrology::{
    ChartError, ChartWarning, NatalChart, NatalChartRequest, compute_natal_chart,
};
use crate::ephemeris::EphemerisEngine;
use crate::math::angular_distance;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Orb threshold (`<= 1.5°`) marking a high-intensity tight synastry contact.
pub const TIGHT_SYNASTRY_ORB_DEGREES: f64 = 1.5;

/// Auditable orb table tightened for inter-chart synastry comparison.
///
/// Uses `max(orb(a), orb(b))` symmetrically across body tiers, tighter than single natal
/// charts so inter-chart reports focus on high-signal magnetic and friction contacts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynastryOrbTable {
    pub luminary: TierOrbs,
    pub personal: TierOrbs,
    pub social: TierOrbs,
    pub outer: TierOrbs,
    pub angle: TierOrbs,
    pub point: TierOrbs,
}

impl Default for SynastryOrbTable {
    fn default() -> Self {
        Self {
            luminary: TierOrbs {
                conjunction_opposition: 6.0,
                trine_square: 5.0,
                sextile: 4.0,
                quincunx: 2.0,
                minor: 1.5,
            },
            personal: TierOrbs {
                conjunction_opposition: 5.0,
                trine_square: 4.5,
                sextile: 3.5,
                quincunx: 2.0,
                minor: 1.5,
            },
            social: TierOrbs {
                conjunction_opposition: 4.5,
                trine_square: 4.0,
                sextile: 3.0,
                quincunx: 1.5,
                minor: 1.0,
            },
            outer: TierOrbs {
                conjunction_opposition: 3.5,
                trine_square: 3.0,
                sextile: 2.5,
                quincunx: 1.5,
                minor: 1.0,
            },
            angle: TierOrbs {
                conjunction_opposition: 5.0,
                trine_square: 4.0,
                sextile: 3.0,
                quincunx: 1.5,
                minor: 1.0,
            },
            point: TierOrbs {
                conjunction_opposition: 3.5,
                trine_square: 2.5,
                sextile: 2.0,
                quincunx: 1.5,
                minor: 1.0,
            },
        }
    }
}

impl SynastryOrbTable {
    #[must_use]
    pub const fn tier_for(&self, point: ChartPoint) -> TierOrbs {
        match point.orb_tier() {
            BodyOrbTier::Luminary => self.luminary,
            BodyOrbTier::Personal => self.personal,
            BodyOrbTier::Social => self.social,
            BodyOrbTier::Outer => self.outer,
            BodyOrbTier::Angle => self.angle,
            BodyOrbTier::Point => self.point,
        }
    }

    #[must_use]
    pub fn max_orb(&self, a: ChartPoint, b: ChartPoint, aspect: AspectType) -> f64 {
        self.tier_for(a)
            .for_aspect(aspect)
            .max(self.tier_for(b).for_aspect(aspect))
    }
}

/// Request payload for comparing two natal charts in synastry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynastryRequest {
    pub label_a: String,
    pub label_b: String,
    pub person_a: NatalChartRequest,
    pub person_b: NatalChartRequest,
    #[serde(default)]
    pub synastry_orbs: SynastryOrbTable,
}

/// Placement of one partner's body inside the other partner's natal house.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HouseOverlay {
    pub point: ChartPoint,
    pub name: String,
    pub formatted_position: String,
    pub house: u8,
}

/// A single cross-chart aspect between Person A's point and Person B's point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynastryAspect {
    pub point_a: ChartPoint,
    pub point_b: ChartPoint,
    pub aspect: AspectType,
    pub nature: AspectNature,
    pub exact_angle: f64,
    pub separation: f64,
    pub orb: f64,
    pub max_orb: f64,
    /// `true` when `orb <= 1.5°` (high-intensity magnetic/friction contact).
    pub is_tight: bool,
}

/// A mutual double-whammy where `(A's X aspects B's Y)` AND `(A's Y aspects B's X)` for `X != Y`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoubleWhammy {
    pub body_x: ChartPoint,
    pub body_y: ChartPoint,
    pub a_x_to_b_y_aspect: AspectType,
    pub a_x_to_b_y_orb: f64,
    pub a_y_to_b_x_aspect: AspectType,
    pub a_y_to_b_x_orb: f64,
}

/// Aggregated quantitative overview of the inter-chart synastry matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SynastrySummary {
    pub total_aspects: usize,
    pub tight_contacts: usize,
    pub conjunction_count: usize,
    pub harmonious_count: usize,
    pub challenging_count: usize,
    pub adjustment_count: usize,
    pub double_whammy_count: usize,
}

/// Complete deterministic synastry output comparing two natal birth charts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SynastryChart {
    pub label_a: String,
    pub label_b: String,
    pub chart_a: NatalChart,
    pub chart_b: NatalChart,
    /// Person B's planets placed in Person A's houses (`None` if Person A has unknown birth time).
    pub b_in_a_houses: Option<Vec<HouseOverlay>>,
    /// Person A's planets placed in Person B's houses (`None` if Person B has unknown birth time).
    pub a_in_b_houses: Option<Vec<HouseOverlay>>,
    /// All cross-aspects sorted deterministically by ascending orb.
    pub aspects: Vec<SynastryAspect>,
    /// Mutual double-whammies sorted by tightest combined orb.
    pub double_whammies: Vec<DoubleWhammy>,
    pub summary: SynastrySummary,
    pub warnings: Vec<ChartWarning>,
}

/// Compute a complete deterministic [`SynastryChart`] comparing `person_a` and `person_b`.
///
/// Aligns `person_b`'s zodiac mode and minor-aspect toggle to `person_a`'s options so both
/// charts are guaranteed to be compared in the exact same astronomical coordinate frame.
pub fn compute_synastry(
    engine: &EphemerisEngine,
    request: &SynastryRequest,
) -> Result<SynastryChart, ChartError> {
    let chart_a = compute_natal_chart(engine, &request.person_a)?;

    let mut req_b = request.person_b.clone();
    req_b.options.zodiac_mode = request.person_a.options.zodiac_mode;
    req_b.options.node_mode = request.person_a.options.node_mode;
    req_b.options.include_minor_aspects = request.person_a.options.include_minor_aspects;
    let chart_b = compute_natal_chart(engine, &req_b)?;

    let b_in_a_houses = chart_a.houses.as_ref().map(|ha| {
        chart_b
            .placements
            .iter()
            .map(|pb| HouseOverlay {
                point: pb.point,
                name: pb.name.clone(),
                formatted_position: pb.formatted_position.clone(),
                house: assign_house(pb.longitude, &ha.cusps),
            })
            .collect()
    });

    let a_in_b_houses = chart_b.houses.as_ref().map(|hb| {
        chart_a
            .placements
            .iter()
            .map(|pa| HouseOverlay {
                point: pa.point,
                name: pa.name.clone(),
                formatted_position: pa.formatted_position.clone(),
                house: assign_house(pa.longitude, &hb.cusps),
            })
            .collect()
    });

    let points_a = collect_synastry_points(&chart_a);
    let points_b = collect_synastry_points(&chart_b);

    let aspect_list: &[AspectType] = if request.person_a.options.include_minor_aspects {
        &AspectType::ALL
    } else {
        &AspectType::MAJOR
    };

    let mut aspects = Vec::new();
    for &(pa, lon_a) in &points_a {
        for &(pb, lon_b) in &points_b {
            let separation = angular_distance(lon_a, lon_b);
            let mut best: Option<SynastryAspect> = None;

            for &aspect in aspect_list {
                let target = aspect.exact_angle();
                let orb = (separation - target).abs();
                let max_orb = request.synastry_orbs.max_orb(pa, pb, aspect);
                if orb <= max_orb && best.as_ref().is_none_or(|prev| orb < prev.orb) {
                    best = Some(SynastryAspect {
                        point_a: pa,
                        point_b: pb,
                        aspect,
                        nature: aspect.nature(),
                        exact_angle: target,
                        separation,
                        orb,
                        max_orb,
                        is_tight: orb <= TIGHT_SYNASTRY_ORB_DEGREES,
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
            .then_with(|| lhs.point_a.cmp(&rhs.point_a))
            .then_with(|| lhs.point_b.cmp(&rhs.point_b))
    });

    let double_whammies = detect_double_whammies(&aspects);

    let mut conjunction_count = 0usize;
    let mut harmonious_count = 0usize;
    let mut challenging_count = 0usize;
    let mut adjustment_count = 0usize;
    let mut tight_contacts = 0usize;

    for asp in &aspects {
        if asp.is_tight {
            tight_contacts += 1;
        }
        match asp.nature {
            AspectNature::MajorNeutral => conjunction_count += 1,
            AspectNature::Harmonious => harmonious_count += 1,
            AspectNature::Challenging => challenging_count += 1,
            AspectNature::Adjustment => adjustment_count += 1,
        }
    }

    let summary = SynastrySummary {
        total_aspects: aspects.len(),
        tight_contacts,
        conjunction_count,
        harmonious_count,
        challenging_count,
        adjustment_count,
        double_whammy_count: double_whammies.len(),
    };

    let mut warnings = chart_a.warnings.clone();
    warnings.extend(chart_b.warnings.iter().cloned());

    let label_a = if request.label_a.trim().is_empty() {
        "Person A".to_string()
    } else {
        request.label_a.trim().to_string()
    };
    let label_b = if request.label_b.trim().is_empty() {
        "Person B".to_string()
    } else {
        request.label_b.trim().to_string()
    };

    Ok(SynastryChart {
        label_a,
        label_b,
        chart_a,
        chart_b,
        b_in_a_houses,
        a_in_b_houses,
        aspects,
        double_whammies,
        summary,
        warnings,
    })
}

fn collect_synastry_points(chart: &NatalChart) -> Vec<(ChartPoint, f64)> {
    let mut pts: Vec<(ChartPoint, f64)> = chart
        .placements
        .iter()
        .map(|p| (p.point, p.longitude))
        .collect();
    if let Some(ref angles) = chart.angles {
        pts.push((ChartPoint::Ascendant, angles.ascendant.longitude));
        pts.push((ChartPoint::Midheaven, angles.midheaven.longitude));
    }
    pts
}

fn detect_double_whammies(aspects: &[SynastryAspect]) -> Vec<DoubleWhammy> {
    let mut seen: BTreeSet<(ChartPoint, ChartPoint)> = BTreeSet::new();
    let mut out = Vec::new();

    for first in aspects {
        // Double-whammies involve two distinct bodies (e.g. Venus-Mars mutual tie).
        if first.point_a == first.point_b {
            continue;
        }
        let pair_key = if first.point_a < first.point_b {
            (first.point_a, first.point_b)
        } else {
            (first.point_b, first.point_a)
        };
        if seen.contains(&pair_key) {
            continue;
        }

        if let Some(mirror) = aspects
            .iter()
            .find(|other| other.point_a == first.point_b && other.point_b == first.point_a)
        {
            seen.insert(pair_key);
            out.push(DoubleWhammy {
                body_x: first.point_a,
                body_y: first.point_b,
                a_x_to_b_y_aspect: first.aspect,
                a_x_to_b_y_orb: first.orb,
                a_y_to_b_x_aspect: mirror.aspect,
                a_y_to_b_x_orb: mirror.orb,
            });
        }
    }

    out.sort_by(|lhs, rhs| {
        let l_sum = lhs.a_x_to_b_y_orb + lhs.a_y_to_b_x_orb;
        let r_sum = rhs.a_x_to_b_y_orb + rhs.a_y_to_b_x_orb;
        l_sum.total_cmp(&r_sum)
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_canonical_venus_mars_double_whammy_once() {
        let aspects = vec![
            SynastryAspect {
                point_a: ChartPoint::Venus,
                point_b: ChartPoint::Mars,
                aspect: AspectType::Trine,
                nature: AspectNature::Harmonious,
                exact_angle: 120.0,
                separation: 121.0,
                orb: 1.0,
                max_orb: 4.5,
                is_tight: true,
            },
            SynastryAspect {
                point_a: ChartPoint::Mars,
                point_b: ChartPoint::Venus,
                aspect: AspectType::Conjunction,
                nature: AspectNature::MajorNeutral,
                exact_angle: 0.0,
                separation: 0.8,
                orb: 0.8,
                max_orb: 5.0,
                is_tight: true,
            },
            // Same-body Sun-Sun conjunction is NOT a double-whammy.
            SynastryAspect {
                point_a: ChartPoint::Sun,
                point_b: ChartPoint::Sun,
                aspect: AspectType::Conjunction,
                nature: AspectNature::MajorNeutral,
                exact_angle: 0.0,
                separation: 0.5,
                orb: 0.5,
                max_orb: 6.0,
                is_tight: true,
            },
        ];

        let dw = detect_double_whammies(&aspects);
        assert_eq!(dw.len(), 1);
        assert_eq!(dw[0].body_x, ChartPoint::Venus);
        assert_eq!(dw[0].body_y, ChartPoint::Mars);
        assert_eq!(dw[0].a_x_to_b_y_aspect, AspectType::Trine);
        assert_eq!(dw[0].a_y_to_b_x_aspect, AspectType::Conjunction);
    }
}
