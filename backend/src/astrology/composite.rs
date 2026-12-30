// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Composite (Midpoint) Relationship Chart engine (Phase 6 — Module 5).
//!
//! Computes the single "relationship entity" chart using the standard shortest-arc midpoint
//! method (Robert Hand / Astrodienst):
//! - Each composite planet longitude is the shortest-arc ecliptic midpoint of Person A and
//!   Person B's positions in the same zodiac frame (`Tropical` or `SiderealLahiri`).
//! - Composite Mercury and Venus apply the classical hemisphere rule (never placed `> 90°`
//!   from the Composite Sun when partners' Suns sit near opposition).
//! - Composite Angles & 12 House Cusps (when BOTH partners have known birth times) are
//!   computed from the shortest-arc **Composite ARMC** and **Reference Midpoint Latitude**
//!   via [`EphemerisEngine::calc_houses_from_armc`], supporting all 5 house systems and
//!   Arctic polar fallback cleanly.

use crate::astrology::aspects::{AspectBodyInput, compute_aspects};
use crate::astrology::config::ChartPoint;
use crate::astrology::dignities::{
    chart_ruler_for_sign, compute_balance, essential_dignities, primary_dignity,
};
use crate::astrology::houses::assign_house;
use crate::astrology::patterns::{PatternPlanet, detect_patterns};
use crate::astrology::{
    AnglePoint, ChartAngles, ChartError, ChartMetadata, ChartPlacement, ChartSynthesis,
    ChartWarning, NatalChart, NatalChartRequest, compute_natal_chart,
};
use crate::ephemeris::{EphemerisEngine, MotionStatus, ZodiacMode};
use crate::math::{ZodiacPosition, angular_distance, normalize_deg, signed_angle_diff};
use crate::time::resolve_jd_ut_in_timezone;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Request payload for computing a deterministic Composite (Midpoint) Chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompositeRequest {
    pub label_a: String,
    pub label_b: String,
    pub person_a: NatalChartRequest,
    pub person_b: NatalChartRequest,
}

/// Complete deterministic Composite Chart payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompositeChart {
    pub label_a: String,
    pub label_b: String,
    /// Mean geographic latitude used for Composite ARMC house cusps (`(lat_a + lat_b) / 2`).
    pub reference_latitude: f64,
    /// Mean geographic longitude `(lon_a + lon_b) / 2`.
    pub reference_longitude: f64,
    /// `true` if Composite Mercury or Venus was flipped `180°` onto the Composite Sun's
    /// hemisphere (standard Robert Hand / Astro.com opposition-Sun midpoint rule).
    pub inner_planet_hemisphere_adjusted: bool,
    /// Full [`NatalChart`] representation of the Composite relationship chart.
    pub chart: NatalChart,
    pub warnings: Vec<ChartWarning>,
}

/// Compute the shortest-arc circular midpoint between `lon_a` and `lon_b` in `[0.0, 360.0)`.
#[must_use]
pub fn shortest_arc_midpoint(lon_a: f64, lon_b: f64) -> f64 {
    let diff = signed_angle_diff(lon_b, lon_a);
    normalize_deg(lon_a + diff * 0.5)
}

/// Compute a deterministic Composite (Midpoint) Relationship Chart comparing `person_a` and `person_b`.
pub fn compute_composite_chart(
    engine: &EphemerisEngine,
    request: &CompositeRequest,
) -> Result<CompositeChart, ChartError> {
    let chart_a = compute_natal_chart(engine, &request.person_a)?;

    let mut req_b = request.person_b.clone();
    req_b.options.zodiac_mode = request.person_a.options.zodiac_mode;
    req_b.options.node_mode = request.person_a.options.node_mode;
    req_b.options.include_minor_aspects = request.person_a.options.include_minor_aspects;
    req_b.options.house_system = request.person_a.options.house_system;
    req_b.options.polar_fallback = request.person_a.options.polar_fallback;
    let chart_b = compute_natal_chart(engine, &req_b)?;

    let opts = &request.person_a.options;
    let both_times_known = !chart_a.time.unknown_time && !chart_b.time.unknown_time;

    let jd_mid = (chart_a.time.julian_day_ut + chart_b.time.julian_day_ut) * 0.5;
    let mut comp_time = resolve_jd_ut_in_timezone(jd_mid, "UTC")?;
    comp_time.unknown_time = !both_times_known;

    let reference_latitude =
        ((chart_a.meta.latitude + chart_b.meta.latitude) * 0.5).clamp(-89.9, 89.9);
    let reference_longitude = (chart_a.meta.longitude + chart_b.meta.longitude) * 0.5;

    let ayanamsa_degrees = match opts.zodiac_mode {
        ZodiacMode::Tropical => None,
        ZodiacMode::SiderealLahiri => Some(engine.ayanamsa_lahiri_ut(jd_mid)?),
    };

    let mut warnings = chart_a.warnings.clone();
    warnings.extend(chart_b.warnings.iter().cloned());

    let houses = match (
        both_times_known,
        chart_a.houses.as_ref(),
        chart_b.houses.as_ref(),
    ) {
        (true, Some(ha), Some(hb)) => {
            let comp_armc = shortest_arc_midpoint(ha.armc, hb.armc);
            let computed = engine.calc_houses_from_armc(
                jd_mid,
                comp_armc,
                reference_latitude,
                opts.house_system,
                opts.zodiac_mode,
                opts.polar_fallback,
            )?;
            for hw in &computed.warnings {
                warnings.push(ChartWarning::House(hw.clone()));
            }
            Some(computed)
        }
        _ => None,
    };

    let map_b: BTreeMap<ChartPoint, &ChartPlacement> =
        chart_b.placements.iter().map(|p| (p.point, p)).collect();

    // First compute Composite Sun so Mercury/Venus can apply the standard hemisphere rule.
    let mut comp_sun_lon = 0.0_f64;
    let mut comp_moon_lon = 0.0_f64;
    if let (Some(sa), Some(sb)) = (
        chart_a
            .placements
            .iter()
            .find(|p| p.point == ChartPoint::Sun),
        map_b.get(&ChartPoint::Sun),
    ) {
        comp_sun_lon = shortest_arc_midpoint(sa.longitude, sb.longitude);
    }

    let mut inner_planet_hemisphere_adjusted = false;
    let mut placements = Vec::with_capacity(13);

    for pa in &chart_a.placements {
        // Part of Fortune is recomputed freshly from Composite ASC, Sun, and Moon when houses exist.
        if pa.point == ChartPoint::PartOfFortune {
            continue;
        }
        let Some(pb) = map_b.get(&pa.point) else {
            continue;
        };

        let mut mid_lon = shortest_arc_midpoint(pa.longitude, pb.longitude);
        if matches!(pa.point, ChartPoint::Mercury | ChartPoint::Venus)
            && angular_distance(mid_lon, comp_sun_lon) > 90.0
        {
            mid_lon = normalize_deg(mid_lon + 180.0);
            inner_planet_hemisphere_adjusted = true;
        }

        if pa.point == ChartPoint::Moon {
            comp_moon_lon = mid_lon;
        }

        let zodiac = ZodiacPosition::from_longitude(mid_lon);
        let house = houses.as_ref().map(|h| assign_house(mid_lon, &h.cusps));
        let dignities = essential_dignities(pa.point, zodiac.sign).unwrap_or_default();
        let primary = primary_dignity(pa.point, zodiac.sign);

        placements.push(ChartPlacement {
            point: pa.point,
            name: pa.name.clone(),
            longitude: mid_lon,
            latitude: (pa.latitude + pb.latitude) * 0.5,
            distance_au: None,
            speed_longitude: 0.0,
            is_retrograde: false,
            motion: MotionStatus::Direct,
            zodiac,
            formatted_position: zodiac.formatted(),
            house,
            primary_dignity: primary,
            dignities,
        });
    }

    let (angles, part_of_fortune, chart_ruler) = if let Some(ref h) = houses {
        let pof = EphemerisEngine::calc_part_of_fortune(h.ascendant, comp_sun_lon, comp_moon_lon);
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

    let mut aspect_inputs: Vec<AspectBodyInput> = placements
        .iter()
        .map(|p| AspectBodyInput {
            point: p.point,
            longitude: p.longitude,
            speed_longitude: 0.0,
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

    let meta = ChartMetadata {
        zodiac_mode: opts.zodiac_mode,
        requested_house_system: both_times_known.then_some(opts.house_system),
        effective_house_system: houses.as_ref().map(|h| h.effective_system),
        node_mode: opts.node_mode,
        include_minor_aspects: opts.include_minor_aspects,
        ayanamsa_degrees,
        latitude: reference_latitude,
        longitude: reference_longitude,
    };

    let chart = NatalChart {
        meta,
        time: comp_time,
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
            retrograde_planets: Vec::new(),
        },
        warnings: warnings.clone(),
    };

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

    Ok(CompositeChart {
        label_a,
        label_b,
        reference_latitude,
        reference_longitude,
        inner_planet_hemisphere_adjusted,
        chart,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_arc_midpoint_handles_zero_aries_wraparound() {
        assert!(angular_distance(shortest_arc_midpoint(355.0, 5.0), 0.0) < 1e-12);
        assert!(angular_distance(shortest_arc_midpoint(5.0, 355.0), 0.0) < 1e-12);
        assert!(angular_distance(shortest_arc_midpoint(350.0, 20.0), 5.0) < 1e-12);
        assert!(angular_distance(shortest_arc_midpoint(10.0, 50.0), 30.0) < 1e-12);
    }
}
