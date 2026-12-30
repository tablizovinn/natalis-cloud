// SPDX-License-Identifier: AGPL-3.0-or-later

//! Essential dignities, sign elements/modalities, chart rulers, and balance scoring (FR-006).

use crate::astrology::config::{ChartPoint, synthesis_weight};
use crate::math::ZodiacSign;
use serde::{Deserialize, Serialize};

/// The four classical astrological elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Fire,
    Earth,
    Air,
    Water,
}

/// The three astrological modalities (quadruplicities).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modality {
    Cardinal,
    Fixed,
    Mutable,
}

/// Essential dignity status of a planet in a zodiac sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EssentialDignity {
    Domicile,
    Exaltation,
    Detriment,
    Fall,
    Peregrine,
}

/// Both classical (traditional seven) and modern (outer-planet) rulers of an Ascendant sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChartRuler {
    pub ascendant_sign: ZodiacSign,
    pub traditional: ChartPoint,
    pub modern: ChartPoint,
}

/// Return the classical element of a zodiac sign.
#[must_use]
pub const fn sign_element(sign: ZodiacSign) -> Element {
    match sign {
        ZodiacSign::Aries | ZodiacSign::Leo | ZodiacSign::Sagittarius => Element::Fire,
        ZodiacSign::Taurus | ZodiacSign::Virgo | ZodiacSign::Capricorn => Element::Earth,
        ZodiacSign::Gemini | ZodiacSign::Libra | ZodiacSign::Aquarius => Element::Air,
        ZodiacSign::Cancer | ZodiacSign::Scorpio | ZodiacSign::Pisces => Element::Water,
    }
}

/// Return the modality (quadruplicity) of a zodiac sign.
#[must_use]
pub const fn sign_modality(sign: ZodiacSign) -> Modality {
    match sign {
        ZodiacSign::Aries | ZodiacSign::Cancer | ZodiacSign::Libra | ZodiacSign::Capricorn => {
            Modality::Cardinal
        }
        ZodiacSign::Taurus | ZodiacSign::Leo | ZodiacSign::Scorpio | ZodiacSign::Aquarius => {
            Modality::Fixed
        }
        ZodiacSign::Gemini | ZodiacSign::Virgo | ZodiacSign::Sagittarius | ZodiacSign::Pisces => {
            Modality::Mutable
        }
    }
}

/// Return the traditional and modern planetary rulers for `ascendant_sign`.
#[must_use]
pub const fn chart_ruler_for_sign(ascendant_sign: ZodiacSign) -> ChartRuler {
    let (traditional, modern) = match ascendant_sign {
        ZodiacSign::Aries => (ChartPoint::Mars, ChartPoint::Mars),
        ZodiacSign::Taurus => (ChartPoint::Venus, ChartPoint::Venus),
        ZodiacSign::Gemini => (ChartPoint::Mercury, ChartPoint::Mercury),
        ZodiacSign::Cancer => (ChartPoint::Moon, ChartPoint::Moon),
        ZodiacSign::Leo => (ChartPoint::Sun, ChartPoint::Sun),
        ZodiacSign::Virgo => (ChartPoint::Mercury, ChartPoint::Mercury),
        ZodiacSign::Libra => (ChartPoint::Venus, ChartPoint::Venus),
        ZodiacSign::Scorpio => (ChartPoint::Mars, ChartPoint::Pluto),
        ZodiacSign::Sagittarius => (ChartPoint::Jupiter, ChartPoint::Jupiter),
        ZodiacSign::Capricorn => (ChartPoint::Saturn, ChartPoint::Saturn),
        ZodiacSign::Aquarius => (ChartPoint::Saturn, ChartPoint::Uranus),
        ZodiacSign::Pisces => (ChartPoint::Jupiter, ChartPoint::Neptune),
    };
    ChartRuler {
        ascendant_sign,
        traditional,
        modern,
    }
}

/// Evaluate all essential dignities applicable to `point` in `sign`.
///
/// Uses the classical Ptolemaic table for the seven traditional planets (Sun..Saturn)
/// plus modern domicile/detriment assignments for Uranus, Neptune, and Pluto.
/// Non-planetary points (Nodes, Chiron, Part of Fortune, Angles) return `None`.
///
/// Note: Mercury in Virgo holds both `[Domicile, Exaltation]`, and Mercury in Pisces holds
/// both `[Detriment, Fall]`. All other non-peregrine placements return a single dignity.
#[must_use]
pub fn essential_dignities(point: ChartPoint, sign: ZodiacSign) -> Option<Vec<EssentialDignity>> {
    if !point.is_planet() {
        return None;
    }

    let mut list = Vec::new();
    if is_domicile(point, sign) {
        list.push(EssentialDignity::Domicile);
    }
    if is_exaltation(point, sign) {
        list.push(EssentialDignity::Exaltation);
    }
    if is_detriment(point, sign) {
        list.push(EssentialDignity::Detriment);
    }
    if is_fall(point, sign) {
        list.push(EssentialDignity::Fall);
    }
    if list.is_empty() {
        list.push(EssentialDignity::Peregrine);
    }
    Some(list)
}

/// Primary essential dignity for summary display (`Domicile` > `Exaltation` > `Detriment` > `Fall` > `Peregrine`).
#[must_use]
pub fn primary_dignity(point: ChartPoint, sign: ZodiacSign) -> Option<EssentialDignity> {
    essential_dignities(point, sign).and_then(|v| v.first().copied())
}

const fn is_domicile(point: ChartPoint, sign: ZodiacSign) -> bool {
    matches!(
        (point, sign),
        (ChartPoint::Sun, ZodiacSign::Leo)
            | (ChartPoint::Moon, ZodiacSign::Cancer)
            | (ChartPoint::Mercury, ZodiacSign::Gemini | ZodiacSign::Virgo)
            | (ChartPoint::Venus, ZodiacSign::Taurus | ZodiacSign::Libra)
            | (ChartPoint::Mars, ZodiacSign::Aries | ZodiacSign::Scorpio)
            | (
                ChartPoint::Jupiter,
                ZodiacSign::Sagittarius | ZodiacSign::Pisces
            )
            | (
                ChartPoint::Saturn,
                ZodiacSign::Capricorn | ZodiacSign::Aquarius
            )
            | (ChartPoint::Uranus, ZodiacSign::Aquarius)
            | (ChartPoint::Neptune, ZodiacSign::Pisces)
            | (ChartPoint::Pluto, ZodiacSign::Scorpio)
    )
}

const fn is_exaltation(point: ChartPoint, sign: ZodiacSign) -> bool {
    matches!(
        (point, sign),
        (ChartPoint::Sun, ZodiacSign::Aries)
            | (ChartPoint::Moon, ZodiacSign::Taurus)
            | (ChartPoint::Mercury, ZodiacSign::Virgo)
            | (ChartPoint::Venus, ZodiacSign::Pisces)
            | (ChartPoint::Mars, ZodiacSign::Capricorn)
            | (ChartPoint::Jupiter, ZodiacSign::Cancer)
            | (ChartPoint::Saturn, ZodiacSign::Libra)
    )
}

const fn is_detriment(point: ChartPoint, sign: ZodiacSign) -> bool {
    matches!(
        (point, sign),
        (ChartPoint::Sun, ZodiacSign::Aquarius)
            | (ChartPoint::Moon, ZodiacSign::Capricorn)
            | (
                ChartPoint::Mercury,
                ZodiacSign::Sagittarius | ZodiacSign::Pisces
            )
            | (ChartPoint::Venus, ZodiacSign::Scorpio | ZodiacSign::Aries)
            | (ChartPoint::Mars, ZodiacSign::Libra | ZodiacSign::Taurus)
            | (ChartPoint::Jupiter, ZodiacSign::Gemini | ZodiacSign::Virgo)
            | (ChartPoint::Saturn, ZodiacSign::Cancer | ZodiacSign::Leo)
            | (ChartPoint::Uranus, ZodiacSign::Leo)
            | (ChartPoint::Neptune, ZodiacSign::Virgo)
            | (ChartPoint::Pluto, ZodiacSign::Taurus)
    )
}

const fn is_fall(point: ChartPoint, sign: ZodiacSign) -> bool {
    matches!(
        (point, sign),
        (ChartPoint::Sun, ZodiacSign::Libra)
            | (ChartPoint::Moon, ZodiacSign::Scorpio)
            | (ChartPoint::Mercury, ZodiacSign::Pisces)
            | (ChartPoint::Venus, ZodiacSign::Virgo)
            | (ChartPoint::Mars, ZodiacSign::Cancer)
            | (ChartPoint::Jupiter, ZodiacSign::Capricorn)
            | (ChartPoint::Saturn, ZodiacSign::Aries)
    )
}

/// Counts and weighted scores across the four elements.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ElementBalance {
    pub fire_planets: u8,
    pub earth_planets: u8,
    pub air_planets: u8,
    pub water_planets: u8,
    pub fire_weight: u8,
    pub earth_weight: u8,
    pub air_weight: u8,
    pub water_weight: u8,
}

/// Counts and weighted scores across the three modalities.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModalityBalance {
    pub cardinal_planets: u8,
    pub fixed_planets: u8,
    pub mutable_planets: u8,
    pub cardinal_weight: u8,
    pub fixed_weight: u8,
    pub mutable_weight: u8,
}

/// Compute element and modality distributions from `(ChartPoint, ZodiacSign)` pairs.
///
/// Raw planet counts tally the 10 planets (`Sun..=Pluto`); weighted scores apply
/// [`synthesis_weight`] (Sun/Moon/ASC = 2, remaining planets & MC = 1).
#[must_use]
pub fn compute_balance(entries: &[(ChartPoint, ZodiacSign)]) -> (ElementBalance, ModalityBalance) {
    let mut elements = ElementBalance::default();
    let mut modalities = ModalityBalance::default();

    for &(point, sign) in entries {
        let w = synthesis_weight(point);
        let is_planet = point.is_planet();

        match sign_element(sign) {
            Element::Fire => {
                if is_planet {
                    elements.fire_planets += 1;
                }
                elements.fire_weight += w;
            }
            Element::Earth => {
                if is_planet {
                    elements.earth_planets += 1;
                }
                elements.earth_weight += w;
            }
            Element::Air => {
                if is_planet {
                    elements.air_planets += 1;
                }
                elements.air_weight += w;
            }
            Element::Water => {
                if is_planet {
                    elements.water_planets += 1;
                }
                elements.water_weight += w;
            }
        }

        match sign_modality(sign) {
            Modality::Cardinal => {
                if is_planet {
                    modalities.cardinal_planets += 1;
                }
                modalities.cardinal_weight += w;
            }
            Modality::Fixed => {
                if is_planet {
                    modalities.fixed_planets += 1;
                }
                modalities.fixed_weight += w;
            }
            Modality::Mutable => {
                if is_planet {
                    modalities.mutable_planets += 1;
                }
                modalities.mutable_weight += w;
            }
        }
    }

    (elements, modalities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classical_and_modern_dignities_verified() {
        assert_eq!(
            essential_dignities(ChartPoint::Sun, ZodiacSign::Leo),
            Some(vec![EssentialDignity::Domicile])
        );
        assert_eq!(
            essential_dignities(ChartPoint::Sun, ZodiacSign::Aquarius),
            Some(vec![EssentialDignity::Detriment])
        );
        assert_eq!(
            essential_dignities(ChartPoint::Sun, ZodiacSign::Aries),
            Some(vec![EssentialDignity::Exaltation])
        );
        assert_eq!(
            essential_dignities(ChartPoint::Sun, ZodiacSign::Libra),
            Some(vec![EssentialDignity::Fall])
        );
        // Mercury in Virgo is both Domicile and Exaltation; in Pisces both Detriment and Fall.
        assert_eq!(
            essential_dignities(ChartPoint::Mercury, ZodiacSign::Virgo),
            Some(vec![
                EssentialDignity::Domicile,
                EssentialDignity::Exaltation
            ])
        );
        assert_eq!(
            essential_dignities(ChartPoint::Mercury, ZodiacSign::Pisces),
            Some(vec![EssentialDignity::Detriment, EssentialDignity::Fall])
        );
        // Saturn in Aquarius is traditional Domicile; Uranus in Aquarius is modern Domicile.
        assert_eq!(
            primary_dignity(ChartPoint::Saturn, ZodiacSign::Aquarius),
            Some(EssentialDignity::Domicile)
        );
        assert_eq!(
            primary_dignity(ChartPoint::Uranus, ZodiacSign::Aquarius),
            Some(EssentialDignity::Domicile)
        );
        // Non-planets have no essential dignity.
        assert_eq!(
            essential_dignities(ChartPoint::Chiron, ZodiacSign::Aries),
            None
        );
        assert_eq!(
            essential_dignities(ChartPoint::NorthNode, ZodiacSign::Leo),
            None
        );
    }

    #[test]
    fn chart_rulers_preserve_traditional_and_modern() {
        let scorpio = chart_ruler_for_sign(ZodiacSign::Scorpio);
        assert_eq!(scorpio.traditional, ChartPoint::Mars);
        assert_eq!(scorpio.modern, ChartPoint::Pluto);

        let aquarius = chart_ruler_for_sign(ZodiacSign::Aquarius);
        assert_eq!(aquarius.traditional, ChartPoint::Saturn);
        assert_eq!(aquarius.modern, ChartPoint::Uranus);

        let pisces = chart_ruler_for_sign(ZodiacSign::Pisces);
        assert_eq!(pisces.traditional, ChartPoint::Jupiter);
        assert_eq!(pisces.modern, ChartPoint::Neptune);
    }
}
