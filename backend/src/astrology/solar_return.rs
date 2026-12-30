// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Solar Return engine (Phase 6 — Module 4).
//!
//! Solves for the exact astronomical Julian Day (UT) in `return_year` when the apparent
//! geocentric Sun returns to its exact natal ecliptic longitude (in either Tropical or
//! Sidereal Lahiri mode) using Newton-Raphson root-finding against DE441 `.se1` ephemeris
//! positions and speeds to `< 0.001"` (sub-milliarcsecond / `< 0.02 s` precision).
//!
//! Supports optional **relocation** (computing Solar Return Ascendant, Midheaven, and houses
//! at any chosen city/timezone while keeping the universal Solar Return instant invariant).

use crate::astrology::config::{AspectNature, AspectType, BodyOrbTier, ChartPoint};
use crate::astrology::houses::assign_house;
use crate::astrology::progressions::TROPICAL_YEAR_DAYS;
use crate::astrology::{
    ChartError, ChartWarning, NatalChart, NatalChartRequest, compute_chart_at_resolved_time,
    compute_natal_chart,
};
use crate::ephemeris::{CelestialBody, EphemerisEngine, ZodiacMode};
use crate::math::{angular_distance, degrees_to_arcsec, signed_angle_diff};
use crate::time::{MAX_SUPPORTED_YEAR, MIN_SUPPORTED_YEAR, resolve_jd_ut_in_timezone};
use serde::{Deserialize, Serialize};

/// Mean sidereal year length in days (used for initial guess in Sidereal Lahiri mode).
const SIDEREAL_YEAR_DAYS: f64 = 365.256_363_004;

/// Convergence tolerance in degrees (`1e-7° = 0.00036"`, ~`0.009` seconds of solar motion).
const CONVERGENCE_TOLERANCE_DEG: f64 = 1e-7;

/// Maximum Newton-Raphson iterations before declaring non-convergence.
const MAX_ITERATIONS: usize = 24;

/// Tight orb threshold (`<= 1.0°`) marking a high-signal Solar Return-to-Natal contact.
pub const TIGHT_SR_ORB_DEGREES: f64 = 1.0;

/// Auditable orb table calibrated for Solar Return-to-Natal cross-aspects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolarReturnOrbTable {
    pub luminary_or_angle: f64,
    pub planet: f64,
    pub point: f64,
    pub minor: f64,
}

impl Default for SolarReturnOrbTable {
    fn default() -> Self {
        Self {
            luminary_or_angle: 3.0,
            planet: 2.0,
            point: 1.5,
            minor: 1.0,
        }
    }
}

impl SolarReturnOrbTable {
    #[must_use]
    pub fn max_orb(&self, a: ChartPoint, b: ChartPoint, aspect: AspectType) -> f64 {
        if !aspect.is_major() {
            return self.minor;
        }
        let tier_orb = |p: ChartPoint| match p.orb_tier() {
            BodyOrbTier::Luminary | BodyOrbTier::Angle => self.luminary_or_angle,
            BodyOrbTier::Personal | BodyOrbTier::Social | BodyOrbTier::Outer => self.planet,
            BodyOrbTier::Point => self.point,
        };
        tier_orb(a).max(tier_orb(b))
    }
}

/// Request payload for computing a deterministic Solar Return chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolarReturnRequest {
    pub natal: NatalChartRequest,
    /// Calendar year of the desired Solar Return (`1800..=2399`).
    pub return_year: i16,
    /// Optional relocation latitude (defaults to natal birth latitude).
    pub return_latitude: Option<f64>,
    /// Optional relocation longitude (defaults to natal birth longitude).
    pub return_longitude: Option<f64>,
    /// Optional relocation IANA timezone (defaults to natal birth timezone).
    pub return_timezone: Option<String>,
    #[serde(default)]
    pub sr_orbs: SolarReturnOrbTable,
}

/// Placement of a Solar Return body inside the natal house wheel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolarReturnNatalOverlay {
    pub point: ChartPoint,
    pub name: String,
    pub formatted_position: String,
    pub natal_house: u8,
}

/// Cross-aspect between a Solar Return point and a Natal point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolarReturnAspect {
    pub sr_point: ChartPoint,
    pub natal_point: ChartPoint,
    pub aspect: AspectType,
    pub nature: AspectNature,
    pub exact_angle: f64,
    pub separation: f64,
    pub orb: f64,
    pub max_orb: f64,
    pub is_tight: bool,
}

/// Complete deterministic Solar Return chart payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolarReturnChart {
    pub return_year: i16,
    pub is_relocated: bool,
    /// Exact angular residual `|sr_sun - natal_sun|` in arcseconds (`< 0.001"`).
    pub sun_convergence_arcsec: f64,
    /// Newton-Raphson iterations required to converge.
    pub convergence_iterations: usize,
    pub natal: NatalChart,
    /// Complete chart cast for the exact Solar Return instant at the return location.
    pub solar_return: NatalChart,
    /// Which natal house (`1..=12`) the Solar Return Ascendant rises in (`None` if natal unknown time).
    pub sr_asc_in_natal_house: Option<u8>,
    /// Which natal house (`1..=12`) the Solar Return Midheaven occupies (`None` if natal unknown time).
    pub sr_mc_in_natal_house: Option<u8>,
    /// Solar Return planets mapped into Natal houses (`None` if natal unknown time).
    pub sr_in_natal_houses: Option<Vec<SolarReturnNatalOverlay>>,
    /// Active Solar Return-to-Natal cross-aspects sorted deterministically by ascending orb.
    pub aspects_to_natal: Vec<SolarReturnAspect>,
    pub tight_aspect_count: usize,
    pub warnings: Vec<ChartWarning>,
}

/// Compute a deterministic Solar Return chart for `return_year` via Newton-Raphson root-finding.
pub fn compute_solar_return(
    engine: &EphemerisEngine,
    request: &SolarReturnRequest,
) -> Result<SolarReturnChart, ChartError> {
    if !(MIN_SUPPORTED_YEAR..=MAX_SUPPORTED_YEAR).contains(&request.return_year) {
        return Err(ChartError::SolarReturnYearOutOfRange {
            year: request.return_year,
            min: MIN_SUPPORTED_YEAR,
            max: MAX_SUPPORTED_YEAR,
        });
    }

    let natal = compute_natal_chart(engine, &request.natal)?;
    let natal_sun = natal
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Sun)
        .ok_or_else(|| ChartError::SolarReturnConvergenceFailed {
            detail: "natal chart missing Sun placement".to_string(),
        })?;
    let target_sun_lon = natal_sun.longitude;

    let birth_year = request.natal.birth.date.year();
    let delta_years = f64::from(request.return_year - birth_year);
    let year_len = match natal.meta.zodiac_mode {
        ZodiacMode::Tropical => TROPICAL_YEAR_DAYS,
        ZodiacMode::SiderealLahiri => SIDEREAL_YEAR_DAYS,
    };

    let mut jd = natal.time.julian_day_ut + delta_years * year_len;
    let mut iterations = 0usize;
    let mut residual_deg = f64::INFINITY;

    for iter in 1..=MAX_ITERATIONS {
        iterations = iter;
        let sun = engine.calc_body(jd, CelestialBody::Sun, natal.meta.zodiac_mode)?;
        // `signed_angle_diff(current, target)` = `current - target` in `[-180, 180)`.
        let diff_deg = signed_angle_diff(sun.longitude, target_sun_lon);
        residual_deg = diff_deg.abs();
        if residual_deg <= CONVERGENCE_TOLERANCE_DEG {
            break;
        }
        let speed = if sun.speed_longitude.abs() > 0.1 {
            sun.speed_longitude
        } else {
            0.9856
        };
        let step_days = (diff_deg / speed).clamp(-60.0, 60.0);
        jd -= step_days;
    }

    if residual_deg > 1e-4 {
        return Err(ChartError::SolarReturnConvergenceFailed {
            detail: format!("residual {residual_deg:.6}° after {iterations} iterations"),
        });
    }

    let sun_convergence_arcsec = degrees_to_arcsec(residual_deg);

    let return_lat = request.return_latitude.unwrap_or(natal.meta.latitude);
    let return_lon = request.return_longitude.unwrap_or(natal.meta.longitude);
    let return_tz = request
        .return_timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&natal.time.timezone);

    let is_relocated = (return_lat - natal.meta.latitude).abs() > 1e-4
        || (return_lon - natal.meta.longitude).abs() > 1e-4
        || return_tz != natal.time.timezone;

    let sr_resolved_time = resolve_jd_ut_in_timezone(jd, return_tz)?;
    let solar_return = compute_chart_at_resolved_time(
        engine,
        sr_resolved_time,
        return_lat,
        return_lon,
        &request.natal.options,
    )?;

    let (sr_asc_in_natal_house, sr_mc_in_natal_house, sr_in_natal_houses) =
        match (natal.houses.as_ref(), solar_return.angles.as_ref()) {
            (Some(nh), Some(sra)) => {
                let asc_h = assign_house(sra.ascendant.longitude, &nh.cusps);
                let mc_h = assign_house(sra.midheaven.longitude, &nh.cusps);
                let overlays: Vec<SolarReturnNatalOverlay> = solar_return
                    .placements
                    .iter()
                    .map(|p| SolarReturnNatalOverlay {
                        point: p.point,
                        name: p.name.clone(),
                        formatted_position: p.formatted_position.clone(),
                        natal_house: assign_house(p.longitude, &nh.cusps),
                    })
                    .collect();
                (Some(asc_h), Some(mc_h), Some(overlays))
            }
            _ => (None, None, None),
        };

    // Build cross-aspect point lists (SR points + SR angles vs Natal points + Natal angles if known).
    let mut sr_points: Vec<(ChartPoint, f64)> = solar_return
        .placements
        .iter()
        .map(|p| (p.point, p.longitude))
        .collect();
    if let Some(ref sra) = solar_return.angles {
        sr_points.push((ChartPoint::Ascendant, sra.ascendant.longitude));
        sr_points.push((ChartPoint::Midheaven, sra.midheaven.longitude));
    }

    let mut natal_points: Vec<(ChartPoint, f64)> = natal
        .placements
        .iter()
        .map(|p| (p.point, p.longitude))
        .collect();
    if let Some(ref na) = natal.angles {
        natal_points.push((ChartPoint::Ascendant, na.ascendant.longitude));
        natal_points.push((ChartPoint::Midheaven, na.midheaven.longitude));
    }

    let aspect_list: &[AspectType] = if request.natal.options.include_minor_aspects {
        &AspectType::ALL
    } else {
        &AspectType::MAJOR
    };

    let mut aspects_to_natal = Vec::new();
    for &(srp, sr_lon) in &sr_points {
        for &(np, n_lon) in &natal_points {
            // Skip trivial Sun-to-Sun exact 0°00'00" conjunction (by definition of Solar Return).
            if srp == ChartPoint::Sun && np == ChartPoint::Sun {
                continue;
            }
            let separation = angular_distance(sr_lon, n_lon);
            let mut best: Option<SolarReturnAspect> = None;

            for &aspect in aspect_list {
                let target = aspect.exact_angle();
                let orb = (separation - target).abs();
                let max_orb = request.sr_orbs.max_orb(srp, np, aspect);
                if orb <= max_orb && best.as_ref().is_none_or(|prev| orb < prev.orb) {
                    best = Some(SolarReturnAspect {
                        sr_point: srp,
                        natal_point: np,
                        aspect,
                        nature: aspect.nature(),
                        exact_angle: target,
                        separation,
                        orb,
                        max_orb,
                        is_tight: orb <= TIGHT_SR_ORB_DEGREES,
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
            .then_with(|| lhs.sr_point.cmp(&rhs.sr_point))
            .then_with(|| lhs.natal_point.cmp(&rhs.natal_point))
    });

    let tight_aspect_count = aspects_to_natal.iter().filter(|a| a.is_tight).count();

    let mut warnings = natal.warnings.clone();
    warnings.extend(solar_return.warnings.iter().cloned());

    Ok(SolarReturnChart {
        return_year: request.return_year,
        is_relocated,
        sun_convergence_arcsec,
        convergence_iterations: iterations,
        natal,
        solar_return,
        sr_asc_in_natal_house,
        sr_mc_in_natal_house,
        sr_in_natal_houses,
        aspects_to_natal,
        tight_aspect_count,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_return_orb_table_prioritizes_luminaries_and_angles() {
        let orbs = SolarReturnOrbTable::default();
        assert!(
            orbs.max_orb(ChartPoint::Ascendant, ChartPoint::Mars, AspectType::Square)
                > orbs.max_orb(ChartPoint::Mars, ChartPoint::Saturn, AspectType::Square)
        );
        assert!(
            orbs.max_orb(ChartPoint::Mars, ChartPoint::Saturn, AspectType::Trine)
                > orbs.max_orb(ChartPoint::Mars, ChartPoint::Saturn, AspectType::Quincunx)
        );
    }
}
