-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Phase 3 Lemon Squeezy billing tables: customer portal URL + idempotent webhook event ledger.

ALTER TABLE subscriptions
    ADD COLUMN IF NOT EXISTS customer_portal_url TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS billing_events (
    event_key    TEXT PRIMARY KEY,
    provider     TEXT NOT NULL DEFAULT 'lemon_squeezy',
    event_name   TEXT NOT NULL,
    user_id      UUID REFERENCES users(id) ON DELETE SET NULL,
    payload_hash TEXT NOT NULL,
    processed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_billing_events_user_id
    ON billing_events (user_id);
