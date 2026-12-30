// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic geometric aspect pattern detection (FR-006).
//!
//! Detects the five major chart configurations strictly over the 10 planets (`Sun..=Pluto`):
//! - **Stellium** (3+ planets in one zodiac sign, or 3+ planets tightly clustered across a sign cusp)
//! - **Grand Trine** (3 planets pairwise in Trine)
//! - **T-Square** (Opposition + apex Square to both, excluding subsets of a Grand Cross)
//! - **Grand Cross** (4 planets forming 2 Oppositions and 4 Squares)
//! - **Yod** (Sextile base + apex Quincunx `150°` to both within `OrbTable::yod_quincunx_max_orb`)

use crate::astrology::aspects::ChartAspect;
use crate::astrology::config::{AspectType, ChartPoint, OrbTable};
use crate::astrology::dignities::{Element, Modality, sign_element, sign_modality};
use crate::math::{ZodiacPosition, ZodiacSign, angular_distance, normalize_deg};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Minimal planet snapshot used by the pattern detector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatternPlanet {
    pub point: ChartPoint,
    pub longitude: f64,
    pub sign: ZodiacSign,
}

/// Detected geometric chart configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AspectPattern {
    Stellium {
        /// Planets belonging to the stellium, ordered by ecliptic longitude along the arc.
        members: Vec<ChartPoint>,
        /// Zodiac sign if all members share a single sign; `None` for cross-cusp tight clusters.
        sign: Option<ZodiacSign>,
        /// Total ecliptic arc span (degrees) from first to last member.
        span_degrees: f64,
    },
    GrandTrine {
        members: [ChartPoint; 3],
        /// Shared element if all three planets occupy signs of the same element.
        element: Option<Element>,
        max_orb: f64,
    },
    TSquare {
        apex: ChartPoint,
        opposition_pair: [ChartPoint; 2],
        /// Shared modality if all three planets occupy signs of the same modality.
        modality: Option<Modality>,
        max_orb: f64,
    },
    GrandCross {
        members: [ChartPoint; 4],
        /// Shared modality if all four planets occupy signs of the same modality.
        modality: Option<Modality>,
        max_orb: f64,
    },
    Yod {
        apex: ChartPoint,
        sextile_base: [ChartPoint; 2],
        max_orb: f64,
    },
}

/// Detect all canonical geometric patterns among the 10 planets (`Sun..=Pluto`).
#[must_use]
pub fn detect_patterns(
    planets: &[PatternPlanet],
    aspects: &[ChartAspect],
    orb_table: &OrbTable,
) -> Vec<AspectPattern> {
    let ten: Vec<PatternPlanet> = planets
        .iter()
        .copied()
        .filter(|p| p.point.is_planet())
        .collect();

    // Lookup map of major aspect -> orb for unordered planet pairs (a < b).
    let mut major_map: BTreeMap<(ChartPoint, ChartPoint), (AspectType, f64)> = BTreeMap::new();
    for asp in aspects {
        if asp.body_a.is_planet() && asp.body_b.is_planet() && asp.aspect.is_major() {
            let key = canonical_pair(asp.body_a, asp.body_b);
            major_map.insert(key, (asp.aspect, asp.orb));
        }
    }

    let mut patterns = Vec::new();
    detect_stelliums(&ten, orb_table, &mut patterns);
    let grand_cross_sets = detect_grand_crosses(&ten, &major_map, &mut patterns);
    detect_t_squares(&ten, &major_map, &grand_cross_sets, &mut patterns);
    detect_grand_trines(&ten, &major_map, &mut patterns);
    detect_yods(&ten, &major_map, orb_table, &mut patterns);

    patterns
}

fn canonical_pair(a: ChartPoint, b: ChartPoint) -> (ChartPoint, ChartPoint) {
    if a <= b { (a, b) } else { (b, a) }
}

fn lookup_aspect(
    map: &BTreeMap<(ChartPoint, ChartPoint), (AspectType, f64)>,
    a: ChartPoint,
    b: ChartPoint,
    wanted: AspectType,
) -> Option<f64> {
    map.get(&canonical_pair(a, b))
        .and_then(|&(asp, orb)| (asp == wanted).then_some(orb))
}

fn shared_element(signs: &[ZodiacSign]) -> Option<Element> {
    let first = sign_element(*signs.first()?);
    signs
        .iter()
        .all(|&s| sign_element(s) == first)
        .then_some(first)
}

fn shared_modality(signs: &[ZodiacSign]) -> Option<Modality> {
    let first = sign_modality(*signs.first()?);
    signs
        .iter()
        .all(|&s| sign_modality(s) == first)
        .then_some(first)
}

fn detect_stelliums(planets: &[PatternPlanet], orb_table: &OrbTable, out: &mut Vec<AspectPattern>) {
    let min_n = orb_table.stellium_min_planets;
    if planets.len() < min_n {
        return;
    }

    // 1. Same-sign stelliums (`>= min_n` planets occupying the same zodiac sign).
    let mut covered_sets: Vec<BTreeSet<ChartPoint>> = Vec::new();
    for sign in ZodiacSign::ALL {
        let mut in_sign: Vec<PatternPlanet> =
            planets.iter().copied().filter(|p| p.sign == sign).collect();
        if in_sign.len() >= min_n {
            in_sign.sort_by(|a, b| a.longitude.total_cmp(&b.longitude));
            let span = in_sign
                .last()
                .zip(in_sign.first())
                .map_or(0.0, |(hi, lo)| hi.longitude - lo.longitude);
            let members: Vec<ChartPoint> = in_sign.iter().map(|p| p.point).collect();
            covered_sets.push(members.iter().copied().collect());
            out.push(AspectPattern::Stellium {
                members,
                sign: Some(sign),
                span_degrees: span,
            });
        }
    }

    // 2. Cross-cusp tight clusters: sort circularly, split at the largest gap so
    //    clusters straddling 0° Aries stay contiguous, then collect runs with
    //    adjacent gap <= `stellium_adjacent_max_gap` and total span <= `stellium_cluster_max_span`.
    let mut sorted = planets.to_vec();
    sorted.sort_by(|a, b| a.longitude.total_cmp(&b.longitude));

    let n = sorted.len();
    let mut max_gap = -1.0_f64;
    let mut start_idx = 0usize;
    for i in 0..n {
        let cur = sorted[i].longitude;
        let next = sorted[(i + 1) % n].longitude;
        let gap = normalize_deg(next - cur);
        if gap > max_gap {
            max_gap = gap;
            start_idx = (i + 1) % n;
        }
    }

    // Rotate so the largest circular gap is at the end (no cluster wraps past end).
    sorted.rotate_left(start_idx);

    let mut run_start = 0usize;
    while run_start < n {
        let mut run_end = run_start;
        while run_end + 1 < n {
            let gap = normalize_deg(sorted[run_end + 1].longitude - sorted[run_end].longitude);
            if gap <= orb_table.stellium_adjacent_max_gap {
                run_end += 1;
            } else {
                break;
            }
        }
        let run = &sorted[run_start..=run_end];
        if run.len() >= min_n {
            let span = normalize_deg(run[run.len() - 1].longitude - run[0].longitude);
            if span <= orb_table.stellium_cluster_max_span {
                let member_set: BTreeSet<ChartPoint> = run.iter().map(|p| p.point).collect();
                let already_covered = covered_sets
                    .iter()
                    .any(|existing| member_set.is_subset(existing));
                if !already_covered {
                    let members: Vec<ChartPoint> = run.iter().map(|p| p.point).collect();
                    let first_sign = run[0].sign;
                    let sign = run
                        .iter()
                        .all(|p| p.sign == first_sign)
                        .then_some(first_sign);
                    out.push(AspectPattern::Stellium {
                        members,
                        sign,
                        span_degrees: span,
                    });
                }
            }
        }
        run_start = run_end + 1;
    }
}

fn detect_grand_crosses(
    planets: &[PatternPlanet],
    major_map: &BTreeMap<(ChartPoint, ChartPoint), (AspectType, f64)>,
    out: &mut Vec<AspectPattern>,
) -> Vec<BTreeSet<ChartPoint>> {
    let n = planets.len();
    let mut gc_sets = Vec::new();
    if n < 4 {
        return gc_sets;
    }

    for i in 0..n {
        for j in (i + 1)..n {
            for k in (j + 1)..n {
                for l in (k + 1)..n {
                    let quad = [planets[i], planets[j], planets[k], planets[l]];
                    let pairs = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
                    let mut opp_count = 0usize;
                    let mut sq_count = 0usize;
                    let mut max_orb = 0.0_f64;

                    for (u, v) in pairs {
                        if let Some(&(asp, orb)) =
                            major_map.get(&canonical_pair(quad[u].point, quad[v].point))
                        {
                            match asp {
                                AspectType::Opposition => {
                                    opp_count += 1;
                                    max_orb = max_orb.max(orb);
                                }
                                AspectType::Square => {
                                    sq_count += 1;
                                    max_orb = max_orb.max(orb);
                                }
                                _ => {}
                            }
                        }
                    }

                    if opp_count == 2 && sq_count == 4 {
                        let mut sorted_quad = quad;
                        sorted_quad.sort_by(|a, b| a.longitude.total_cmp(&b.longitude));
                        let members = [
                            sorted_quad[0].point,
                            sorted_quad[1].point,
                            sorted_quad[2].point,
                            sorted_quad[3].point,
                        ];
                        let signs = [
                            sorted_quad[0].sign,
                            sorted_quad[1].sign,
                            sorted_quad[2].sign,
                            sorted_quad[3].sign,
                        ];
                        gc_sets.push(members.into_iter().collect());
                        out.push(AspectPattern::GrandCross {
                            members,
                            modality: shared_modality(&signs),
                            max_orb,
                        });
                    }
                }
            }
        }
    }

    gc_sets
}

fn detect_t_squares(
    planets: &[PatternPlanet],
    major_map: &BTreeMap<(ChartPoint, ChartPoint), (AspectType, f64)>,
    grand_cross_sets: &[BTreeSet<ChartPoint>],
    out: &mut Vec<AspectPattern>,
) {
    let n = planets.len();
    if n < 3 {
        return;
    }

    for i in 0..n {
        for j in (i + 1)..n {
            for k in (j + 1)..n {
                let tri = [planets[i], planets[j], planets[k]];
                let tri_set: BTreeSet<ChartPoint> = tri.iter().map(|p| p.point).collect();
                if grand_cross_sets.iter().any(|gc| tri_set.is_subset(gc)) {
                    continue;
                }

                // Check each of the 3 planets as potential apex.
                let rotations = [(0, 1, 2), (1, 0, 2), (2, 0, 1)];
                for (apex_i, a_i, b_i) in rotations {
                    let apex = tri[apex_i];
                    let a = tri[a_i];
                    let b = tri[b_i];

                    if let (Some(opp), Some(sq_a), Some(sq_b)) = (
                        lookup_aspect(major_map, a.point, b.point, AspectType::Opposition),
                        lookup_aspect(major_map, apex.point, a.point, AspectType::Square),
                        lookup_aspect(major_map, apex.point, b.point, AspectType::Square),
                    ) {
                        let (p1, p2) = canonical_pair(a.point, b.point);
                        let signs = [apex.sign, a.sign, b.sign];
                        out.push(AspectPattern::TSquare {
                            apex: apex.point,
                            opposition_pair: [p1, p2],
                            modality: shared_modality(&signs),
                            max_orb: opp.max(sq_a).max(sq_b),
                        });
                        break;
                    }
                }
            }
        }
    }
}

fn detect_grand_trines(
    planets: &[PatternPlanet],
    major_map: &BTreeMap<(ChartPoint, ChartPoint), (AspectType, f64)>,
    out: &mut Vec<AspectPattern>,
) {
    let n = planets.len();
    if n < 3 {
        return;
    }

    for i in 0..n {
        for j in (i + 1)..n {
            for k in (j + 1)..n {
                let a = planets[i];
                let b = planets[j];
                let c = planets[k];

                if let (Some(ab), Some(bc), Some(ac)) = (
                    lookup_aspect(major_map, a.point, b.point, AspectType::Trine),
                    lookup_aspect(major_map, b.point, c.point, AspectType::Trine),
                    lookup_aspect(major_map, a.point, c.point, AspectType::Trine),
                ) {
                    let mut tri = [a, b, c];
                    tri.sort_by(|x, y| x.longitude.total_cmp(&y.longitude));
                    let signs = [tri[0].sign, tri[1].sign, tri[2].sign];
                    out.push(AspectPattern::GrandTrine {
                        members: [tri[0].point, tri[1].point, tri[2].point],
                        element: shared_element(&signs),
                        max_orb: ab.max(bc).max(ac),
                    });
                }
            }
        }
    }
}

fn detect_yods(
    planets: &[PatternPlanet],
    major_map: &BTreeMap<(ChartPoint, ChartPoint), (AspectType, f64)>,
    orb_table: &OrbTable,
    out: &mut Vec<AspectPattern>,
) {
    let n = planets.len();
    if n < 3 {
        return;
    }

    for i in 0..n {
        for j in (i + 1)..n {
            for k in (j + 1)..n {
                let tri = [planets[i], planets[j], planets[k]];
                let rotations = [(0, 1, 2), (1, 0, 2), (2, 0, 1)];

                for (apex_i, a_i, b_i) in rotations {
                    let apex = tri[apex_i];
                    let a = tri[a_i];
                    let b = tri[b_i];

                    if let Some(sex_orb) =
                        lookup_aspect(major_map, a.point, b.point, AspectType::Sextile)
                    {
                        let q_a = (angular_distance(apex.longitude, a.longitude) - 150.0).abs();
                        let q_b = (angular_distance(apex.longitude, b.longitude) - 150.0).abs();

                        if q_a <= orb_table.yod_quincunx_max_orb
                            && q_b <= orb_table.yod_quincunx_max_orb
                        {
                            let (p1, p2) = canonical_pair(a.point, b.point);
                            out.push(AspectPattern::Yod {
                                apex: apex.point,
                                sextile_base: [p1, p2],
                                max_orb: sex_orb.max(q_a).max(q_b),
                            });
                            break;
                        }
                    }
                }
            }
        }
    }
}

/// Convenience helper to construct a [`PatternPlanet`] directly from an ecliptic longitude.
#[must_use]
pub fn pattern_planet_from_longitude(point: ChartPoint, longitude: f64) -> PatternPlanet {
    let pos = ZodiacPosition::from_longitude(longitude);
    PatternPlanet {
        point,
        longitude: pos.longitude,
        sign: pos.sign,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astrology::aspects::{AspectBodyInput, compute_aspects};

    fn run_detector(specs: &[(ChartPoint, f64)]) -> Vec<AspectPattern> {
        let orbs = OrbTable::default();
        let bodies: Vec<AspectBodyInput> = specs
            .iter()
            .map(|&(point, longitude)| AspectBodyInput {
                point,
                longitude,
                speed_longitude: 1.0,
            })
            .collect();
        let aspects = compute_aspects(&bodies, &orbs, false);
        let planets: Vec<PatternPlanet> = specs
            .iter()
            .map(|&(point, longitude)| pattern_planet_from_longitude(point, longitude))
            .collect();
        detect_patterns(&planets, &aspects, &orbs)
    }

    #[test]
    fn detects_grand_trine_in_fire() {
        // 15° Aries (15°), 16° Leo (136°), 14° Sagittarius (254°)
        let patterns = run_detector(&[
            (ChartPoint::Sun, 15.0),
            (ChartPoint::Moon, 136.0),
            (ChartPoint::Jupiter, 254.0),
        ]);
        assert!(matches!(
            patterns.as_slice(),
            [AspectPattern::GrandTrine {
                element: Some(Element::Fire),
                ..
            }]
        ));
    }

    #[test]
    fn detects_t_square_with_apex() {
        // Sun 10° Aries (10°) opposite Saturn 11° Libra (191°), Mars apex 10° Capricorn (280°)
        let patterns = run_detector(&[
            (ChartPoint::Sun, 10.0),
            (ChartPoint::Saturn, 191.0),
            (ChartPoint::Mars, 280.0),
        ]);
        assert!(matches!(
            patterns.as_slice(),
            [AspectPattern::TSquare {
                apex: ChartPoint::Mars,
                modality: Some(Modality::Cardinal),
                ..
            }]
        ));
    }

    #[test]
    fn detects_grand_cross_and_suppresses_subset_t_squares() {
        // Cardinal Grand Cross: 10° Ari, 10° Can, 10° Lib, 10° Cap
        let patterns = run_detector(&[
            (ChartPoint::Sun, 10.0),
            (ChartPoint::Moon, 100.0),
            (ChartPoint::Saturn, 190.0),
            (ChartPoint::Mars, 280.0),
        ]);
        assert_eq!(
            patterns.len(),
            1,
            "expected only GrandCross, got {patterns:?}"
        );
        assert!(matches!(
            patterns[0],
            AspectPattern::GrandCross {
                modality: Some(Modality::Cardinal),
                ..
            }
        ));
    }

    #[test]
    fn detects_yod_finger_of_god() {
        // Venus 10° Aries (10°) sextile Mars 11° Gemini (71°), Pluto apex 10.5° Scorpio (220.5°)
        let patterns = run_detector(&[
            (ChartPoint::Venus, 10.0),
            (ChartPoint::Mars, 71.0),
            (ChartPoint::Pluto, 220.5),
        ]);
        assert!(matches!(
            patterns.as_slice(),
            [AspectPattern::Yod {
                apex: ChartPoint::Pluto,
                ..
            }]
        ));
    }

    #[test]
    fn detects_cross_cusp_stellium_across_zero_aries() {
        // 28° Pisces (358°), 1° Aries (1°), 4° Aries (4°): 6° total span straddling 0° Aries
        let patterns = run_detector(&[
            (ChartPoint::Sun, 358.0),
            (ChartPoint::Mercury, 1.0),
            (ChartPoint::Venus, 4.0),
        ]);
        assert_eq!(patterns.len(), 1);
        match &patterns[0] {
            AspectPattern::Stellium {
                members,
                sign,
                span_degrees,
            } => {
                assert_eq!(
                    members.as_slice(),
                    &[ChartPoint::Sun, ChartPoint::Mercury, ChartPoint::Venus]
                );
                assert_eq!(*sign, None);
                assert!((*span_degrees - 6.0).abs() < 1e-9);
            }
            other => panic!("expected Stellium, got {other:?}"),
        }
    }
}
