-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Offline GeoNames cities500 atlas table with trigram + prefix + population indexes (FR-001).

CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS unaccent;

CREATE TABLE IF NOT EXISTS locations (
    geoname_id   INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    asciiname    TEXT NOT NULL,
    country_code TEXT NOT NULL,
    admin1_code  TEXT NOT NULL DEFAULT '',
    latitude     DOUBLE PRECISION NOT NULL,
    longitude    DOUBLE PRECISION NOT NULL,
    timezone     TEXT NOT NULL,
    population   BIGINT NOT NULL DEFAULT 0
);

-- GIN trigram index on lowercase asciiname for fast fuzzy/substring matching (< 50 ms on 200k+ cities).
CREATE INDEX IF NOT EXISTS idx_locations_asciiname_trgm
    ON locations USING GIN (lower(asciiname) gin_trgm_ops);

-- B-tree prefix index (text_pattern_ops) for sub-millisecond exact prefix autocomplete.
CREATE INDEX IF NOT EXISTS idx_locations_asciiname_prefix
    ON locations (lower(asciiname) text_pattern_ops);

-- B-tree index supporting population-prioritized ranking.
CREATE INDEX IF NOT EXISTS idx_locations_population_desc
    ON locations (population DESC);
