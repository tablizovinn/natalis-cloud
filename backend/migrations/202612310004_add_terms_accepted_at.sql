-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Record timestamp when user accepted Terms of Service, Privacy Policy, and Disclaimer (18+).

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS terms_accepted_at TIMESTAMPTZ;
