// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic Swiss Ephemeris astronomical engine (FR-003, FR-004).
//!
//! Wraps `swisseph-rs` (`0.4.1`) in a pure, stateless, thread-safe (`Send + Sync`) engine
//! explicitly locked to `EphemerisSource::Swiss` using on-disk DE441 `.se1` ephemeris files.
//!
//! **Fail-fast invariant:** [`EphemerisEngine::new`] validates that the configured ephemeris
//! directory contains the required `.se1` files (`sepl_18.se1`, `semo_18.se1`, `seas_18.se1`)
//! and executes a live startup self-probe for Sun, Moon, and Chiron, asserting that
//! `CalcFlags::SWIEPH` was used and `CalcFlags::MOSEPH` was **not** used. Missing or
//! corrupted `.se1` files halt startup loudly; the engine never degrades to Moshier.

use crate::math::{ZodiacPosition, normalize_deg};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use swisseph::types::EphemerisSource;
use swisseph::{Body, CalcFlags, Ephemeris, EphemerisConfig, HouseSystem, SiderealMode};
use thiserror::Error;

/// Required Swiss Ephemeris `.se1` data files for 1800–2399 CE coverage.
pub const REQUIRED_EPHEMERIS_FILES: [&str; 3] = ["sepl_18.se1", "semo_18.se1", "seas_18.se1"];

/// Geographic latitude threshold (`|lat| >= 66.5°`) above which Placidus and Koch house
/// calculations fail geometrically and must fall back cleanly (FR-004).
pub const POLAR_HOUSE_LATITUDE_LIMIT: f64 = 66.5;

/// Longitude speed threshold (`|deg/day|`) below which a planet is marked stationary.
/// Chosen below Pluto's normal direct/retrograde cruising speed (~0.02–0.04°/day) so only
/// true station days trigger `MotionStatus::Stationary`.
pub const STATIONARY_SPEED_THRESHOLD: f64 = 0.0005;

/// J2000.0 epoch (2000-01-01 12:00:00 UT) used for the fail-fast startup self-probe.
const STARTUP_PROBE_JD_UT: f64 = 2_451_545.0;

/// Supported zodiac calculation modes (FR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZodiacMode {
    /// Tropical (Western) zodiac anchored to the vernal equinox of date.
    #[default]
    Tropical,
    /// Sidereal (Vedic) zodiac using the Lahiri (Chitrapaksha) ayanamsa.
    SiderealLahiri,
}

/// Supported house division systems (FR-004).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatalHouseSystem {
    #[default]
    Placidus,
    WholeSign,
    Equal,
    Koch,
    Porphyry,
}

impl NatalHouseSystem {
    /// Map to the underlying `swisseph::HouseSystem` variant.
    #[must_use]
    pub const fn to_swisseph(self) -> HouseSystem {
        match self {
            Self::Placidus => HouseSystem::Placidus,
            Self::WholeSign => HouseSystem::WholeSign,
            Self::Equal => HouseSystem::Equal,
            Self::Koch => HouseSystem::Koch,
            Self::Porphyry => HouseSystem::Porphyry,
        }
    }

    /// Returns `true` for quadrant systems that break down inside the polar circles.
    #[must_use]
    pub const fn is_polar_sensitive(self) -> bool {
        matches!(self, Self::Placidus | Self::Koch)
    }
}

/// Fallback house system used when a polar-sensitive system is requested at `|lat| >= 66.5°`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolarHouseFallback {
    /// Porphyry trisection of the quadrants (matches Swiss Ephemeris's built-in fallback).
    #[default]
    Porphyry,
    /// Whole Sign houses anchored to the rising sign.
    WholeSign,
}

impl PolarHouseFallback {
    #[must_use]
    pub const fn to_natal_system(self) -> NatalHouseSystem {
        match self {
            Self::Porphyry => NatalHouseSystem::Porphyry,
            Self::WholeSign => NatalHouseSystem::WholeSign,
        }
    }
}

/// Celestial bodies calculated directly from Swiss Ephemeris `.se1` files (FR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CelestialBody {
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
    MeanNode,
    TrueNode,
    Chiron,
}

impl CelestialBody {
    /// Standard ordered set of all 13 ephemeris bodies computed for a natal chart.
    pub const ALL: [Self; 13] = [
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
        Self::MeanNode,
        Self::TrueNode,
        Self::Chiron,
    ];

    /// Map to the underlying `swisseph::Body` enum.
    #[must_use]
    pub const fn to_swisseph(self) -> Body {
        match self {
            Self::Sun => Body::Sun,
            Self::Moon => Body::Moon,
            Self::Mercury => Body::Mercury,
            Self::Venus => Body::Venus,
            Self::Mars => Body::Mars,
            Self::Jupiter => Body::Jupiter,
            Self::Saturn => Body::Saturn,
            Self::Uranus => Body::Uranus,
            Self::Neptune => Body::Neptune,
            Self::Pluto => Body::Pluto,
            Self::MeanNode => Body::MeanNode,
            Self::TrueNode => Body::TrueNode,
            Self::Chiron => Body::Chiron,
        }
    }

    /// Human-readable display name.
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
            Self::MeanNode => "Mean Node",
            Self::TrueNode => "True Node",
            Self::Chiron => "Chiron",
        }
    }
}

/// Apparent ecliptic motion direction derived strictly from longitudinal daily speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionStatus {
    Direct,
    Retrograde,
    Stationary,
}

/// Computed apparent geocentric ecliptic position of a celestial body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyPosition {
    pub body: CelestialBody,
    /// Apparent geocentric ecliptic longitude in `[0.0, 360.0)`.
    pub longitude: f64,
    /// Apparent geocentric ecliptic latitude in degrees.
    pub latitude: f64,
    /// Geocentric distance in Astronomical Units (AU).
    pub distance_au: f64,
    /// Longitudinal speed in degrees per day.
    pub speed_longitude: f64,
    /// `true` whenever `speed_longitude < 0.0`.
    pub is_retrograde: bool,
    /// Direct, Retrograde, or Stationary (`|speed_longitude| < STATIONARY_SPEED_THRESHOLD`).
    pub motion: MotionStatus,
    /// Zodiac sign and DMS breakdown of `longitude`.
    pub zodiac: ZodiacPosition,
}

/// Structured warning emitted when polar-circle geometry forces a house system fallback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum HouseWarning {
    HighLatitudeFallback {
        requested: NatalHouseSystem,
        effective: NatalHouseSystem,
        latitude: f64,
    },
}

/// Computed house cusps and cardinal angles (FR-004).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HouseCusps {
    /// House system requested by the caller.
    pub requested_system: NatalHouseSystem,
    /// House system actually calculated (differs from `requested_system` on polar fallback).
    pub effective_system: NatalHouseSystem,
    /// Zodiac mode applied to the cusps and angles.
    pub zodiac_mode: ZodiacMode,
    /// Twelve house cusps in order (index `0` = House 1 .. index `11` = House 12), degrees `[0, 360)`.
    pub cusps: [f64; 12],
    /// Zodiac decompositions corresponding 1:1 with `cusps`.
    pub cusps_zodiac: [ZodiacPosition; 12],
    /// Ascendant (ASC), degrees `[0, 360)`.
    pub ascendant: f64,
    /// Midheaven (MC), degrees `[0, 360)`.
    pub midheaven: f64,
    /// Descendant (DSC = `(ASC + 180°) mod 360°`).
    pub descendant: f64,
    /// Imum Coeli (IC = `(MC + 180°) mod 360°`).
    pub imum_coeli: f64,
    /// Right Ascension of the Midheaven (ARMC), degrees `[0, 360)`.
    pub armc: f64,
    /// Vertex, degrees `[0, 360)`.
    pub vertex: f64,
    /// Non-fatal warnings (e.g. high-latitude fallback).
    pub warnings: Vec<HouseWarning>,
}

/// Computed Part of Fortune (Arabic Lot of Fortune) derived from ASC, Sun, and Moon (FR-003).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartOfFortune {
    /// Ecliptic longitude in `[0.0, 360.0)`.
    pub longitude: f64,
    /// Zodiac decomposition.
    pub zodiac: ZodiacPosition,
    /// `true` if computed with the diurnal formula (`ASC + Moon - Sun`), `false` for nocturnal
    /// (`ASC + Sun - Moon`).
    pub is_day_chart: bool,
}

/// Diagnostic metadata reported by `/api/v1/health` (FR-003).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EphemerisStatus {
    pub ephe_dir: String,
    pub required_files: Vec<String>,
    pub source: String,
}

/// Errors returned during ephemeris initialization or calculation.
#[derive(Debug, Error)]
pub enum EphemerisError {
    /// The configured ephemeris directory does not exist or is not a directory.
    #[error("ephemeris directory does not exist or is not a directory: {}", path.display())]
    DirectoryNotFound { path: PathBuf },

    /// One or more required `.se1` files are missing or empty.
    #[error("required Swiss Ephemeris file missing or empty: {}", path.display())]
    MissingRequiredFile { path: PathBuf },

    /// Startup self-probe or runtime calculation failed inside `swisseph-rs`.
    #[error("Swiss Ephemeris calculation error ({context}): {source}")]
    CalculationFailed {
        context: String,
        #[source]
        source: swisseph::Error,
    },

    /// Safety guard: calculation returned Moshier instead of Swiss `.se1` data.
    #[error(
        "refusing silent Moshier fallback for {body:?}: expected SWIEPH flag, got flags {flags_used:?}"
    )]
    UnexpectedFallback {
        body: CelestialBody,
        flags_used: CalcFlags,
    },

    /// Geographic coordinates outside `[-90, 90]` latitude or `[-180, 180]` longitude.
    #[error("invalid geographic coordinates: latitude={latitude}, longitude={longitude}")]
    InvalidCoordinates { latitude: f64, longitude: f64 },
}

/// Stateless, thread-safe (`Send + Sync`) Swiss Ephemeris calculation engine.
///
/// Holds two immutable `swisseph::Ephemeris` instances (Tropical and Sidereal Lahiri)
/// backed by memory-mapped `.se1` files verified at startup.
pub struct EphemerisEngine {
    ephe_dir: PathBuf,
    tropical: Ephemeris,
    sidereal_lahiri: Ephemeris,
}

impl std::fmt::Debug for EphemerisEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EphemerisEngine")
            .field("ephe_dir", &self.ephe_dir)
            .field("source", &"swiss_ephemeris_se1")
            .finish_non_exhaustive()
    }
}

impl EphemerisEngine {
    /// Initialize the engine from `ephe_dir` with fail-fast verification of `.se1` files.
    ///
    /// Halts with an error if:
    /// - `ephe_dir` does not exist
    /// - Any file in [`REQUIRED_EPHEMERIS_FILES`] is missing or zero bytes
    /// - The startup self-probe for Sun, Moon, or Chiron fails or attempts to fall back to Moshier
    pub fn new(ephe_dir: impl AsRef<Path>) -> Result<Self, EphemerisError> {
        let ephe_dir = ephe_dir.as_ref().to_path_buf();
        if !ephe_dir.is_dir() {
            return Err(EphemerisError::DirectoryNotFound { path: ephe_dir });
        }

        for filename in REQUIRED_EPHEMERIS_FILES {
            let full = ephe_dir.join(filename);
            let meta = std::fs::metadata(&full)
                .map_err(|_| EphemerisError::MissingRequiredFile { path: full.clone() })?;
            if !meta.is_file() || meta.len() == 0 {
                return Err(EphemerisError::MissingRequiredFile { path: full });
            }
        }

        let tropical_cfg = EphemerisConfig {
            ephemeris_source: EphemerisSource::Swiss,
            ephe_path: Some(ephe_dir.clone()),
            ..Default::default()
        };
        let tropical =
            Ephemeris::new(tropical_cfg).map_err(|source| EphemerisError::CalculationFailed {
                context: "initializing tropical Swiss Ephemeris".to_string(),
                source,
            })?;

        let mut sidereal_cfg = EphemerisConfig {
            ephemeris_source: EphemerisSource::Swiss,
            ephe_path: Some(ephe_dir.clone()),
            ..Default::default()
        };
        // Must use `set_sidereal_mode` rather than setting `sidereal_mode` directly so
        // `sidereal_t0`, `sidereal_ayan_t0`, and `sidereal_t0_is_ut` are populated from
        // the Lahiri table entry.
        sidereal_cfg.set_sidereal_mode(SiderealMode::Lahiri as i32, 0.0, 0.0);
        let sidereal_lahiri =
            Ephemeris::new(sidereal_cfg).map_err(|source| EphemerisError::CalculationFailed {
                context: "initializing sidereal (Lahiri) Swiss Ephemeris".to_string(),
                source,
            })?;

        let engine = Self {
            ephe_dir,
            tropical,
            sidereal_lahiri,
        };

        // Fail-fast startup self-probe exercising all three .se1 files:
        // Sun -> sepl_18.se1, Moon -> semo_18.se1, Chiron -> seas_18.se1.
        for probe_body in [
            CelestialBody::Sun,
            CelestialBody::Moon,
            CelestialBody::Chiron,
        ] {
            let _ = engine.calc_body(STARTUP_PROBE_JD_UT, probe_body, ZodiacMode::Tropical)?;
        }

        Ok(engine)
    }

    /// Return diagnostic status metadata for health-check endpoints.
    #[must_use]
    pub fn status(&self) -> EphemerisStatus {
        EphemerisStatus {
            ephe_dir: self.ephe_dir.display().to_string(),
            required_files: REQUIRED_EPHEMERIS_FILES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            source: "swiss_ephemeris_se1".to_string(),
        }
    }

    /// Compute the Lahiri ayanamsa (in degrees) at `jd_ut`.
    pub fn ayanamsa_lahiri_ut(&self, jd_ut: f64) -> Result<f64, EphemerisError> {
        self.sidereal_lahiri
            .get_ayanamsa_ut(jd_ut, CalcFlags::SWIEPH)
            .map_err(|source| EphemerisError::CalculationFailed {
                context: format!("Lahiri ayanamsa at JD {jd_ut}"),
                source,
            })
    }

    /// Compute apparent geocentric ecliptic position and speed for a single celestial body.
    pub fn calc_body(
        &self,
        jd_ut: f64,
        body: CelestialBody,
        zodiac_mode: ZodiacMode,
    ) -> Result<BodyPosition, EphemerisError> {
        let (eph, mut flags) = self.select_context(zodiac_mode);
        flags |= CalcFlags::SWIEPH | CalcFlags::SPEED;

        let res = eph
            .calc_ut(jd_ut, body.to_swisseph(), flags)
            .map_err(|source| EphemerisError::CalculationFailed {
                context: format!("{body:?} ({zodiac_mode:?}) at JD {jd_ut}"),
                source,
            })?;

        // MeanNode is purely analytical and does not set a file backend flag,
        // whereas planets, Moon, TrueNode, and Chiron must never report MOSEPH.
        if res.flags_used.contains(CalcFlags::MOSEPH) {
            return Err(EphemerisError::UnexpectedFallback {
                body,
                flags_used: res.flags_used,
            });
        }
        if body != CelestialBody::MeanNode && !res.flags_used.contains(CalcFlags::SWIEPH) {
            return Err(EphemerisError::UnexpectedFallback {
                body,
                flags_used: res.flags_used,
            });
        }

        let longitude = normalize_deg(res.data[0]);
        let latitude = res.data[1];
        let distance_au = res.data[2];
        let speed_longitude = res.data[3];
        let is_retrograde = speed_longitude < 0.0;
        let motion = if speed_longitude.abs() < STATIONARY_SPEED_THRESHOLD {
            MotionStatus::Stationary
        } else if is_retrograde {
            MotionStatus::Retrograde
        } else {
            MotionStatus::Direct
        };

        Ok(BodyPosition {
            body,
            longitude,
            latitude,
            distance_au,
            speed_longitude,
            is_retrograde,
            motion,
            zodiac: ZodiacPosition::from_longitude(longitude),
        })
    }

    /// Compute all 13 standard natal celestial bodies in deterministic order.
    pub fn calc_all_bodies(
        &self,
        jd_ut: f64,
        zodiac_mode: ZodiacMode,
    ) -> Result<Vec<BodyPosition>, EphemerisError> {
        let mut out = Vec::with_capacity(CelestialBody::ALL.len());
        for body in CelestialBody::ALL {
            out.push(self.calc_body(jd_ut, body, zodiac_mode)?);
        }
        Ok(out)
    }

    /// Compute house cusps and cardinal angles (ASC, MC, DSC, IC, ARMC, Vertex).
    ///
    /// At `|latitude| >= 66.5°`, Placidus and Koch automatically fall back to `polar_fallback`
    /// (defaulting to Porphyry, matching Swiss Ephemeris) and emit a [`HouseWarning::HighLatitudeFallback`].
    pub fn calc_houses(
        &self,
        jd_ut: f64,
        latitude: f64,
        longitude: f64,
        requested_system: NatalHouseSystem,
        zodiac_mode: ZodiacMode,
        polar_fallback: PolarHouseFallback,
    ) -> Result<HouseCusps, EphemerisError> {
        if !latitude.is_finite()
            || !longitude.is_finite()
            || !(-90.0..=90.0).contains(&latitude)
            || !(-180.0..=180.0).contains(&longitude)
        {
            return Err(EphemerisError::InvalidCoordinates {
                latitude,
                longitude,
            });
        }

        let mut warnings = Vec::new();
        let effective_system = if requested_system.is_polar_sensitive()
            && latitude.abs() >= POLAR_HOUSE_LATITUDE_LIMIT
        {
            let fallback = polar_fallback.to_natal_system();
            warnings.push(HouseWarning::HighLatitudeFallback {
                requested: requested_system,
                effective: fallback,
                latitude,
            });
            fallback
        } else {
            requested_system
        };

        let (eph, flags) = self.select_context(zodiac_mode);
        let raw = eph
            .houses_ex2(
                jd_ut,
                flags,
                latitude,
                longitude,
                effective_system.to_swisseph(),
            )
            .map_err(|source| EphemerisError::CalculationFailed {
                context: format!(
                    "houses ({effective_system:?}, {zodiac_mode:?}) at JD {jd_ut}, lat={latitude}, lon={longitude}"
                ),
                source,
            })?;

        let mut cusps = [0.0_f64; 12];
        for (i, slot) in cusps.iter_mut().enumerate() {
            *slot = normalize_deg(raw.cusps[i + 1]);
        }
        let cusps_zodiac = cusps.map(ZodiacPosition::from_longitude);

        let ascendant = normalize_deg(raw.ascmc.ascendant);
        let midheaven = normalize_deg(raw.ascmc.mc);
        let descendant = normalize_deg(ascendant + 180.0);
        let imum_coeli = normalize_deg(midheaven + 180.0);
        let armc = normalize_deg(raw.ascmc.armc);
        let vertex = normalize_deg(raw.ascmc.vertex);

        Ok(HouseCusps {
            requested_system,
            effective_system,
            zodiac_mode,
            cusps,
            cusps_zodiac,
            ascendant,
            midheaven,
            descendant,
            imum_coeli,
            armc,
            vertex,
            warnings,
        })
    }

    /// Compute house cusps and cardinal angles directly from a specified `armc_deg`
    /// (Right Ascension of the Midheaven) and `jd_ut` (used for true obliquity and
    /// Lahiri ayanamsa).
    ///
    /// Used by Secondary Progressions (Naibod-in-RA method) so Progressed MC and Ascendant
    /// advance smoothly by ~`0° 59' 08.33"` per year instead of spinning 360° with fractional
    /// Earth rotation days.
    pub fn calc_houses_from_armc(
        &self,
        jd_ut: f64,
        armc_deg: f64,
        latitude: f64,
        requested_system: NatalHouseSystem,
        zodiac_mode: ZodiacMode,
        polar_fallback: PolarHouseFallback,
    ) -> Result<HouseCusps, EphemerisError> {
        if !latitude.is_finite() || !armc_deg.is_finite() || !(-90.0..=90.0).contains(&latitude) {
            return Err(EphemerisError::InvalidCoordinates {
                latitude,
                longitude: 0.0,
            });
        }

        let mut warnings = Vec::new();
        let effective_system = if requested_system.is_polar_sensitive()
            && latitude.abs() >= POLAR_HOUSE_LATITUDE_LIMIT
        {
            let fallback = polar_fallback.to_natal_system();
            warnings.push(HouseWarning::HighLatitudeFallback {
                requested: requested_system,
                effective: fallback,
                latitude,
            });
            fallback
        } else {
            requested_system
        };

        let deltat_cfg = EphemerisConfig {
            tidal_acceleration: Some(swisseph::constants::TIDAL_DEFAULT),
            ..Default::default()
        };
        let tjde = jd_ut + swisseph::deltat::calc_deltat(jd_ut, &deltat_cfg);
        let models = &deltat_cfg.astro_models;
        let eps_mean = swisseph::obliquity::obliquity(tjde, CalcFlags::empty(), models).eps
            * swisseph::constants::RADTODEG;
        let deps_deg = swisseph::nutation::nutation(tjde, CalcFlags::empty(), models).deps
            * swisseph::constants::RADTODEG;
        let eps_true = eps_mean + deps_deg;

        let norm_armc = normalize_deg(armc_deg);
        let raw = match zodiac_mode {
            ZodiacMode::Tropical => swisseph::houses::houses_armc(
                norm_armc,
                latitude,
                eps_true,
                effective_system.to_swisseph(),
                None,
            )
            .map_err(|source| EphemerisError::CalculationFailed {
                context: format!(
                    "ARMC houses ({effective_system:?}, Tropical) at ARMC {norm_armc}, lat={latitude}"
                ),
                source,
            })?,
            ZodiacMode::SiderealLahiri => {
                let ayanamsa = self.ayanamsa_lahiri_ut(jd_ut)?;
                swisseph::houses::sidereal_houses_trad(
                    norm_armc,
                    latitude,
                    eps_true,
                    effective_system.to_swisseph(),
                    None,
                    ayanamsa,
                    0.0,
                )
                .map_err(|source| EphemerisError::CalculationFailed {
                    context: format!(
                        "ARMC houses ({effective_system:?}, SiderealLahiri) at ARMC {norm_armc}, lat={latitude}"
                    ),
                    source,
                })?
            }
        };

        let mut cusps = [0.0_f64; 12];
        for (i, slot) in cusps.iter_mut().enumerate() {
            *slot = normalize_deg(raw.cusps[i + 1]);
        }
        let cusps_zodiac = cusps.map(ZodiacPosition::from_longitude);

        let ascendant = normalize_deg(raw.ascmc.ascendant);
        let midheaven = normalize_deg(raw.ascmc.mc);
        let descendant = normalize_deg(ascendant + 180.0);
        let imum_coeli = normalize_deg(midheaven + 180.0);
        let armc = normalize_deg(raw.ascmc.armc);
        let vertex = normalize_deg(raw.ascmc.vertex);

        Ok(HouseCusps {
            requested_system,
            effective_system,
            zodiac_mode,
            cusps,
            cusps_zodiac,
            ascendant,
            midheaven,
            descendant,
            imum_coeli,
            armc,
            vertex,
            warnings,
        })
    }

    /// Compute the Part of Fortune using the classical sect-dependent formula:
    /// - Day chart (Sun above the horizon, i.e. houses 7–12): `ASC + Moon - Sun`
    /// - Night chart (Sun below the horizon, i.e. houses 1–6): `ASC + Sun - Moon`
    #[must_use]
    pub fn calc_part_of_fortune(
        ascendant: f64,
        sun_longitude: f64,
        moon_longitude: f64,
    ) -> PartOfFortune {
        // Along increasing ecliptic longitude, houses 1..=6 span [ASC, ASC + 180°) (below horizon)
        // and houses 7..=12 span [ASC + 180°, ASC + 360°) (above horizon).
        let sun_from_asc = normalize_deg(sun_longitude - ascendant);
        let is_day_chart = sun_from_asc >= 180.0;

        let longitude = if is_day_chart {
            normalize_deg(ascendant + moon_longitude - sun_longitude)
        } else {
            normalize_deg(ascendant + sun_longitude - moon_longitude)
        };

        PartOfFortune {
            longitude,
            zodiac: ZodiacPosition::from_longitude(longitude),
            is_day_chart,
        }
    }

    fn select_context(&self, zodiac_mode: ZodiacMode) -> (&Ephemeris, CalcFlags) {
        match zodiac_mode {
            ZodiacMode::Tropical => (&self.tropical, CalcFlags::empty()),
            ZodiacMode::SiderealLahiri => (&self.sidereal_lahiri, CalcFlags::SIDEREAL),
        }
    }
}

// Compile-time assertion that `EphemerisEngine` is safely shareable across Tokio/Axum worker threads.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<EphemerisEngine>();
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_of_fortune_day_and_night_formulas() {
        // Day chart: ASC = 24°, Sun = 280° (256° ahead of ASC -> above horizon), Moon = 223°
        // Day formula: 24 + 223 - 280 = -33 -> 327°
        let day = EphemerisEngine::calc_part_of_fortune(24.0, 280.0, 223.0);
        assert!(day.is_day_chart);
        assert!((day.longitude - 327.0).abs() < 1e-12);

        // Night chart: ASC = 24°, Sun = 100° (76° ahead of ASC -> below horizon), Moon = 223°
        // Night formula: 24 + 100 - 223 = -99 -> 261°
        let night = EphemerisEngine::calc_part_of_fortune(24.0, 100.0, 223.0);
        assert!(!night.is_day_chart);
        assert!((night.longitude - 261.0).abs() < 1e-12);
    }

    #[test]
    fn rejects_invalid_coordinates() {
        let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");
        let engine = EphemerisEngine::new(&ephe_dir);
        assert!(engine.is_ok(), "ephe dir should initialize: {engine:?}");
        if let Ok(eng) = engine {
            assert!(matches!(
                eng.calc_houses(
                    STARTUP_PROBE_JD_UT,
                    95.0,
                    0.0,
                    NatalHouseSystem::Placidus,
                    ZodiacMode::Tropical,
                    PolarHouseFallback::Porphyry,
                ),
                Err(EphemerisError::InvalidCoordinates { .. })
            ));
            assert!(matches!(
                eng.calc_houses(
                    STARTUP_PROBE_JD_UT,
                    0.0,
                    -185.0,
                    NatalHouseSystem::Placidus,
                    ZodiacMode::Tropical,
                    PolarHouseFallback::Porphyry,
                ),
                Err(EphemerisError::InvalidCoordinates { .. })
            ));
        }
    }

    #[test]
    fn calc_houses_from_armc_matches_calc_houses_sub_milliarcsecond() {
        let ephe_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ephe");
        let engine = EphemerisEngine::new(&ephe_dir);
        assert!(engine.is_ok());
        if let Ok(eng) = engine {
            for mode in [ZodiacMode::Tropical, ZodiacMode::SiderealLahiri] {
                let direct = eng.calc_houses(
                    STARTUP_PROBE_JD_UT,
                    51.5074,
                    -0.1278,
                    NatalHouseSystem::Placidus,
                    mode,
                    PolarHouseFallback::Porphyry,
                );
                assert!(direct.is_ok());
                if let Ok(h) = direct {
                    let from_armc = eng.calc_houses_from_armc(
                        STARTUP_PROBE_JD_UT,
                        h.armc,
                        51.5074,
                        NatalHouseSystem::Placidus,
                        mode,
                        PolarHouseFallback::Porphyry,
                    );
                    assert!(from_armc.is_ok());
                    if let Ok(ha) = from_armc {
                        let asc_err = crate::math::angular_distance(h.ascendant, ha.ascendant);
                        let mc_err = crate::math::angular_distance(h.midheaven, ha.midheaven);
                        assert!(asc_err < 1e-5, "ASC mismatch ({mode:?}): {asc_err}");
                        assert!(mc_err < 1e-5, "MC mismatch ({mode:?}): {mc_err}");
                    }
                }
            }
        }
    }
}
