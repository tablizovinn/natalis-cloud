-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Email verification codes, canonical anti-alias email deduplication, and deleted-account quota carryover.

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS email_verified BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS canonical_email TEXT;

UPDATE users
SET canonical_email = LOWER(email)
WHERE canonical_email IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS idx_users_canonical_email
    ON users (canonical_email)
    WHERE canonical_email IS NOT NULL;

CREATE TABLE IF NOT EXISTS email_verification_codes (
    user_id      UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    code_hash    TEXT NOT NULL,
    attempts     INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    expires_at   TIMESTAMPTZ NOT NULL,
    last_sent_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS quota_carryover (
    email_hmac         TEXT NOT NULL,
    period_ym          TEXT NOT NULL,
    free_previews_used INTEGER NOT NULL DEFAULT 0 CHECK (free_previews_used >= 0),
    ask_messages_used  INTEGER NOT NULL DEFAULT 0 CHECK (ask_messages_used >= 0),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (email_hmac, period_ym)
);
