// SPDX-License-Identifier: AGPL-3.0-or-later

//! Command-line utility for Natalis:
//! - `natalis-cli verify-ephe [ephe_dir]`
//! - `natalis-cli calc <YYYY-MM-DD> <HH:MM:SS|unknown> <IANA_TZ> <LAT> <LON> [ephe_dir] [earlier|later]`
//! - `natalis-cli seed-geonames <path/to/cities500.zip>`

use jiff::civil::{Date, Time};
use natalis::astrology::{NatalChartOptions, NatalChartRequest, compute_natal_chart};
use natalis::db::{connect_pool, seed_geonames_zip};
use natalis::ephemeris::EphemerisEngine;
use natalis::time::{DstDisambiguation, LocalBirthInput};
use std::path::PathBuf;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let _ = dotenvy::dotenv();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("verify-ephe") => cmd_verify_ephe(args.get(1).map(PathBuf::from)),
        Some("calc") => cmd_calc(&args[1..]),
        Some("seed-geonames") => cmd_seed_geonames(args.get(1).map(PathBuf::from)).await,
        _ => {
            eprintln!("Usage:");
            eprintln!("  natalis-cli verify-ephe [ephe_dir]");
            eprintln!(
                "  natalis-cli calc <YYYY-MM-DD> <HH:MM:SS|unknown> <IANA_TZ> <LAT> <LON> [ephe_dir] [earlier|later]"
            );
            eprintln!("  natalis-cli seed-geonames <path/to/cities500.zip>");
            ExitCode::from(2)
        }
    }
}

fn default_ephe_dir() -> PathBuf {
    std::env::var_os("EPHE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../ephe"))
}

fn cmd_verify_ephe(ephe_dir: Option<PathBuf>) -> ExitCode {
    let dir = ephe_dir.unwrap_or_else(default_ephe_dir);
    match EphemerisEngine::new(&dir) {
        Ok(engine) => {
            let status = engine.status();
            println!(
                "OK: verified Swiss Ephemeris files {:?} in {}",
                status.required_files, status.ephe_dir
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("ERROR: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn cmd_seed_geonames(zip_arg: Option<PathBuf>) -> ExitCode {
    let zip_path = zip_arg.unwrap_or_else(|| PathBuf::from("../tools/geonames/cities500.zip"));
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(u) => u,
        Err(_) => {
            eprintln!("ERROR: DATABASE_URL environment variable is required (check .env)");
            return ExitCode::FAILURE;
        }
    };

    let pool = match connect_pool(&database_url).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ERROR: failed to connect to PostgreSQL: {e}");
            return ExitCode::FAILURE;
        }
    };

    match seed_geonames_zip(&pool, &zip_path).await {
        Ok(report) => {
            println!(
                "OK: GeoNames seed complete from {} — upserted {}, skipped {}, total rows in DB: {} ({} ms)",
                zip_path.display(),
                report.rows_upserted,
                report.rows_skipped,
                report.total_in_db,
                report.elapsed_ms
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ERROR: GeoNames seed failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_calc(args: &[String]) -> ExitCode {
    if args.len() < 5 {
        eprintln!(
            "ERROR: calc requires <YYYY-MM-DD> <HH:MM:SS|unknown> <IANA_TZ> <LAT> <LON> [ephe_dir] [earlier|later]"
        );
        return ExitCode::from(2);
    }

    let date: Date = match args[0].parse() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("ERROR: invalid date '{}': {e}", args[0]);
            return ExitCode::from(2);
        }
    };
    let time: Option<Time> = if args[1].eq_ignore_ascii_case("unknown") {
        None
    } else {
        match args[1].parse() {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("ERROR: invalid time '{}': {e}", args[1]);
                return ExitCode::from(2);
            }
        }
    };
    let timezone = args[2].clone();
    let latitude: f64 = match args[3].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ERROR: invalid latitude '{}': {e}", args[3]);
            return ExitCode::from(2);
        }
    };
    let longitude: f64 = match args[4].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ERROR: invalid longitude '{}': {e}", args[4]);
            return ExitCode::from(2);
        }
    };
    let ephe_dir = args
        .get(5)
        .map(PathBuf::from)
        .unwrap_or_else(default_ephe_dir);
    let disambiguation = match args.get(6).map(String::as_str) {
        None => None,
        Some("earlier") => Some(DstDisambiguation::Earlier),
        Some("later") => Some(DstDisambiguation::Later),
        Some(other) => {
            eprintln!("ERROR: invalid disambiguation '{other}' (expected 'earlier' or 'later')");
            return ExitCode::from(2);
        }
    };

    let engine = match EphemerisEngine::new(&ephe_dir) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return ExitCode::FAILURE;
        }
    };

    let request = NatalChartRequest {
        birth: LocalBirthInput {
            date,
            time,
            timezone,
            disambiguation,
        },
        latitude,
        longitude,
        options: NatalChartOptions::default(),
    };

    let chart = match compute_natal_chart(&engine, &request) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return ExitCode::FAILURE;
        }
    };

    println!(
        "Local: {} ({}, {} {}, DST={})",
        chart.time.local_datetime,
        chart.time.timezone,
        chart.time.utc_offset_formatted,
        chart.time.tz_abbreviation,
        chart.time.is_dst
    );
    println!(
        "UTC:   {}  |  JD(UT): {:.8}",
        chart.time.utc_timestamp, chart.time.julian_day_ut
    );
    println!("\nPlacements:");
    for p in &chart.placements {
        let rx = if p.is_retrograde { "R" } else { " " };
        let house_str = p
            .house
            .map_or_else(|| "  -".to_string(), |h| format!("H{h:02}"));
        let dignity_str = p
            .primary_dignity
            .map_or_else(String::new, |d| format!("{d:?}"));
        println!(
            "  {:<15} {:>16} {}  {}  {:>10}",
            p.name, p.formatted_position, rx, house_str, dignity_str
        );
    }

    if let Some(ref angles) = chart.angles {
        println!(
            "\nAngles ({:?}): ASC={}  MC={}",
            chart.meta.effective_house_system,
            angles.ascendant.formatted_position,
            angles.midheaven.formatted_position,
        );
        if let Some(ref ruler) = chart.chart_ruler {
            println!(
                "Chart Ruler ({}): traditional={}, modern={}",
                ruler.ascendant_sign, ruler.traditional, ruler.modern
            );
        }
    } else {
        println!("\nHouses & angles omitted (unknown birth time mode; Moon uncertainty ±6.5°).");
    }

    println!("\nTightest Aspects (top 10 of {}):", chart.aspects.len());
    for a in chart.aspects.iter().take(10) {
        println!(
            "  {:<15} {:<12} {:<15} orb {:4.2}° ({:?})",
            a.body_a.display_name(),
            a.aspect.display_name(),
            a.body_b.display_name(),
            a.orb,
            a.motion
        );
    }

    if !chart.patterns.is_empty() {
        println!("\nPatterns ({}):", chart.patterns.len());
        for pat in &chart.patterns {
            println!("  {pat:?}");
        }
    }

    let e = &chart.synthesis.elements;
    let m = &chart.synthesis.modalities;
    println!(
        "\nElements (10 planets):   Fire={}, Earth={}, Air={}, Water={}",
        e.fire_planets, e.earth_planets, e.air_planets, e.water_planets
    );
    println!(
        "Modalities (10 planets): Cardinal={}, Fixed={}, Mutable={}",
        m.cardinal_planets, m.fixed_planets, m.mutable_planets
    );

    ExitCode::SUCCESS
}
