-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Phase 2A SaaS tables: users, subscriptions, monthly usage ledger, cloud chart vault, and reading cache.

CREATE TABLE IF NOT EXISTS users (
    id             UUID PRIMARY KEY,
    email          TEXT NOT NULL UNIQUE,
    password_hash  TEXT,
    google_sub     TEXT UNIQUE,
    display_name   TEXT NOT NULL DEFAULT '',
    tier           TEXT NOT NULL DEFAULT 'free' CHECK (tier IN ('free', 'pro')),
    report_credits INTEGER NOT NULL DEFAULT 0 CHECK (report_credits >= 0),
    ask_credits    INTEGER NOT NULL DEFAULT 0 CHECK (ask_credits >= 0),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS subscriptions (
    id                       UUID PRIMARY KEY,
    user_id                  UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider                 TEXT NOT NULL DEFAULT 'lemon_squeezy',
    external_subscription_id TEXT NOT NULL UNIQUE,
    external_customer_id     TEXT NOT NULL DEFAULT '',
    plan                     TEXT NOT NULL,
    status                   TEXT NOT NULL,
    current_period_end       TIMESTAMPTZ,
    created_at               TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at               TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_subscriptions_user_id
    ON subscriptions (user_id);

CREATE TABLE IF NOT EXISTS usage_ledger (
    user_id            UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    period_ym          TEXT NOT NULL,
    free_previews_used INTEGER NOT NULL DEFAULT 0 CHECK (free_previews_used >= 0),
    pro_reports_used   INTEGER NOT NULL DEFAULT 0 CHECK (pro_reports_used >= 0),
    ask_messages_used  INTEGER NOT NULL DEFAULT 0 CHECK (ask_messages_used >= 0),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (user_id, period_ym)
);

CREATE TABLE IF NOT EXISTS saved_charts (
    id          UUID PRIMARY KEY,
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    label       TEXT NOT NULL,
    birth_input JSONB NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_saved_charts_user_updated
    ON saved_charts (user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS reading_cache (
    cache_key        TEXT PRIMARY KEY,
    engine           TEXT NOT NULL,
    model            TEXT NOT NULL,
    sections         JSONB NOT NULL,
    hit_count        BIGINT NOT NULL DEFAULT 0 CHECK (hit_count >= 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_accessed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
