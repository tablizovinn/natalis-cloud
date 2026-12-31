// SPDX-License-Identifier: AGPL-3.0-or-later

//! Free OpenStreetMap fallback geocoder powered by Photon (`https://photon.komoot.io/`).
//!
//! Invoked only when the offline GeoNames `cities500` atlas has no prefix match and no strong
//! fuzzy match, allowing tiny towns, villages, and barangays (e.g. `"Manambrag"`) to resolve
//! cleanly at zero cost. IANA timezones are resolved offline via [`resolve_nearest_timezone`].

use crate::db::{LocationRecord, resolve_nearest_timezone};
use reqwest::Client;
use serde::Deserialize;
use sqlx::PgPool;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

const PHOTON_ENDPOINT: &str = "https://photon.komoot.io/api/";
const PHOTON_TIMEOUT: Duration = Duration::from_millis(2_500);
const PHOTON_USER_AGENT: &str = "Natalis/2.0 (https://natalischart.com)";

static PHOTON_CLIENT: OnceLock<Client> = OnceLock::new();

fn photon_client() -> &'static Client {
    PHOTON_CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(PHOTON_TIMEOUT)
            .user_agent(PHOTON_USER_AGENT)
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

#[derive(Debug, Deserialize)]
struct PhotonResponse {
    #[serde(default)]
    features: Vec<PhotonFeature>,
}

#[derive(Debug, Deserialize)]
struct PhotonFeature {
    #[serde(default)]
    properties: PhotonProperties,
    geometry: Option<PhotonGeometry>,
}

#[derive(Debug, Default, Deserialize)]
struct PhotonProperties {
    osm_id: Option<i64>,
    name: Option<String>,
    city: Option<String>,
    county: Option<String>,
    state: Option<String>,
    country: Option<String>,
    countrycode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PhotonGeometry {
    coordinates: [f64; 2],
}

#[derive(Debug, Clone, PartialEq)]
struct ParsedPhotonCandidate {
    geoname_id: i32,
    name: String,
    country_code: String,
    country_name: Option<String>,
    region_name: Option<String>,
    latitude: f64,
    longitude: f64,
}

fn deterministic_osm_id(osm_id: Option<i64>, name: &str, lat: f64, lon: f64) -> i32 {
    if let Some(raw) = osm_id {
        let bounded = (raw.unsigned_abs() % 1_000_000_000) as i32;
        return -bounded.max(1);
    }
    // Stable FNV-1a style hash when Photon omits osm_id.
    let mut hash: u64 = 14_695_981_039_346_656_037;
    let seed = format!(
        "{}:{}:{}",
        name.to_lowercase(),
        (lat * 1_000.0).round() as i64,
        (lon * 1_000.0).round() as i64
    );
    for byte in seed.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    let bounded = (hash % 1_000_000_000) as i32;
    -bounded.max(1)
}

fn build_region_name(
    props: &PhotonProperties,
    name: &str,
    country: Option<&str>,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(name.to_lowercase());
    if let Some(c) = country {
        seen.insert(c.to_lowercase());
    }

    for candidate in [&props.city, &props.county, &props.state] {
        let Some(raw) = candidate else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            parts.push(trimmed.to_string());
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

fn parse_photon_candidates(resp: PhotonResponse, limit: usize) -> Vec<ParsedPhotonCandidate> {
    let mut out = Vec::new();
    let mut seen: HashSet<(String, String, i64, i64)> = HashSet::new();

    for feat in resp.features {
        if out.len() >= limit {
            break;
        }
        let Some(geom) = feat.geometry else {
            continue;
        };
        let lon = geom.coordinates[0];
        let lat = geom.coordinates[1];
        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            continue;
        }
        let Some(raw_name) = feat.properties.name.as_deref() else {
            continue;
        };
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        let country_code = feat
            .properties
            .countrycode
            .as_deref()
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| c.len() == 2)
            .unwrap_or_default();
        let country_name = feat
            .properties
            .country
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let region_name = build_region_name(&feat.properties, name, country_name.as_deref());

        let dedup_key = (
            name.to_lowercase(),
            country_code.clone(),
            (lat * 100.0).round() as i64,
            (lon * 100.0).round() as i64,
        );
        if !seen.insert(dedup_key) {
            continue;
        }

        let geoname_id = deterministic_osm_id(feat.properties.osm_id, name, lat, lon);
        out.push(ParsedPhotonCandidate {
            geoname_id,
            name: name.to_string(),
            country_code,
            country_name,
            region_name,
            latitude: lat,
            longitude: lon,
        });
    }

    out
}

fn fallback_enabled() -> bool {
    match std::env::var("GEOCODER_FALLBACK_ENABLED") {
        Ok(val) => {
            let trimmed = val.trim().to_ascii_lowercase();
            !(trimmed == "false" || trimmed == "0")
        }
        Err(_) => true,
    }
}

/// Query OpenStreetMap via Photon for unlisted places and resolve their nearest IANA timezone
/// using the local PostgreSQL GeoNames table. Returns an empty `Vec` on any failure or timeout.
pub async fn search_photon_fallback(
    pool: &PgPool,
    query: &str,
    limit: usize,
) -> Vec<LocationRecord> {
    if !fallback_enabled() {
        return Vec::new();
    }
    let clamped = limit.clamp(1, 8);
    let limit_str = clamped.to_string();
    let url = match reqwest::Url::parse_with_params(
        PHOTON_ENDPOINT,
        &[
            ("q", query),
            ("limit", limit_str.as_str()),
            ("lang", "en"),
            ("osm_tag", "place"),
        ],
    ) {
        Ok(u) => u,
        Err(err) => {
            tracing::debug!(error = %err, "photon fallback URL build failed");
            return Vec::new();
        }
    };

    let resp = match photon_client().get(url).send().await {
        Ok(r) => r,
        Err(err) => {
            tracing::debug!(error = %err, "photon fallback request failed");
            return Vec::new();
        }
    };

    if !resp.status().is_success() {
        tracing::debug!(status = %resp.status(), "photon fallback returned non-success status");
        return Vec::new();
    }

    let body: PhotonResponse = match resp.json().await {
        Ok(b) => b,
        Err(err) => {
            tracing::debug!(error = %err, "photon fallback JSON parse failed");
            return Vec::new();
        }
    };

    let candidates = parse_photon_candidates(body, clamped);
    let mut results = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let timezone =
            resolve_nearest_timezone(pool, cand.latitude, cand.longitude, &cand.country_code)
                .await
                .unwrap_or_else(|_| "UTC".to_string());

        results.push(LocationRecord {
            geoname_id: cand.geoname_id,
            asciiname: cand.name.clone(),
            name: cand.name,
            country_code: cand.country_code,
            admin1_code: String::new(),
            latitude: cand.latitude,
            longitude: cand.longitude,
            timezone,
            population: 0,
            region_name: cand.region_name,
            country_name: cand.country_name,
            source: Some("osm".to_string()),
        });
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manambrag_and_deduplicates_region_parts() {
        let json = r#"{
            "type": "FeatureCollection",
            "features": [
                {
                    "type": "Feature",
                    "properties": {
                        "osm_id": 7041759455,
                        "name": "Manambrag",
                        "city": "San Andres",
                        "state": "Catanduanes",
                        "country": "Philippines",
                        "countrycode": "ph"
                    },
                    "geometry": { "type": "Point", "coordinates": [124.1061008, 13.7359222] }
                },
                {
                    "type": "Feature",
                    "properties": {
                        "osm_id": 7041759455,
                        "name": "Manambrag",
                        "city": "San Andres",
                        "state": "Catanduanes",
                        "country": "Philippines",
                        "countrycode": "PH"
                    },
                    "geometry": { "type": "Point", "coordinates": [124.1061, 13.7359] }
                }
            ]
        }"#;
        let parsed: PhotonResponse = serde_json::from_str(json).unwrap_or(PhotonResponse {
            features: Vec::new(),
        });
        let cands = parse_photon_candidates(parsed, 5);
        assert_eq!(cands.len(), 1);
        let c = &cands[0];
        assert!(c.geoname_id < 0);
        assert_eq!(c.name, "Manambrag");
        assert_eq!(c.country_code, "PH");
        assert_eq!(c.country_name.as_deref(), Some("Philippines"));
        assert_eq!(c.region_name.as_deref(), Some("San Andres, Catanduanes"));
    }

    #[test]
    fn skips_invalid_coordinates_and_matches_name_dedup() {
        let json = r#"{
            "type": "FeatureCollection",
            "features": [
                {
                    "type": "Feature",
                    "properties": { "name": "BadCoords", "countrycode": "US" },
                    "geometry": { "type": "Point", "coordinates": [200.0, 10.0] }
                },
                {
                    "type": "Feature",
                    "properties": {
                        "name": "Smalltown",
                        "city": "Smalltown",
                        "county": "Alpha County",
                        "state": "Alpha County",
                        "country": "Wonderland",
                        "countrycode": "wl"
                    },
                    "geometry": { "type": "Point", "coordinates": [10.0, 20.0] }
                }
            ]
        }"#;
        let parsed: PhotonResponse = serde_json::from_str(json).unwrap_or(PhotonResponse {
            features: Vec::new(),
        });
        let cands = parse_photon_candidates(parsed, 5);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].name, "Smalltown");
        assert_eq!(cands[0].region_name.as_deref(), Some("Alpha County"));
        assert!(cands[0].geoname_id < 0);
    }

    #[test]
    fn deterministic_osm_id_is_always_negative() {
        let id1 = deterministic_osm_id(Some(7_041_759_455), "Manambrag", 13.73, 124.10);
        let id2 = deterministic_osm_id(Some(7_041_759_455), "Manambrag", 13.73, 124.10);
        let id3 = deterministic_osm_id(Some(0), "Zero", 0.0, 0.0);
        let id4 = deterministic_osm_id(None, "FallbackTown", 14.59, 120.98);
        assert!(id1 < 0);
        assert_eq!(id1, id2);
        assert_eq!(id3, -1);
        assert!(id4 < 0);
    }
}
