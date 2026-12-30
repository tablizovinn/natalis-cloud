-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Phase 4 Weekly Peak Transit (<= 1.0°) email alert preferences for Pro subscribers.

CREATE TABLE IF NOT EXISTS transit_alert_prefs (
    user_id        UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    enabled        BOOLEAN NOT NULL DEFAULT FALSE,
    saved_chart_id UUID REFERENCES saved_charts(id) ON DELETE SET NULL,
    timezone       TEXT NOT NULL DEFAULT 'UTC',
    last_sent_at   TIMESTAMPTZ,
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
