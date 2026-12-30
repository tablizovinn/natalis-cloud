# Natalis

Corresponding source code for the Natalis web application (`AGPL-3.0-or-later`).

## Repository Contents

- `backend/` — Rust HTTP server, SQLx PostgreSQL migrations, Swiss Ephemeris (`swisseph-rs`) calculation engine, and OpenAI-compatible SSE client.
- `frontend/` — React / TypeScript / Vite client application.
- `.env.example` — Required environment variable template.
- `LICENSE` — GNU Affero General Public License v3.0.

## Build & Run

### Prerequisites
- Rust (stable, edition 2024)
- Node.js 20+
- PostgreSQL 16+ with `pg_trgm` and `unaccent` extensions
- Swiss Ephemeris DE441 `.se1` files in `./ephe/` (`sepl_18.se1`, `semo_18.se1`, `seas_18.se1`)

### Configuration
Copy `.env.example` to `backend/.env` and set `DATABASE_URL`, `JWT_SECRET`, and optional LLM / billing / email provider keys.

### Frontend
```bash
cd frontend && npm ci && npm run build
```

### Backend
```bash
cd backend && cargo build --release && ./target/release/natalis-server
```

## License

This software is licensed under the **GNU Affero General Public License v3.0 or later** (`AGPL-3.0-or-later`); see [LICENSE](LICENSE). Uses Swiss Ephemeris via `swisseph-rs`. Geographic city data is sourced from [GeoNames](https://www.geonames.org/) under **CC-BY 4.0**.
