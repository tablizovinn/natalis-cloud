// SPDX-License-Identifier: AGPL-3.0-or-later

//! Native PostgreSQL persistence layer and offline GeoNames `cities500` atlas (FR-001).
//!
//! Uses strictly parameterized queries (`sqlx::query` / `sqlx::query_as` / `sqlx::query_scalar`)
//! exclusively to prevent SQL injection (Section 7 #2) and support offline Docker builds without a
//! live compile-time `DATABASE_URL`.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::{Duration, Instant};
use thiserror::Error;
use zip::ZipArchive;

pub mod geocoder;

/// Batch size for bulk `UNNEST` upserts during `seed-geonames`.
const SEED_BATCH_SIZE: usize = 2_000;

/// Single GeoNames city record (or OpenStreetMap fallback record) returned by `/api/v1/locations/search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocationRecord {
    pub geoname_id: i32,
    pub name: String,
    pub asciiname: String,
    pub country_code: String,
    pub admin1_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
    pub population: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct DbLocationRow {
    geoname_id: i32,
    name: String,
    asciiname: String,
    country_code: String,
    admin1_code: String,
    latitude: f64,
    longitude: f64,
    timezone: String,
    population: i64,
}

impl From<DbLocationRow> for LocationRecord {
    fn from(r: DbLocationRow) -> Self {
        Self {
            geoname_id: r.geoname_id,
            name: r.name,
            asciiname: r.asciiname,
            country_code: r.country_code,
            admin1_code: r.admin1_code,
            latitude: r.latitude,
            longitude: r.longitude,
            timezone: r.timezone,
            population: r.population,
            region_name: None,
            country_name: None,
            source: None,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct FuzzyLocationRow {
    geoname_id: i32,
    name: String,
    asciiname: String,
    country_code: String,
    admin1_code: String,
    latitude: f64,
    longitude: f64,
    timezone: String,
    population: i64,
    sim: f64,
}

impl From<FuzzyLocationRow> for LocationRecord {
    fn from(r: FuzzyLocationRow) -> Self {
        Self {
            geoname_id: r.geoname_id,
            name: r.name,
            asciiname: r.asciiname,
            country_code: r.country_code,
            admin1_code: r.admin1_code,
            latitude: r.latitude,
            longitude: r.longitude,
            timezone: r.timezone,
            population: r.population,
            region_name: None,
            country_name: None,
            source: None,
        }
    }
}

/// Summary returned after an idempotent GeoNames `cities500` import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedReport {
    pub rows_upserted: usize,
    pub rows_skipped: usize,
    pub total_in_db: i64,
    pub elapsed_ms: u128,
}

/// Errors produced by database connectivity, migrations, querying, or GeoNames seeding.
#[derive(Debug, Error)]
pub enum DbError {
    #[error("PostgreSQL error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("SQL migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("I/O error reading GeoNames archive: {0}")]
    Io(#[from] std::io::Error),
    #[error("ZIP archive error reading GeoNames archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("GeoNames archive contains no .txt entry")]
    EmptyArchive,
}

/// Connect to PostgreSQL with bounded pool size and fail-fast acquire timeout.
pub async fn connect_pool(database_url: &str) -> Result<PgPool, DbError> {
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url)
        .await?;
    Ok(pool)
}

/// Run embedded versioned SQL migrations (`backend/migrations/`) idempotently.
pub async fn run_migrations(pool: &PgPool) -> Result<(), DbError> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

/// Lightweight connectivity probe (`SELECT COUNT(*)`) used by `/api/v1/health`.
pub async fn check_health(pool: &PgPool) -> Result<i64, DbError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM locations")
        .fetch_one(pool)
        .await?;
    Ok(total)
}

/// Search the offline GeoNames `cities500` atlas (FR-001).
///
/// Strategy for `< 50 ms` p95 latency on 200,000+ rows:
/// 1. Supports optional `"city, CC"` two-letter country code suffix (e.g. `"Paris, US"`).
/// 2. Normalizes diacritics via PostgreSQL `unaccent` so `"Zürich"` matches `"Zurich"`.
/// 3. Stage 1 runs a fast B-tree prefix lookup (`idx_locations_asciiname_prefix`) ranked by
///    exact-match priority then `population DESC`.
/// 4. Stage 2 (when Stage 1 returns fewer than `limit` results and query length >= 3) runs
///    a GIN `pg_trgm` fuzzy similarity search (`idx_locations_asciiname_trgm`) to catch typos
///    and mid-name matches (e.g. `"Lodon"`, `"Francisco"`), deduplicated by `geoname_id`.
pub async fn search_locations(
    pool: &PgPool,
    raw_query: &str,
    limit: i64,
) -> Result<Vec<LocationRecord>, DbError> {
    let (results, _strong) = search_locations_with_match_info(pool, raw_query, limit).await?;
    Ok(results)
}

/// Search the offline GeoNames `cities500` atlas and report whether a strong local match was found
/// (`>= 1` exact prefix hit or a fuzzy trigram hit with `similarity >= 0.55`).
pub async fn search_locations_with_match_info(
    pool: &PgPool,
    raw_query: &str,
    limit: i64,
) -> Result<(Vec<LocationRecord>, bool), DbError> {
    let clamped_limit = limit.clamp(1, 25);
    let (city_part, country_filter) = parse_query_and_country(raw_query);
    if city_part.is_empty() {
        return Ok((Vec::new(), false));
    }

    // Normalize input (strip accents + lowercase + trim) in PostgreSQL once so index lookups match `lower(asciiname)`.
    let normalized: Option<String> = sqlx::query_scalar("SELECT lower(unaccent($1))")
        .bind(city_part)
        .fetch_one(pool)
        .await?;
    let normalized = normalized.unwrap_or_default().trim().to_string();
    if normalized.is_empty() {
        return Ok((Vec::new(), false));
    }

    let prefix_pattern = format!("{normalized}%");

    // Stage 1: Exact prefix matches prioritized by exact match, then population DESC.
    let stage1: Vec<DbLocationRow> = if let Some(ref cc) = country_filter {
        sqlx::query_as::<_, DbLocationRow>(
            r#"
            SELECT geoname_id, name, asciiname, country_code, admin1_code,
                   latitude, longitude, timezone, population
            FROM locations
            WHERE lower(asciiname) LIKE $1
              AND country_code = $2
            ORDER BY (lower(asciiname) = $3) DESC, population DESC
            LIMIT $4
            "#,
        )
        .bind(&prefix_pattern)
        .bind(cc)
        .bind(&normalized)
        .bind(clamped_limit)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as::<_, DbLocationRow>(
            r#"
            SELECT geoname_id, name, asciiname, country_code, admin1_code,
                   latitude, longitude, timezone, population
            FROM locations
            WHERE lower(asciiname) LIKE $1
            ORDER BY (lower(asciiname) = $2) DESC, population DESC
            LIMIT $3
            "#,
        )
        .bind(&prefix_pattern)
        .bind(&normalized)
        .bind(clamped_limit)
        .fetch_all(pool)
        .await?
    };

    let mut strong_local_match = !stage1.is_empty();
    let mut results: Vec<LocationRecord> = stage1.into_iter().map(LocationRecord::from).collect();

    // Stage 2: Trigram fuzzy fallback (`pg_trgm`) when prefix lookup did not fill `limit`.
    let remaining = clamped_limit - (results.len() as i64);
    if remaining > 0 && normalized.chars().count() >= 3 {
        let fetch_extra = clamped_limit;
        let fuzzy: Vec<FuzzyLocationRow> = if let Some(ref cc) = country_filter {
            sqlx::query_as::<_, FuzzyLocationRow>(
                r#"
                SELECT geoname_id, name, asciiname, country_code, admin1_code,
                       latitude, longitude, timezone, population,
                       similarity(lower(asciiname), $1)::DOUBLE PRECISION AS sim
                FROM locations
                WHERE lower(asciiname) % $1
                  AND country_code = $2
                ORDER BY similarity(lower(asciiname), $1) DESC, population DESC
                LIMIT $3
                "#,
            )
            .bind(&normalized)
            .bind(cc)
            .bind(fetch_extra)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_as::<_, FuzzyLocationRow>(
                r#"
                SELECT geoname_id, name, asciiname, country_code, admin1_code,
                       latitude, longitude, timezone, population,
                       similarity(lower(asciiname), $1)::DOUBLE PRECISION AS sim
                FROM locations
                WHERE lower(asciiname) % $1
                ORDER BY similarity(lower(asciiname), $1) DESC, population DESC
                LIMIT $2
                "#,
            )
            .bind(&normalized)
            .bind(fetch_extra)
            .fetch_all(pool)
            .await?
        };

        let mut seen: HashSet<i32> = results.iter().map(|r| r.geoname_id).collect();
        for rec in fuzzy {
            if rec.sim >= 0.55 {
                strong_local_match = true;
            }
            if results.len() as i64 >= clamped_limit {
                continue;
            }
            if seen.insert(rec.geoname_id) {
                results.push(LocationRecord::from(rec));
            }
        }
    }

    Ok((results, strong_local_match))
}

/// Resolve the closest IANA timezone offline from the seeded `locations` table.
pub async fn resolve_nearest_timezone(
    pool: &PgPool,
    lat: f64,
    lon: f64,
    country_code: &str,
) -> Result<String, DbError> {
    if country_code.len() == 2 {
        let tz: Option<String> = sqlx::query_scalar(
            r#"
            SELECT timezone
            FROM locations
            WHERE country_code = $1
              AND latitude BETWEEN $2 - 3.0 AND $2 + 3.0
              AND longitude BETWEEN $3 - 3.0 AND $3 + 3.0
            ORDER BY ((latitude - $2) * (latitude - $2) + (longitude - $3) * (longitude - $3)) ASC
            LIMIT 1
            "#,
        )
        .bind(country_code.to_ascii_uppercase())
        .bind(lat)
        .bind(lon)
        .fetch_optional(pool)
        .await?;
        if let Some(found) = tz {
            return Ok(found);
        }
    }

    let nearby: Option<String> = sqlx::query_scalar(
        r#"
        SELECT timezone
        FROM locations
        WHERE latitude BETWEEN $1 - 5.0 AND $1 + 5.0
          AND longitude BETWEEN $2 - 5.0 AND $2 + 5.0
        ORDER BY ((latitude - $1) * (latitude - $1) + (longitude - $2) * (longitude - $2)) ASC
        LIMIT 1
        "#,
    )
    .bind(lat)
    .bind(lon)
    .fetch_optional(pool)
    .await?;
    if let Some(found) = nearby {
        return Ok(found);
    }

    let global: Option<String> = sqlx::query_scalar(
        r#"
        SELECT timezone
        FROM locations
        ORDER BY ((latitude - $1) * (latitude - $1) + (longitude - $2) * (longitude - $2)) ASC
        LIMIT 1
        "#,
    )
    .bind(lat)
    .bind(lon)
    .fetch_optional(pool)
    .await?;

    Ok(global.unwrap_or_else(|| "UTC".to_string()))
}

fn country_name_to_iso(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "philippines" => Some("PH"),
        "united states" | "united states of america" | "usa" => Some("US"),
        "united kingdom" | "uk" | "great britain" => Some("GB"),
        "canada" => Some("CA"),
        "australia" => Some("AU"),
        "india" => Some("IN"),
        "japan" => Some("JP"),
        "germany" => Some("DE"),
        "france" => Some("FR"),
        "spain" => Some("ES"),
        "italy" => Some("IT"),
        "brazil" => Some("BR"),
        "mexico" => Some("MX"),
        "singapore" => Some("SG"),
        "south korea" | "korea" => Some("KR"),
        "indonesia" => Some("ID"),
        "malaysia" => Some("MY"),
        "thailand" => Some("TH"),
        "vietnam" => Some("VN"),
        "new zealand" => Some("NZ"),
        "netherlands" => Some("NL"),
        "switzerland" => Some("CH"),
        "norway" => Some("NO"),
        "sweden" => Some("SE"),
        "ireland" => Some("IE"),
        "south africa" => Some("ZA"),
        "united arab emirates" | "uae" => Some("AE"),
        "saudi arabia" => Some("SA"),
        "china" => Some("CN"),
        "taiwan" => Some("TW"),
        "hong kong" => Some("HK"),
        "poland" => Some("PL"),
        "portugal" => Some("PT"),
        "argentina" => Some("AR"),
        "colombia" => Some("CO"),
        "chile" => Some("CL"),
        "peru" => Some("PE"),
        "russia" => Some("RU"),
        "turkey" => Some("TR"),
        "greece" => Some("GR"),
        "austria" => Some("AT"),
        "belgium" => Some("BE"),
        "denmark" => Some("DK"),
        "finland" => Some("FI"),
        "czechia" | "czech republic" => Some("CZ"),
        "israel" => Some("IL"),
        "egypt" => Some("EG"),
        "nigeria" => Some("NG"),
        "kenya" => Some("KE"),
        "pakistan" => Some("PK"),
        "bangladesh" => Some("BD"),
        "nepal" => Some("NP"),
        "sri lanka" => Some("LK"),
        _ => None,
    }
}

/// Parse optional trailing `", CC"` ISO-3166 alpha-2 code or common full country name from an
/// autocomplete query (e.g. `"Paris, US"`, `"Manila, Philippines"`).
fn parse_query_and_country(raw: &str) -> (&str, Option<String>) {
    let trimmed = raw.trim();
    if let Some((city, rest)) = trimmed.rsplit_once(',') {
        let cc = rest.trim();
        if cc.len() == 2 && cc.bytes().all(|b| b.is_ascii_alphabetic()) {
            return (city.trim(), Some(cc.to_ascii_uppercase()));
        }
        if let Some(iso) = country_name_to_iso(cc) {
            return (city.trim(), Some(iso.to_string()));
        }
    }
    (trimmed, None)
}

#[derive(Default)]
struct BatchColumns {
    ids: Vec<i32>,
    names: Vec<String>,
    asciinames: Vec<String>,
    country_codes: Vec<String>,
    admin1_codes: Vec<String>,
    latitudes: Vec<f64>,
    longitudes: Vec<f64>,
    timezones: Vec<String>,
    populations: Vec<i64>,
}

impl BatchColumns {
    fn with_capacity(cap: usize) -> Self {
        Self {
            ids: Vec::with_capacity(cap),
            names: Vec::with_capacity(cap),
            asciinames: Vec::with_capacity(cap),
            country_codes: Vec::with_capacity(cap),
            admin1_codes: Vec::with_capacity(cap),
            latitudes: Vec::with_capacity(cap),
            longitudes: Vec::with_capacity(cap),
            timezones: Vec::with_capacity(cap),
            populations: Vec::with_capacity(cap),
        }
    }

    fn len(&self) -> usize {
        self.ids.len()
    }

    fn clear(&mut self) {
        self.ids.clear();
        self.names.clear();
        self.asciinames.clear();
        self.country_codes.clear();
        self.admin1_codes.clear();
        self.latitudes.clear();
        self.longitudes.clear();
        self.timezones.clear();
        self.populations.clear();
    }
}

/// Idempotently import or refresh GeoNames `cities500.zip` into PostgreSQL.
pub async fn seed_geonames_zip(pool: &PgPool, zip_path: &Path) -> Result<SeedReport, DbError> {
    let started = Instant::now();
    run_migrations(pool).await?;

    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;

    let entry_index = (0..archive.len())
        .find(|&idx| {
            archive
                .by_index(idx)
                .ok()
                .is_some_and(|e| e.name().ok().is_some_and(|n| n.ends_with(".txt")))
        })
        .ok_or(DbError::EmptyArchive)?;

    let entry = archive.by_index(entry_index)?;
    let reader = BufReader::with_capacity(256 * 1024, entry);

    let mut tx = pool.begin().await?;
    let mut batch = BatchColumns::with_capacity(SEED_BATCH_SIZE);
    let mut rows_upserted = 0usize;
    let mut rows_skipped = 0usize;

    for line_res in reader.lines() {
        let line = line_res?;
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 18 {
            rows_skipped += 1;
            continue;
        }

        let Ok(geoname_id) = cols[0].parse::<i32>() else {
            rows_skipped += 1;
            continue;
        };
        let Ok(latitude) = cols[4].parse::<f64>() else {
            rows_skipped += 1;
            continue;
        };
        let Ok(longitude) = cols[5].parse::<f64>() else {
            rows_skipped += 1;
            continue;
        };
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            rows_skipped += 1;
            continue;
        }
        let timezone = cols[17].trim();
        if timezone.is_empty() {
            rows_skipped += 1;
            continue;
        }
        let population = cols[14].parse::<i64>().unwrap_or(0);
        let name = cols[1].trim();
        let asciiname = if cols[2].trim().is_empty() {
            name
        } else {
            cols[2].trim()
        };

        batch.ids.push(geoname_id);
        batch.names.push(name.to_string());
        batch.asciinames.push(asciiname.to_string());
        batch.country_codes.push(cols[8].trim().to_string());
        batch.admin1_codes.push(cols[10].trim().to_string());
        batch.latitudes.push(latitude);
        batch.longitudes.push(longitude);
        batch.timezones.push(timezone.to_string());
        batch.populations.push(population);

        if batch.len() >= SEED_BATCH_SIZE {
            flush_batch(&mut tx, &batch).await?;
            rows_upserted += batch.len();
            batch.clear();
        }
    }

    if batch.len() > 0 {
        flush_batch(&mut tx, &batch).await?;
        rows_upserted += batch.len();
        batch.clear();
    }

    tx.commit().await?;

    // Refresh PostgreSQL planner statistics so GIN & B-tree indexes are used immediately.
    sqlx::query("ANALYZE locations").execute(pool).await?;

    let total_in_db = check_health(pool).await?;

    Ok(SeedReport {
        rows_upserted,
        rows_skipped,
        total_in_db,
        elapsed_ms: started.elapsed().as_millis(),
    })
}

async fn flush_batch(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    b: &BatchColumns,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO locations (
            geoname_id, name, asciiname, country_code, admin1_code,
            latitude, longitude, timezone, population
        )
        SELECT * FROM UNNEST(
            $1::INTEGER[],
            $2::TEXT[],
            $3::TEXT[],
            $4::TEXT[],
            $5::TEXT[],
            $6::DOUBLE PRECISION[],
            $7::DOUBLE PRECISION[],
            $8::TEXT[],
            $9::BIGINT[]
        )
        ON CONFLICT (geoname_id) DO UPDATE SET
            name         = EXCLUDED.name,
            asciiname    = EXCLUDED.asciiname,
            country_code = EXCLUDED.country_code,
            admin1_code  = EXCLUDED.admin1_code,
            latitude     = EXCLUDED.latitude,
            longitude    = EXCLUDED.longitude,
            timezone     = EXCLUDED.timezone,
            population   = EXCLUDED.population
        "#,
    )
    .bind(&b.ids)
    .bind(&b.names)
    .bind(&b.asciinames)
    .bind(&b.country_codes)
    .bind(&b.admin1_codes)
    .bind(&b.latitudes)
    .bind(&b.longitudes)
    .bind(&b.timezones)
    .bind(&b.populations)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_optional_country_suffix() {
        assert_eq!(
            parse_query_and_country("Paris, FR"),
            ("Paris", Some("FR".to_string()))
        );
        assert_eq!(
            parse_query_and_country("springfield, us"),
            ("springfield", Some("US".to_string()))
        );
        assert_eq!(parse_query_and_country("Zürich"), ("Zürich", None));
        assert_eq!(
            parse_query_and_country("New York, USA"),
            ("New York", Some("US".to_string()))
        );
        assert_eq!(
            parse_query_and_country("Manila, Philippines"),
            ("Manila", Some("PH".to_string()))
        );
        assert_eq!(
            parse_query_and_country("London, United Kingdom"),
            ("London", Some("GB".to_string()))
        );
        assert_eq!(
            parse_query_and_country("San Andres, Catanduanes"),
            ("San Andres, Catanduanes", None)
        );
    }
}
