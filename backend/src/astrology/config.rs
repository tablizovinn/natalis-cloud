// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auditable astrological configuration tables: bodies/points, aspect definitions,
//! body-tiered orb tables, and element/modality weighting rules (FR-006).

use crate::ephemeris::CelestialBody;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Every chart point that can participate in placements and pairwise aspects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartPoint {
    Sun,
    Moon,
    Mercury,
    Venus,
    Mars,
    Jupiter,
    Saturn,
    Uranus,
    Neptune,
    Pluto,
    NorthNode,
    Chiron,
    PartOfFortune,
    Ascendant,
    Midheaven,
}

impl ChartPoint {
    /// Ten primary planets used for element/modality counts and geometric aspect patterns.
    pub const PLANETS: [Self; 10] = [
        Self::Sun,
        Self::Moon,
        Self::Mercury,
        Self::Venus,
        Self::Mars,
        Self::Jupiter,
        Self::Saturn,
        Self::Uranus,
        Self::Neptune,
        Self::Pluto,
    ];

    /// Whether this point is one of the 10 planets (`Sun..=Pluto`).
    #[must_use]
    pub const fn is_planet(self) -> bool {
        matches!(
            self,
            Self::Sun
                | Self::Moon
                | Self::Mercury
                | Self::Venus
                | Self::Mars
                | Self::Jupiter
                | Self::Saturn
                | Self::Uranus
                | Self::Neptune
                | Self::Pluto
        )
    }

    /// Whether this point is a house-dependent angle or Arabic lot (omitted when birth time is unknown).
    #[must_use]
    pub const fn requires_birth_time(self) -> bool {
        matches!(
            self,
            Self::PartOfFortune | Self::Ascendant | Self::Midheaven
        )
    }

    /// Classification used to look up body-tiered aspect orbs.
    #[must_use]
    pub const fn orb_tier(self) -> BodyOrbTier {
        match self {
            Self::Sun | Self::Moon => BodyOrbTier::Luminary,
            Self::Mercury | Self::Venus | Self::Mars => BodyOrbTier::Personal,
            Self::Jupiter | Self::Saturn => BodyOrbTier::Social,
            Self::Uranus | Self::Neptune | Self::Pluto => BodyOrbTier::Outer,
            Self::Ascendant | Self::Midheaven => BodyOrbTier::Angle,
            Self::NorthNode | Self::Chiron | Self::PartOfFortune => BodyOrbTier::Point,
        }
    }

    /// Human-readable display label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Sun => "Sun",
            Self::Moon => "Moon",
            Self::Mercury => "Mercury",
            Self::Venus => "Venus",
            Self::Mars => "Mars",
            Self::Jupiter => "Jupiter",
            Self::Saturn => "Saturn",
            Self::Uranus => "Uranus",
            Self::Neptune => "Neptune",
            Self::Pluto => "Pluto",
            Self::NorthNode => "North Node",
            Self::Chiron => "Chiron",
            Self::PartOfFortune => "Part of Fortune",
            Self::Ascendant => "Ascendant",
            Self::Midheaven => "Midheaven",
        }
    }

    /// Convert a standard ephemeris body (excluding Mean/True Node disambiguation handled by caller).
    #[must_use]
    pub const fn from_celestial_body(body: CelestialBody) -> Self {
        match body {
            CelestialBody::Sun => Self::Sun,
            CelestialBody::Moon => Self::Moon,
            CelestialBody::Mercury => Self::Mercury,
            CelestialBody::Venus => Self::Venus,
            CelestialBody::Mars => Self::Mars,
            CelestialBody::Jupiter => Self::Jupiter,
            CelestialBody::Saturn => Self::Saturn,
            CelestialBody::Uranus => Self::Uranus,
            CelestialBody::Neptune => Self::Neptune,
            CelestialBody::Pluto => Self::Pluto,
            CelestialBody::MeanNode | CelestialBody::TrueNode => Self::NorthNode,
            CelestialBody::Chiron => Self::Chiron,
        }
    }
}

impl fmt::Display for ChartPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Choice of Lunar Node calculation for placements and aspects (FR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeMode {
    /// Osculating (True) Lunar Node (default).
    #[default]
    True,
    /// Mean Lunar Node.
    Mean,
}

impl NodeMode {
    #[must_use]
    pub const fn to_celestial_body(self) -> CelestialBody {
        match self {
            Self::True => CelestialBody::TrueNode,
            Self::Mean => CelestialBody::MeanNode,
        }
    }
}

/// Body tier controlling allowable aspect orb widths (wider for luminaries, tighter for outer planets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyOrbTier {
    Luminary,
    Personal,
    Social,
    Outer,
    Angle,
    Point,
}

/// Supported major and optional minor angular aspects (FR-006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectType {
    // Major (Ptolemaic) aspects
    Conjunction,
    Sextile,
    Square,
    Trine,
    Opposition,
    // Optional minor aspects
    SemiSextile,
    SemiSquare,
    Quintile,
    Sesquiquadrate,
    Quincunx,
}

impl AspectType {
    /// The five Ptolemaic major aspects.
    pub const MAJOR: [Self; 5] = [
        Self::Conjunction,
        Self::Sextile,
        Self::Square,
        Self::Trine,
        Self::Opposition,
    ];

    /// The five optional minor aspects.
    pub const MINOR: [Self; 5] = [
        Self::SemiSextile,
        Self::SemiSquare,
        Self::Quintile,
        Self::Sesquiquadrate,
        Self::Quincunx,
    ];

    /// All ten supported aspects (major followed by minor).
    pub const ALL: [Self; 10] = [
        Self::Conjunction,
        Self::Sextile,
        Self::Square,
        Self::Trine,
        Self::Opposition,
        Self::SemiSextile,
        Self::SemiSquare,
        Self::Quintile,
        Self::Sesquiquadrate,
        Self::Quincunx,
    ];

    /// Exact target ecliptic separation in degrees.
    #[must_use]
    pub const fn exact_angle(self) -> f64 {
        match self {
            Self::Conjunction => 0.0,
            Self::SemiSextile => 30.0,
            Self::SemiSquare => 45.0,
            Self::Sextile => 60.0,
            Self::Quintile => 72.0,
            Self::Square => 90.0,
            Self::Trine => 120.0,
            Self::Sesquiquadrate => 135.0,
            Self::Quincunx => 150.0,
            Self::Opposition => 180.0,
        }
    }

    /// `true` for the five major Ptolemaic aspects.
    #[must_use]
    pub const fn is_major(self) -> bool {
        matches!(
            self,
            Self::Conjunction | Self::Sextile | Self::Square | Self::Trine | Self::Opposition
        )
    }

    /// Astrological harmony/tension category for UI coloring and synthesis.
    #[must_use]
    pub const fn nature(self) -> AspectNature {
        match self {
            Self::Conjunction => AspectNature::MajorNeutral,
            Self::Sextile | Self::Trine | Self::Quintile => AspectNature::Harmonious,
            Self::Square | Self::Opposition | Self::SemiSquare | Self::Sesquiquadrate => {
                AspectNature::Challenging
            }
            Self::SemiSextile | Self::Quincunx => AspectNature::Adjustment,
        }
    }

    /// Human-readable aspect name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Conjunction => "Conjunction",
            Self::Sextile => "Sextile",
            Self::Square => "Square",
            Self::Trine => "Trine",
            Self::Opposition => "Opposition",
            Self::SemiSextile => "Semi-sextile",
            Self::SemiSquare => "Semi-square",
            Self::Quintile => "Quintile",
            Self::Sesquiquadrate => "Sesquiquadrate",
            Self::Quincunx => "Quincunx",
        }
    }
}

/// High-level dynamic quality of an aspect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectNature {
    MajorNeutral,
    Harmonious,
    Challenging,
    Adjustment,
}

/// Maximum orbs (in degrees) for a single body tier across aspect classes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TierOrbs {
    /// Conjunction (0°) and Opposition (180°).
    pub conjunction_opposition: f64,
    /// Trine (120°) and Square (90°).
    pub trine_square: f64,
    /// Sextile (60°).
    pub sextile: f64,
    /// Quincunx / Inconjunct (150°).
    pub quincunx: f64,
    /// Other minor aspects (30°, 45°, 72°, 135°).
    pub minor: f64,
}

impl TierOrbs {
    #[must_use]
    pub const fn for_aspect(self, aspect: AspectType) -> f64 {
        match aspect {
            AspectType::Conjunction | AspectType::Opposition => self.conjunction_opposition,
            AspectType::Trine | AspectType::Square => self.trine_square,
            AspectType::Sextile => self.sextile,
            AspectType::Quincunx => self.quincunx,
            AspectType::SemiSextile
            | AspectType::SemiSquare
            | AspectType::Quintile
            | AspectType::Sesquiquadrate => self.minor,
        }
    }
}

/// Explicit, auditable orb table enforcing wider orbs for luminaries and tighter orbs
/// for outer planets and non-planetary points (FR-006).
///
/// For any pair `(A, B)`, the allowed orb is `max(orb(A, aspect), orb(B, aspect))`,
/// matching standard practice so a luminary-outer pair inherits the luminary's orb
/// while an outer-outer pair remains tight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrbTable {
    pub luminary: TierOrbs,
    pub personal: TierOrbs,
    pub social: TierOrbs,
    pub outer: TierOrbs,
    pub angle: TierOrbs,
    pub point: TierOrbs,
    /// Maximum orb (degrees) for the two quincunx legs of a Yod pattern.
    pub yod_quincunx_max_orb: f64,
    /// Maximum total angular span (degrees) for a cluster stellium.
    pub stellium_cluster_max_span: f64,
    /// Maximum gap (degrees) between adjacent planets in a cluster stellium.
    pub stellium_adjacent_max_gap: f64,
    /// Minimum number of planets required to form a stellium.
    pub stellium_min_planets: usize,
}

impl Default for OrbTable {
    fn default() -> Self {
        Self {
            luminary: TierOrbs {
                conjunction_opposition: 8.0,
                trine_square: 7.0,
                sextile: 6.0,
                quincunx: 3.0,
                minor: 2.0,
            },
            personal: TierOrbs {
                conjunction_opposition: 7.0,
                trine_square: 6.0,
                sextile: 5.0,
                quincunx: 2.5,
                minor: 2.0,
            },
            social: TierOrbs {
                conjunction_opposition: 6.0,
                trine_square: 5.0,
                sextile: 4.0,
                quincunx: 2.5,
                minor: 1.5,
            },
            outer: TierOrbs {
                conjunction_opposition: 5.0,
                trine_square: 4.0,
                sextile: 3.0,
                quincunx: 2.0,
                minor: 1.5,
            },
            angle: TierOrbs {
                conjunction_opposition: 6.0,
                trine_square: 5.0,
                sextile: 3.5,
                quincunx: 2.0,
                minor: 1.5,
            },
            point: TierOrbs {
                conjunction_opposition: 4.0,
                trine_square: 3.0,
                sextile: 2.5,
                quincunx: 2.0,
                minor: 1.5,
            },
            yod_quincunx_max_orb: 3.0,
            stellium_cluster_max_span: 15.0,
            stellium_adjacent_max_gap: 8.0,
            stellium_min_planets: 3,
        }
    }
}

impl OrbTable {
    /// Return the tier orb configuration for a single chart point.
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

    /// Maximum allowed orb (degrees) between `a` and `b` for `aspect`.
    #[must_use]
    pub fn max_orb(&self, a: ChartPoint, b: ChartPoint, aspect: AspectType) -> f64 {
        let orb_a = self.tier_for(a).for_aspect(aspect);
        let orb_b = self.tier_for(b).for_aspect(aspect);
        orb_a.max(orb_b)
    }
}

/// Auditable weighting table for element and modality balance scoring.
///
/// Luminaries and Ascendant carry weight `2`, personal planets and Midheaven carry weight `1`
/// (with outer/social planets weighted `1` so both raw counts and weighted points are clear).
#[must_use]
pub const fn synthesis_weight(point: ChartPoint) -> u8 {
    match point {
        ChartPoint::Sun | ChartPoint::Moon | ChartPoint::Ascendant => 2,
        ChartPoint::Mercury
        | ChartPoint::Venus
        | ChartPoint::Mars
        | ChartPoint::Jupiter
        | ChartPoint::Saturn
        | ChartPoint::Uranus
        | ChartPoint::Neptune
        | ChartPoint::Pluto
        | ChartPoint::Midheaven => 1,
        ChartPoint::NorthNode | ChartPoint::Chiron | ChartPoint::PartOfFortune => 0,
    }
}
