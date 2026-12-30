// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic house placement assignment (FR-004).

use crate::math::normalize_deg;

/// Assign an ecliptic longitude (`0°..360°`) to its house number (`1..=12`) given
/// the twelve ordered house cusps (`cusps[0]` = House 1 .. `cusps[11]` = House 12).
///
/// Uses half-open ecliptic intervals `[cusp[i], cusp[(i + 1) % 12])` modulo `360°`,
/// partitioning the entire circle cleanly across `0° Aries` wraparound with zero gaps
/// or overlaps.
#[must_use]
pub fn assign_house(longitude: f64, cusps: &[f64; 12]) -> u8 {
    let lon = normalize_deg(longitude);

    for i in 0..12 {
        let start = normalize_deg(cusps[i]);
        let end = normalize_deg(cusps[(i + 1) % 12]);
        let span = normalize_deg(end - start);
        let offset = normalize_deg(lon - start);

        // `span` is strictly positive for valid non-degenerate cusps; `offset < span`
        // places a body landing exactly on cusp `i` into house `i + 1`.
        if offset < span {
            return (i as u8) + 1;
        }
    }

    // Fallback unreachable for any well-ordered 360° cusp set; guard with House 12.
    12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assigns_houses_across_zero_aries_wraparound() {
        // Real J2000 London Placidus cusps (from C01):
        // H1=24.01, H2=61.01, ..., H11=298.91, H12=327.49 (wraps across 0° Ari to 24.01)
        let cusps = [
            24.014_590_4,
            61.012_971_5,
            81.911_421_6,
            99.493_225_3,
            118.913_535_2,
            147.485_487_3,
            204.014_590_4,
            241.012_971_5,
            261.911_421_6,
            279.493_225_3,
            298.913_535_2,
            327.485_487_3,
        ];

        // Sun at 280.369° is just past MC (House 10 cusp 279.493°) -> House 10
        assert_eq!(assign_house(280.368_918_5, &cusps), 10);
        // Moon at 223.324° is between H7 (204.015°) and H8 (241.013°) -> House 7
        assert_eq!(assign_house(223.323_751_4, &cusps), 7);
        // Mars at 327.963° is past H12 cusp (327.485°) -> House 12
        assert_eq!(assign_house(327.963_302_5, &cusps), 12);
        // 5° Aries wraps inside House 12 (327.485° .. 24.015°) -> House 12
        assert_eq!(assign_house(5.0, &cusps), 12);
        // Exactly on House 1 cusp (ASC) -> House 1
        assert_eq!(assign_house(24.014_590_4, &cusps), 1);
        // Jupiter at 25.253° -> House 1
        assert_eq!(assign_house(25.253_087_2, &cusps), 1);
    }

    #[test]
    fn assigns_whole_sign_houses_cleanly() {
        // Rising sign = Sagittarius (240°), so H1=240..270, H2=270..300, ..., H5=0..30
        let mut cusps = [0.0; 12];
        for (i, c) in cusps.iter_mut().enumerate() {
            *c = normalize_deg(240.0 + (i as f64) * 30.0);
        }
        assert_eq!(assign_house(240.0, &cusps), 1);
        assert_eq!(assign_house(269.999, &cusps), 1);
        assert_eq!(assign_house(0.0, &cusps), 5);
        assert_eq!(assign_house(239.999, &cusps), 12);
    }
}
