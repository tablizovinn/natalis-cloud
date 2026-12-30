// SPDX-License-Identifier: AGPL-3.0-or-later

//! **Natalis** — Deterministic natal birth chart calculation core, PostgreSQL atlas,
//! cloud/local AI interpreter orchestrator, SaaS auth/vault/quotas, and HTTP/SSE API server.

pub mod api;
pub mod astrology;
pub mod db;
pub mod ephemeris;
pub mod interpreter;
pub mod math;
pub mod saas;
pub mod time;
