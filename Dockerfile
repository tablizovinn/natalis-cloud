# SPDX-License-Identifier: AGPL-3.0-or-later
# CPU-only multi-stage production image for Natalis Cloud (zero GPU required).

# --- Stage 1: Build React/Vite frontend bundle ---
FROM node:22-alpine AS frontend-builder
WORKDIR /build/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# --- Stage 2: Build release Rust binaries (natalis-server + natalis-cli) ---
FROM rust:1-bookworm AS backend-builder
WORKDIR /build/backend
COPY backend/Cargo.toml backend/Cargo.lock ./
COPY backend/migrations ./migrations
COPY backend/src ./src
RUN cargo build --release --locked --bins

# --- Stage 3: Minimal Debian runtime (non-root) ---
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system natalis \
    && useradd --system --gid natalis --home-dir /app --shell /usr/sbin/nologin natalis

WORKDIR /app
COPY --from=backend-builder /build/backend/target/release/natalis-server /usr/local/bin/natalis-server
COPY --from=backend-builder /build/backend/target/release/natalis-cli /usr/local/bin/natalis-cli
COPY --from=frontend-builder /build/frontend/dist /app/frontend/dist
COPY ephe/ /app/ephe/
RUN chown -R natalis:natalis /app

USER natalis
ENV EPHE_PATH=/app/ephe \
    FRONTEND_DIST=/app/frontend/dist \
    PORT=3000

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD sh -c 'curl -fsS "http://127.0.0.1:${PORT:-3000}/api/v1/health" || exit 1'

ENTRYPOINT ["/usr/local/bin/natalis-server"]
