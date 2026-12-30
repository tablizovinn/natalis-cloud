// SPDX-License-Identifier: AGPL-3.0-or-later

//! Historical timezone, DST, and Julian Day (UT) resolution (FR-002, FR-005).
//!
//! Uses `jiff` backed exclusively by its bundled IANA Time Zone Database (`jiff-tzdb`),
//! guaranteeing identical historical rules (wartime DST, Southern Hemisphere DST,
//! fractional offsets, and pre-standard Local Mean Time) on native Windows regardless
//! of OS timezone settings.
//!
//! Ambiguous local times (fall-back DST folds) and non-existent local times
//! (spring-forward gaps) are **never** silently guessed: folds require explicit
//! disambiguation (`Earlier` or `Later`), and gaps return a structured diagnostic error.

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone, TimeZoneDatabase};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use swisseph::types::CalendarType;
use thiserror::Error;

/// Default local time used when the user selects unknown birth time mode (FR-005).
pub const UNKNOWN_TIME_DEFAULT: Time = Time::constant(12, 0, 0, 0);

/// Inclusive year bounds supported by the standard `_18` Swiss Ephemeris data files
/// (`sepl_18.se1`, `semo_18.se1`, `seas_18.se1` cover 1800-01-01 to 2399-12-31).
pub const MIN_SUPPORTED_YEAR: i16 = 1800;
pub const MAX_SUPPORTED_YEAR: i16 = 2399;

/// Process-wide handle to the bundled IANA Time Zone Database.
static BUNDLED_TZDB: LazyLock<TimeZoneDatabase> = LazyLock::new(TimeZoneDatabase::bundled);

/// Explicit choice when a local civil time occurs twice during a fall-back DST transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DstDisambiguation {
    /// Choose the first occurrence (before clocks moved back; typically DST).
    Earlier,
    /// Choose the second occurrence (after clocks moved back; typically standard time).
    Later,
}

/// Raw local birth time input before IANA timezone resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBirthInput {
    /// Local calendar date (Gregorian, `1800..=2399`).
    pub date: Date,
    /// Local clock time. `None` activates Unknown Birth Time mode (FR-005, defaults to 12:00:00).
    pub time: Option<Time>,
    /// Canonical IANA timezone identifier (e.g. `"America/New_York"`, `"Asia/Kathmandu"`).
    pub timezone: String,
    /// Optional explicit resolution for fall-back DST folds.
    pub disambiguation: Option<DstDisambiguation>,
}

/// Non-fatal structured notices returned alongside a resolved birth instant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum TimeWarning {
    /// Birth time was unknown; defaulted to `12:00:00` local time. Moon longitude carries `±6.5°`
    /// uncertainty across the 24-hour day, and houses/angles must be omitted.
    UnknownBirthTime {
        defaulted_local_time: String,
        moon_uncertainty_degrees: String,
    },
    /// Local time fell inside a fall-back DST fold and was resolved using the caller's choice.
    DstFoldDisambiguated {
        chosen: DstDisambiguation,
        applied_offset_seconds: i32,
        alternative_offset_seconds: i32,
    },
}

/// Fully resolved birth timestamp ready for deterministic astronomical calculation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTime {
    /// Resolved civil local datetime (`YYYY-MM-DDTHH:MM:SS`).
    pub local_datetime: String,
    /// Canonical IANA timezone identifier.
    pub timezone: String,
    /// Exact UTC timestamp in ISO-8601 / RFC 3339 format (`YYYY-MM-DDTHH:MM:SSZ`).
    pub utc_timestamp: String,
    /// Applied UTC offset in seconds (supports sub-minute historical LMT offsets).
    pub utc_offset_seconds: i32,
    /// Human-readable UTC offset (e.g. `"+05:30"`, `"-04:00"`, `"+00:09:21"`).
    pub utc_offset_formatted: String,
    /// Whether daylight saving time was active at the resolved instant.
    pub is_dst: bool,
    /// Historical timezone abbreviation reported by IANA tzdb (e.g. `"EDT"`, `"BST"`, `"LMT"`).
    pub tz_abbreviation: String,
    /// Julian Day Number (UT) for direct input to Swiss Ephemeris `calc_ut` / `houses_ex2`.
    pub julian_day_ut: f64,
    /// Whether unknown birth time mode (FR-005) was used.
    pub unknown_time: bool,
    /// Structured warnings for UI display and downstream prompt formatting.
    pub warnings: Vec<TimeWarning>,
}

/// Structured details for a fall-back DST fold requiring explicit user disambiguation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmbiguousLocalTimeDetails {
    pub local_datetime: String,
    pub timezone: String,
    pub earlier_offset_seconds: i32,
    pub earlier_offset_formatted: String,
    pub earlier_utc: String,
    pub later_offset_seconds: i32,
    pub later_offset_formatted: String,
    pub later_utc: String,
}

/// Structured details for a spring-forward DST gap where the local clock time never existed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NonExistentLocalTimeDetails {
    pub local_datetime: String,
    pub timezone: String,
    pub before_offset_seconds: i32,
    pub before_offset_formatted: String,
    pub after_offset_seconds: i32,
    pub after_offset_formatted: String,
    pub next_valid_local: String,
}

/// Errors produced when validating or resolving a local birth time.
#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum TimeError {
    /// Birth year falls outside the range covered by the installed `.se1` ephemeris files.
    #[error("birth year {year} is outside the supported ephemeris range [{min_year}, {max_year}]")]
    DateOutOfRange {
        year: i16,
        min_year: i16,
        max_year: i16,
    },

    /// The supplied IANA timezone identifier does not exist in the bundled tzdb.
    #[error("unknown IANA timezone identifier: '{timezone}'")]
    InvalidTimezone { timezone: String },

    /// The local civil time occurred twice (fall-back DST transition) and no disambiguation was supplied.
    #[error(
        "ambiguous local time {} in {}: occurred twice (offsets {} and {}); specify disambiguation='earlier' or 'later'",
        .0.local_datetime,
        .0.timezone,
        .0.earlier_offset_formatted,
        .0.later_offset_formatted
    )]
    AmbiguousLocalTime(Box<AmbiguousLocalTimeDetails>),

    /// The local civil time never existed because clocks sprang forward across a DST gap.
    #[error(
        "non-existent local time {} in {}: skipped by spring-forward transition (offset jumped from {} to {}); next valid local time is {}",
        .0.local_datetime,
        .0.timezone,
        .0.before_offset_formatted,
        .0.after_offset_formatted,
        .0.next_valid_local
    )]
    NonExistentLocalTime(Box<NonExistentLocalTimeDetails>),

    /// Internal timestamp conversion failure (e.g. arithmetic overflow outside `jiff` limits).
    #[error("failed to convert local datetime to UTC timestamp: {message}")]
    TimestampConversion { message: String },
}

/// Format a UTC offset in seconds as `±HH:MM` (or `±HH:MM:SS` for historical LMT offsets
/// with non-zero seconds such as Paris Mean Time `+00:09:21`).
#[must_use]
pub fn format_utc_offset(offset_seconds: i32) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    let seconds = abs % 60;
    if seconds == 0 {
        format!("{sign}{hours:02}:{minutes:02}")
    } else {
        format!("{sign}{hours:02}:{minutes:02}:{seconds:02}")
    }
}

/// Convert a UTC `jiff::Timestamp` into Julian Day Number (UT, Gregorian calendar).
#[must_use]
pub fn timestamp_to_julian_day_ut(ts: Timestamp) -> f64 {
    let utc = TimeZone::UTC.to_datetime(ts);
    let hour_fraction = f64::from(utc.hour())
        + f64::from(utc.minute()) / 60.0
        + (f64::from(utc.second()) + f64::from(utc.subsec_nanosecond()) / 1_000_000_000.0) / 3600.0;

    swisseph::date::julday(
        i32::from(utc.year()),
        i32::from(utc.month()),
        i32::from(utc.day()),
        hour_fraction,
        CalendarType::Gregorian,
    )
}

/// Look up an IANA timezone from the bundled `jiff-tzdb` database.
pub fn lookup_timezone(name: &str) -> Result<TimeZone, TimeError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(TimeError::InvalidTimezone {
            timezone: name.to_string(),
        });
    }
    BUNDLED_TZDB
        .get(trimmed)
        .map_err(|_| TimeError::InvalidTimezone {
            timezone: name.to_string(),
        })
}

/// Resolve a local birth date/time and IANA timezone into exact UTC and Julian Day (UT).
///
/// Enforces:
/// - Gregorian year bounds `[1800, 2399]` matching the `_18` `.se1` ephemeris files
/// - Bundled IANA tzdb historical rules (LMT, wartime DST, Southern Hemisphere DST, fractional offsets)
/// - Explicit error on ambiguous fall-back folds unless `disambiguation` is provided
/// - Explicit error on non-existent spring-forward gaps
/// - Unknown birth time mode (`time: None`) defaulting to `12:00:00` local time with warning
pub fn resolve_birth_time(input: &LocalBirthInput) -> Result<ResolvedTime, TimeError> {
    let year = input.date.year();
    if !(MIN_SUPPORTED_YEAR..=MAX_SUPPORTED_YEAR).contains(&year) {
        return Err(TimeError::DateOutOfRange {
            year,
            min_year: MIN_SUPPORTED_YEAR,
            max_year: MAX_SUPPORTED_YEAR,
        });
    }

    let tz = lookup_timezone(&input.timezone)?;
    let canonical_tz = tz
        .iana_name()
        .map_or_else(|| input.timezone.clone(), ToOwned::to_owned);

    let (local_time, unknown_time) = match input.time {
        Some(t) => (t, false),
        None => (UNKNOWN_TIME_DEFAULT, true),
    };
    let local_dt = DateTime::from_parts(input.date, local_time);
    let local_dt_str = local_dt.to_string();

    let mut warnings = Vec::new();
    if unknown_time {
        warnings.push(TimeWarning::UnknownBirthTime {
            defaulted_local_time: local_time.to_string(),
            moon_uncertainty_degrees: "±6.5°".to_string(),
        });
    }

    let ambiguous = tz.to_ambiguous_timestamp(local_dt);
    let ts = match ambiguous.offset() {
        AmbiguousOffset::Unambiguous { .. } => {
            ambiguous
                .unambiguous()
                .map_err(|e| TimeError::TimestampConversion {
                    message: e.to_string(),
                })?
        }
        AmbiguousOffset::Fold { before, after } => resolve_fold(
            &local_dt_str,
            &canonical_tz,
            ambiguous,
            before,
            after,
            input.disambiguation,
            &mut warnings,
        )?,
        AmbiguousOffset::Gap { before, after } => {
            return Err(build_gap_error(
                &local_dt_str,
                &canonical_tz,
                &tz,
                ambiguous,
                before,
                after,
            ));
        }
    };

    let info = tz.to_offset_info(ts);
    let offset_secs = info.offset().seconds();
    let jd_ut = timestamp_to_julian_day_ut(ts);

    Ok(ResolvedTime {
        local_datetime: local_dt_str,
        timezone: canonical_tz,
        utc_timestamp: ts.to_string(),
        utc_offset_seconds: offset_secs,
        utc_offset_formatted: format_utc_offset(offset_secs),
        is_dst: info.dst().is_dst(),
        tz_abbreviation: info.abbreviation().to_string(),
        julian_day_ut: jd_ut,
        unknown_time,
        warnings,
    })
}

/// Julian Day (UT) of the Unix Epoch (`1970-01-01T00:00:00Z`).
const UNIX_EPOCH_JD_UT: f64 = 2_440_587.5;

/// Convert an exact astronomical Julian Day (UT) into a [`ResolvedTime`] formatted in the
/// specified canonical IANA `timezone` using the bundled IANA Time Zone Database (`jiff-tzdb`).
pub fn resolve_jd_ut_in_timezone(jd_ut: f64, timezone: &str) -> Result<ResolvedTime, TimeError> {
    let tz_name = timezone.trim();
    if tz_name.is_empty() {
        return Err(TimeError::InvalidTimezone {
            timezone: timezone.to_string(),
        });
    }
    let tz = BUNDLED_TZDB
        .get(tz_name)
        .map_err(|_| TimeError::InvalidTimezone {
            timezone: timezone.to_string(),
        })?;
    let canonical_tz = tz.iana_name().unwrap_or(tz_name).to_string();

    let total_secs = (jd_ut - UNIX_EPOCH_JD_UT) * 86_400.0;
    if !total_secs.is_finite() {
        return Err(TimeError::TimestampConversion {
            message: format!("non-finite Julian Day {jd_ut}"),
        });
    }
    #[allow(clippy::cast_possible_truncation)]
    let whole_secs = total_secs.round() as i64;
    let ts = Timestamp::from_second(whole_secs).map_err(|e| TimeError::TimestampConversion {
        message: e.to_string(),
    })?;

    let local_dt = tz.to_datetime(ts);
    let year = local_dt.date().year();
    if !(MIN_SUPPORTED_YEAR..=MAX_SUPPORTED_YEAR).contains(&year) {
        return Err(TimeError::DateOutOfRange {
            year,
            min_year: MIN_SUPPORTED_YEAR,
            max_year: MAX_SUPPORTED_YEAR,
        });
    }

    let info = tz.to_offset_info(ts);
    let offset_secs = info.offset().seconds();

    Ok(ResolvedTime {
        local_datetime: local_dt.strftime("%Y-%m-%dT%H:%M:%S").to_string(),
        timezone: canonical_tz,
        utc_timestamp: ts.to_string(),
        utc_offset_seconds: offset_secs,
        utc_offset_formatted: format_utc_offset(offset_secs),
        is_dst: info.dst().is_dst(),
        tz_abbreviation: info.abbreviation().to_string(),
        julian_day_ut: jd_ut,
        unknown_time: false,
        warnings: Vec::new(),
    })
}

fn resolve_fold(
    local_dt_str: &str,
    canonical_tz: &str,
    ambiguous: jiff::tz::AmbiguousTimestamp,
    before: Offset,
    after: Offset,
    disambiguation: Option<DstDisambiguation>,
    warnings: &mut Vec<TimeWarning>,
) -> Result<Timestamp, TimeError> {
    let earlier_ts = ambiguous
        .earlier()
        .map_err(|e| TimeError::TimestampConversion {
            message: e.to_string(),
        })?;
    let later_ts = ambiguous
        .later()
        .map_err(|e| TimeError::TimestampConversion {
            message: e.to_string(),
        })?;

    match disambiguation {
        None => Err(TimeError::AmbiguousLocalTime(Box::new(
            AmbiguousLocalTimeDetails {
                local_datetime: local_dt_str.to_string(),
                timezone: canonical_tz.to_string(),
                earlier_offset_seconds: before.seconds(),
                earlier_offset_formatted: format_utc_offset(before.seconds()),
                earlier_utc: earlier_ts.to_string(),
                later_offset_seconds: after.seconds(),
                later_offset_formatted: format_utc_offset(after.seconds()),
                later_utc: later_ts.to_string(),
            },
        ))),
        Some(DstDisambiguation::Earlier) => {
            warnings.push(TimeWarning::DstFoldDisambiguated {
                chosen: DstDisambiguation::Earlier,
                applied_offset_seconds: before.seconds(),
                alternative_offset_seconds: after.seconds(),
            });
            Ok(earlier_ts)
        }
        Some(DstDisambiguation::Later) => {
            warnings.push(TimeWarning::DstFoldDisambiguated {
                chosen: DstDisambiguation::Later,
                applied_offset_seconds: after.seconds(),
                alternative_offset_seconds: before.seconds(),
            });
            Ok(later_ts)
        }
    }
}

fn build_gap_error(
    local_dt_str: &str,
    canonical_tz: &str,
    tz: &TimeZone,
    ambiguous: jiff::tz::AmbiguousTimestamp,
    before: Offset,
    after: Offset,
) -> TimeError {
    // `compatible()` shifts forward across the gap by the gap duration, giving a valid post-gap instant.
    let next_valid_local = ambiguous
        .compatible()
        .map(|ts| tz.to_datetime(ts).to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    TimeError::NonExistentLocalTime(Box::new(NonExistentLocalTimeDetails {
        local_datetime: local_dt_str.to_string(),
        timezone: canonical_tz.to_string(),
        before_offset_seconds: before.seconds(),
        before_offset_formatted: format_utc_offset(before.seconds()),
        after_offset_seconds: after.seconds(),
        after_offset_formatted: format_utc_offset(after.seconds()),
        next_valid_local,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_date(y: i16, m: i8, d: i8) -> Date {
        Date::new(y, m, d).unwrap_or(Date::MIN)
    }

    fn make_time(h: i8, m: i8, s: i8) -> Time {
        Time::new(h, m, s, 0).unwrap_or(Time::MIN)
    }

    #[test]
    fn resolves_j2000_london_exact_julian_day() {
        let input = LocalBirthInput {
            date: make_date(2000, 1, 1),
            time: Some(make_time(12, 0, 0)),
            timezone: "Europe/London".to_string(),
            disambiguation: None,
        };
        let res = resolve_birth_time(&input);
        assert!(res.is_ok(), "expected Ok, got {res:?}");
        if let Ok(r) = res {
            assert_eq!(r.utc_timestamp, "2000-01-01T12:00:00Z");
            assert_eq!(r.utc_offset_seconds, 0);
            assert!(!r.is_dst);
            assert!((r.julian_day_ut - 2_451_545.0).abs() < 1e-9);
            assert!(!r.unknown_time);
            assert!(r.warnings.is_empty());
        }
    }

    #[test]
    fn rejects_ambiguous_fallback_without_disambiguation() {
        let input = LocalBirthInput {
            date: make_date(2021, 11, 7),
            time: Some(make_time(1, 30, 0)),
            timezone: "America/New_York".to_string(),
            disambiguation: None,
        };
        let err = resolve_birth_time(&input);
        match err {
            Err(TimeError::AmbiguousLocalTime(details)) => {
                assert_eq!(details.earlier_offset_seconds, -14_400);
                assert_eq!(details.later_offset_seconds, -18_000);
                assert_eq!(details.earlier_utc, "2021-11-07T05:30:00Z");
                assert_eq!(details.later_utc, "2021-11-07T06:30:00Z");
            }
            other => panic!("expected AmbiguousLocalTime, got {other:?}"),
        }
    }

    #[test]
    fn resolves_ambiguous_fallback_with_explicit_choice() {
        let earlier = resolve_birth_time(&LocalBirthInput {
            date: make_date(2021, 11, 7),
            time: Some(make_time(1, 30, 0)),
            timezone: "America/New_York".to_string(),
            disambiguation: Some(DstDisambiguation::Earlier),
        });
        let later = resolve_birth_time(&LocalBirthInput {
            date: make_date(2021, 11, 7),
            time: Some(make_time(1, 30, 0)),
            timezone: "America/New_York".to_string(),
            disambiguation: Some(DstDisambiguation::Later),
        });
        assert!(earlier.is_ok() && later.is_ok());
        if let (Ok(e), Ok(l)) = (earlier, later) {
            assert_eq!(e.utc_timestamp, "2021-11-07T05:30:00Z");
            assert!(e.is_dst);
            assert_eq!(l.utc_timestamp, "2021-11-07T06:30:00Z");
            assert!(!l.is_dst);
            // f64 ULP at JD ~2.46e6 is ~4.7e-10 days (~1.1e-8 hours); 1e-7 hours = 0.36 ms.
            assert!(((l.julian_day_ut - e.julian_day_ut) * 24.0 - 1.0).abs() < 1e-7);
        }
    }

    #[test]
    fn rejects_nonexistent_spring_forward_gap() {
        // US spring forward: 2021-03-14 02:00 jumps to 03:00 in America/New_York
        let input = LocalBirthInput {
            date: make_date(2021, 3, 14),
            time: Some(make_time(2, 30, 0)),
            timezone: "America/New_York".to_string(),
            disambiguation: None,
        };
        let err = resolve_birth_time(&input);
        match err {
            Err(TimeError::NonExistentLocalTime(details)) => {
                assert_eq!(details.before_offset_seconds, -18_000);
                assert_eq!(details.after_offset_seconds, -14_400);
                assert_eq!(details.next_valid_local, "2021-03-14T03:30:00");
            }
            other => panic!("expected NonExistentLocalTime, got {other:?}"),
        }
    }

    #[test]
    fn unknown_time_defaults_to_noon_and_warns() {
        let input = LocalBirthInput {
            date: make_date(1990, 5, 20),
            time: None,
            timezone: "Asia/Kathmandu".to_string(),
            disambiguation: None,
        };
        let res = resolve_birth_time(&input);
        assert!(res.is_ok());
        if let Ok(r) = res {
            assert!(r.unknown_time);
            assert_eq!(r.local_datetime, "1990-05-20T12:00:00");
            assert_eq!(r.utc_offset_seconds, 20_700);
            assert_eq!(r.utc_offset_formatted, "+05:45");
            assert_eq!(r.utc_timestamp, "1990-05-20T06:15:00Z");
            assert!(matches!(
                r.warnings.as_slice(),
                [TimeWarning::UnknownBirthTime { .. }]
            ));
        }
    }

    #[test]
    fn rejects_invalid_timezone_and_out_of_range_year() {
        let bad_tz = resolve_birth_time(&LocalBirthInput {
            date: make_date(2000, 1, 1),
            time: Some(make_time(12, 0, 0)),
            timezone: "Mars/Olympus_Mons".to_string(),
            disambiguation: None,
        });
        assert!(matches!(bad_tz, Err(TimeError::InvalidTimezone { .. })));

        let bad_year = resolve_birth_time(&LocalBirthInput {
            date: make_date(1799, 12, 31),
            time: Some(make_time(12, 0, 0)),
            timezone: "Europe/London".to_string(),
            disambiguation: None,
        });
        assert!(matches!(
            bad_year,
            Err(TimeError::DateOutOfRange { year: 1799, .. })
        ));
    }
}
