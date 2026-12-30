// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic angular arithmetic and ecliptic-to-zodiac conversion helpers.
//!
//! Astronomical angles live on the circle `[0°, 360°)`. Raw floating-point equality (`==`)
//! is forbidden across the crate (`clippy::float_cmp = "deny"`); all comparisons and
//! differences must go through the wraparound-safe helpers in this module.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The twelve signs of the zodiac in ecliptic order (`0°` Aries to `360°` Pisces).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZodiacSign {
    Aries,
    Taurus,
    Gemini,
    Cancer,
    Leo,
    Virgo,
    Libra,
    Scorpio,
    Sagittarius,
    Capricorn,
    Aquarius,
    Pisces,
}

impl ZodiacSign {
    /// All twelve signs in ecliptic order.
    pub const ALL: [Self; 12] = [
        Self::Aries,
        Self::Taurus,
        Self::Gemini,
        Self::Cancer,
        Self::Leo,
        Self::Virgo,
        Self::Libra,
        Self::Scorpio,
        Self::Sagittarius,
        Self::Capricorn,
        Self::Aquarius,
        Self::Pisces,
    ];

    /// Construct a sign from its 0-based zodiac index (`0 = Aries` .. `11 = Pisces`).
    #[must_use]
    pub fn from_index(index: usize) -> Self {
        Self::ALL[index % 12]
    }

    /// 0-based index (`0 = Aries` .. `11 = Pisces`).
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Standard three-letter abbreviation (`Ari`, `Tau`, ...).
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Aries => "Ari",
            Self::Taurus => "Tau",
            Self::Gemini => "Gem",
            Self::Cancer => "Can",
            Self::Leo => "Leo",
            Self::Virgo => "Vir",
            Self::Libra => "Lib",
            Self::Scorpio => "Sco",
            Self::Sagittarius => "Sag",
            Self::Capricorn => "Cap",
            Self::Aquarius => "Aqu",
            Self::Pisces => "Pis",
        }
    }

    /// Full English sign name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Aries => "Aries",
            Self::Taurus => "Taurus",
            Self::Gemini => "Gemini",
            Self::Cancer => "Cancer",
            Self::Leo => "Leo",
            Self::Virgo => "Virgo",
            Self::Libra => "Libra",
            Self::Scorpio => "Scorpio",
            Self::Sagittarius => "Sagittarius",
            Self::Capricorn => "Capricorn",
            Self::Aquarius => "Aquarius",
            Self::Pisces => "Pisces",
        }
    }
}

impl fmt::Display for ZodiacSign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Ecliptic longitude decomposed into zodiac sign and degrees/minutes/seconds within the sign.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZodiacPosition {
    /// Normalized ecliptic longitude in `[0.0, 360.0)`.
    pub longitude: f64,
    /// Zodiac sign (`0°–30°` sector).
    pub sign: ZodiacSign,
    /// Whole degrees within the sign (`0..=29`).
    pub degree: u8,
    /// Whole arcminutes (`0..=59`).
    pub minute: u8,
    /// Arcseconds (`0.0..60.0`), rounded to 2 decimal places for display via [`Self::formatted`].
    pub second: f64,
}

impl ZodiacPosition {
    /// Decompose an ecliptic longitude (in degrees) into zodiac sign and DMS components.
    #[must_use]
    pub fn from_longitude(longitude: f64) -> Self {
        let norm = normalize_deg(longitude);
        let sign_index = ((norm / 30.0).floor() as usize) % 12;
        let in_sign = norm - (sign_index as f64) * 30.0;

        let total_arcsec = in_sign * 3600.0;
        // Guard against floating-point representation placing `in_sign` at 30.0 - eps
        // where integer floor could reach 30° if rounded later; keep exact sub-arcsecond value.
        let deg_floor = (total_arcsec / 3600.0).floor();
        let rem_after_deg = total_arcsec - deg_floor * 3600.0;
        let min_floor = (rem_after_deg / 60.0).floor();
        let sec = (rem_after_deg - min_floor * 60.0).max(0.0);

        let degree = (deg_floor as u8).min(29);
        let minute = (min_floor as u8).min(59);

        Self {
            longitude: norm,
            sign: ZodiacSign::from_index(sign_index),
            degree,
            minute,
            second: sec,
        }
    }

    /// Format as e.g. `10° Cap 22' 08"` with rollover-safe rounding to the nearest arcsecond.
    #[must_use]
    pub fn formatted(&self) -> String {
        let total_arcsec = (self.longitude * 3600.0).round() as u64 % (360 * 3600);
        let sign_idx = (total_arcsec / (30 * 3600)) as usize % 12;
        let in_sign = total_arcsec % (30 * 3600);
        let deg = in_sign / 3600;
        let min = (in_sign % 3600) / 60;
        let sec = in_sign % 60;
        format!(
            "{deg:02}° {} {min:02}' {sec:02}\"",
            ZodiacSign::from_index(sign_idx).short_name()
        )
    }
}

/// Normalize an angle in degrees into `[0.0, 360.0)`.
#[must_use]
pub fn normalize_deg(deg: f64) -> f64 {
    let r = deg.rem_euclid(360.0);
    // `(-1e-17_f64).rem_euclid(360.0)` can yield `360.0` due to IEEE-754 rounding.
    if r >= 360.0 || r.abs() < f64::EPSILON {
        0.0
    } else {
        r
    }
}

/// Signed shortest angular difference `a - b` in degrees, mapped to `[-180.0, 180.0)`.
///
/// Positive when `a` is ahead of `b` in increasing ecliptic longitude.
#[must_use]
pub fn signed_angle_diff(a: f64, b: f64) -> f64 {
    let diff = (a - b + 180.0).rem_euclid(360.0) - 180.0;
    if diff >= 180.0 {
        -180.0
    } else if diff.abs() < f64::EPSILON {
        0.0
    } else {
        diff
    }
}

/// Unsigned shortest angular separation between `a` and `b` in degrees, in `[0.0, 180.0]`.
#[must_use]
pub fn angular_distance(a: f64, b: f64) -> f64 {
    signed_angle_diff(a, b).abs()
}

/// Convert degrees to arcseconds (`1° = 3600"`).
#[must_use]
pub fn degrees_to_arcsec(deg: f64) -> f64 {
    deg * 3600.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_handles_wraparound_and_tiny_negatives() {
        assert!((normalize_deg(0.0) - 0.0).abs() < 1e-12);
        assert!((normalize_deg(360.0) - 0.0).abs() < 1e-12);
        assert!((normalize_deg(-1e-17) - 0.0).abs() < 1e-12);
        assert!((normalize_deg(-90.0) - 270.0).abs() < 1e-12);
        assert!((normalize_deg(725.5) - 5.5).abs() < 1e-12);
    }

    #[test]
    fn signed_and_unsigned_diff_across_zero_aries() {
        assert!((signed_angle_diff(1.0, 359.0) - 2.0).abs() < 1e-12);
        assert!((signed_angle_diff(359.0, 1.0) - (-2.0)).abs() < 1e-12);
        assert!((angular_distance(359.5, 0.5) - 1.0).abs() < 1e-12);
        assert!((angular_distance(0.0, 180.0) - 180.0).abs() < 1e-12);
    }

    #[test]
    fn zodiac_position_formats_rollover_safely() {
        let near_cusp = ZodiacPosition::from_longitude(29.99999);
        assert_eq!(near_cusp.sign, ZodiacSign::Aries);
        assert_eq!(near_cusp.degree, 29);
        // Rounded to nearest arcsecond, 29°59'59.964" rolls cleanly to 00° Tau 00' 00"
        assert_eq!(near_cusp.formatted(), "00° Tau 00' 00\"");

        let wrap_pisces = ZodiacPosition::from_longitude(359.99999);
        assert_eq!(wrap_pisces.formatted(), "00° Ari 00' 00\"");

        let sun_j2000 = ZodiacPosition::from_longitude(280.3689185);
        assert_eq!(sun_j2000.sign, ZodiacSign::Capricorn);
        assert_eq!(sun_j2000.degree, 10);
        assert_eq!(sun_j2000.minute, 22);
        assert!((sun_j2000.second - 8.1066).abs() < 0.01);
        assert_eq!(sun_j2000.formatted(), "10° Cap 22' 08\"");
    }
}
