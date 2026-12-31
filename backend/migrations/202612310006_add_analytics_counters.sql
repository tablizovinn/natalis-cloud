-- SPDX-License-Identifier: AGPL-3.0-or-later

-- Zero-PII daily anonymous funnel counters for the Founder Admin Dashboard (`/admin`).
CREATE TABLE IF NOT EXISTS daily_analytics (
    day         DATE NOT NULL,
    event_key   TEXT NOT NULL,
    count       BIGINT NOT NULL DEFAULT 0,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (day, event_key)
);

CREATE INDEX IF NOT EXISTS idx_daily_analytics_day ON daily_analytics (day DESC);
