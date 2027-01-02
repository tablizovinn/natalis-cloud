// SPDX-License-Identifier: AGPL-3.0-or-later

//! Axum HTTP/SSE API layer for Natalis (`v1.7.0`: FR-001..FR-009, Section 7 Security).
//!
//! Endpoints:
//! - `GET  /api/v1/health`                    — PostgreSQL, `.se1` ephemeris, LLM & queue readiness
//! - `GET  /api/v1/locations/search`          — Offline GeoNames `cities500` autocomplete (`< 50 ms`)
//! - `POST /api/v1/charts/{natal,transits,synastry,progressions,solar-return,composite}` — Instant deterministic chart JSON (`< 50 ms`)
//! - `POST /api/v1/charts/*/interpret`        — Unfiltered local GPU SSE interpretation streams
//! - `POST /api/ai/ask`                       — Grounded multi-turn SSE chart Q&A (`cache_prompt: true`)
//!
//! Privacy guarantee (Section 7 #5): request tracing logs only HTTP method, path, status,
//! and duration—never raw personal birth dates, times, coordinates, or names.

pub mod admin;
pub mod alerts;
pub mod billing;
pub mod rate_limit;
pub mod saas;
pub mod seo;
pub mod telemetry;

use crate::api::admin::{
    admin_billing_events_handler, admin_health_handler, admin_overview_handler,
    admin_user_action_handler, admin_users_handler, record_client_event_handler,
};
use crate::api::alerts::{
    AlertsRuntime, get_transit_alerts_handler, send_test_transit_digest_handler,
    unsubscribe_transit_alerts_handler, update_transit_alerts_handler,
};
use crate::api::billing::{
    BillingRuntime, billing_checkout_handler, billing_plans_handler, billing_portal_handler,
    dodo_webhook_handler, gumroad_webhook_handler,
};
use crate::api::rate_limit::IpRateLimiter;
use crate::api::saas::{
    AuthRuntime, auth_config_handler, authorize_and_route_ask, commit_ask_usage,
    create_vault_chart_handler, delete_account_handler, delete_vault_chart_handler,
    google_oauth_callback_handler, google_oauth_start_handler, list_vault_charts_handler,
    login_handler, logout_handler, me_handler, register_handler, resend_verification_handler,
    serve_reading_with_saas, verify_email_handler,
};
use crate::api::telemetry::{ApiTelemetry, telemetry_middleware};
use crate::astrology::composite::{CompositeChart, CompositeRequest, compute_composite_chart};
use crate::astrology::config::{NodeMode, OrbTable};
use crate::astrology::progressions::{
    ProgressedChart, ProgressionOrbTable, ProgressionRequest, compute_secondary_progressions,
};
use crate::astrology::solar_return::{
    SolarReturnChart, SolarReturnOrbTable, SolarReturnRequest, compute_solar_return,
};
use crate::astrology::synastry::{
    SynastryChart, SynastryOrbTable, SynastryRequest, compute_synastry,
};
use crate::astrology::transits::{
    TransitChart, TransitChartRequest, TransitOrbTable, compute_transit_chart,
};
use crate::astrology::{
    ChartError, NatalChart, NatalChartOptions, NatalChartRequest, compute_natal_chart,
};
use crate::db::{
    LocationRecord, check_health, geocoder::search_photon_fallback,
    search_locations_with_match_info,
};
use crate::ephemeris::{
    EphemerisEngine, EphemerisError, EphemerisStatus, NatalHouseSystem, PolarHouseFallback,
    ZodiacMode,
};
use crate::interpreter::ask::{AskValidationError, ChartAskRequest, prepare_ask};
use crate::interpreter::prompts::{
    InterpretSection, ReadingOptions, ReadingStyle, ReadingTone,
    build_all_section_prompts_with_options, build_composite_section_prompts,
    build_progression_section_prompts, build_section_prompt_with_options,
    build_solar_return_section_prompts, build_synastry_section_prompts,
    build_transit_section_prompts,
};
use crate::interpreter::{InterpreterError, LlmInterpreter, QueueSnapshot};
use crate::saas::{
    AlertsConfig, AuthService, BillingConfig, GoogleOAuthConfig, TurnstileConfig,
    record_daily_event,
};
use crate::time::{DstDisambiguation, LocalBirthInput, TimeError};
use axum::extract::{ConnectInfo, Extension, Query, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer};
use tracing::Level;

/// Shared immutable application state cloned cheaply across Axum request handlers.
#[derive(Clone)]
pub struct AppState {
    pub ephemeris: Arc<EphemerisEngine>,
    pub pool: PgPool,
    pub interpreter: LlmInterpreter,
}

/// Configuration for building the HTTP router (CORS, rate limits, optional static SPA directory).
#[derive(Debug, Clone)]
pub struct ApiConfig {
    pub cors_allowed_origin: String,
    /// Optional path to compiled React production build (`frontend/dist`).
    pub frontend_dist: Option<PathBuf>,
    /// Per-IP burst capacity for math & location API endpoints.
    pub api_rate_burst: u32,
    /// Per-IP token refill rate (requests/sec) for math & location API endpoints.
    pub api_rate_per_sec: f64,
    /// Per-IP burst capacity for all SSE `/interpret` and `/api/ai/ask` endpoints.
    pub interpret_rate_burst: u32,
    /// Per-IP token refill rate (requests/sec) for all SSE `/interpret` and `/api/ai/ask` endpoints.
    pub interpret_rate_per_sec: f64,
    /// Enforce authenticated user accounts + tier quotas on AI endpoints (true in SaaS mode).
    pub auth_required: bool,
    /// Session token signer/verifier for auth and vault routes.
    pub auth: AuthService,
    /// Dodo Payments API key, product IDs, and webhook signing secret.
    pub billing: BillingConfig,
    /// Resend email digest configuration for weekly Peak Transit alerts.
    pub alerts: AlertsConfig,
    /// Trust proxy IP headers (`CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For`).
    /// Enable ONLY when running behind Cloudflare, Caddy, Fly.io, or another trusted reverse proxy.
    pub trust_proxy_headers: bool,
    /// Optional Cloudflare Turnstile bot protection config for free account signups.
    pub turnstile: TurnstileConfig,
    /// Optional Google OAuth 2.0 ("Continue with Google") config.
    pub google_oauth: GoogleOAuthConfig,
    /// Require verified email before unlocking AI readings and Q&A.
    pub email_verification_required: bool,
    /// Allow creating new accounts via email + password (auto-disabled in prod when Google OAuth is active without email verification).
    pub allow_password_signup: bool,
    /// Lowercase allowlisted emails permitted to access `/api/v1/admin/*`.
    pub admin_emails: Vec<String>,
    /// Emit `X-Robots-Tag: noindex, nofollow` across all responses (set `true` on staging).
    pub robots_noindex: bool,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            cors_allowed_origin: "http://localhost:5173".to_string(),
            frontend_dist: None,
            api_rate_burst: 120,
            api_rate_per_sec: 4.0,
            interpret_rate_burst: 6,
            interpret_rate_per_sec: 0.25,
            auth_required: false,
            auth: AuthService::ephemeral_random(false),
            billing: BillingConfig::default(),
            alerts: AlertsConfig::default(),
            trust_proxy_headers: false,
            turnstile: TurnstileConfig::default(),
            google_oauth: GoogleOAuthConfig::default(),
            email_verification_required: false,
            allow_password_signup: true,
            admin_emails: Vec::new(),
            robots_noindex: false,
        }
    }
}

/// Extract the effective client IP address for rate limiting and Turnstile checks.
///
/// When `trust_proxy_headers` is `false`, spoofable proxy headers are strictly ignored.
/// When `true`, checks `CF-Connecting-IP` → `X-Real-IP` → first entry of `X-Forwarded-For`
/// before falling back to the TCP peer address.
#[must_use]
pub fn extract_client_ip(
    headers: &HeaderMap,
    peer_ip: IpAddr,
    trust_proxy_headers: bool,
) -> IpAddr {
    if !trust_proxy_headers {
        return peer_ip;
    }

    for header_name in ["cf-connecting-ip", "x-real-ip"] {
        if let Some(ip) = headers
            .get(header_name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .and_then(|s| s.parse::<IpAddr>().ok())
        {
            return ip;
        }
    }

    if let Some(ip) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(',').next())
        .map(str::trim)
        .and_then(|s| s.parse::<IpAddr>().ok())
    {
        return ip;
    }

    peer_ip
}

/// Build the complete Axum [`Router`] with security headers (CSP, HSTS, nosniff, DENY),
/// per-IP rate limiting, strict CORS, optional static SPA serving, and privacy-safe tracing.
pub fn build_router(state: AppState, config: &ApiConfig) -> Router {
    let cors = build_cors_layer(&config.cors_allowed_origin);
    let api_limiter = IpRateLimiter::new(config.api_rate_burst, config.api_rate_per_sec);
    let interpret_limiter =
        IpRateLimiter::new(config.interpret_rate_burst, config.interpret_rate_per_sec);

    let trace = TraceLayer::new_for_http()
        .make_span_with(DefaultMakeSpan::new().level(Level::INFO))
        .on_response(DefaultOnResponse::new().level(Level::INFO));

    let trust_proxy = config.trust_proxy_headers;
    let shared_http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let math_routes = Router::new()
        .route("/api/v1/locations/search", get(search_locations_handler))
        .route("/api/v1/charts/natal", post(natal_chart_handler))
        .route("/api/v1/charts/transits", post(transit_chart_handler))
        .route("/api/v1/charts/synastry", post(synastry_chart_handler))
        .route(
            "/api/v1/charts/progressions",
            post(progression_chart_handler),
        )
        .route(
            "/api/v1/charts/solar-return",
            post(solar_return_chart_handler),
        )
        .route("/api/v1/charts/composite", post(composite_chart_handler))
        .route("/api/v1/analytics/event", post(record_client_event_handler))
        .route_layer(middleware::from_fn_with_state(
            (api_limiter.clone(), trust_proxy),
            rate_limit_middleware,
        ));

    let interpret_routes = Router::new()
        .route(
            "/api/v1/charts/natal/interpret",
            post(interpret_natal_chart_handler),
        )
        .route(
            "/api/v1/charts/transits/interpret",
            post(interpret_transits_handler),
        )
        .route(
            "/api/v1/charts/synastry/interpret",
            post(interpret_synastry_handler),
        )
        .route(
            "/api/v1/charts/progressions/interpret",
            post(interpret_progressions_handler),
        )
        .route(
            "/api/v1/charts/solar-return/interpret",
            post(interpret_solar_return_handler),
        )
        .route(
            "/api/v1/charts/composite/interpret",
            post(interpret_composite_handler),
        )
        .route("/api/ai/ask", post(ask_chart_handler))
        .route("/api/ai/section", post(regenerate_section_handler))
        .route_layer(middleware::from_fn_with_state(
            (interpret_limiter, trust_proxy),
            rate_limit_middleware,
        ));

    let saas_routes = Router::new()
        .route("/api/v1/auth/config", get(auth_config_handler))
        .route("/api/v1/auth/register", post(register_handler))
        .route("/api/v1/auth/login", post(login_handler))
        .route("/api/v1/auth/logout", post(logout_handler))
        .route("/api/v1/auth/verify-email", post(verify_email_handler))
        .route(
            "/api/v1/auth/resend-verification",
            post(resend_verification_handler),
        )
        .route("/api/v1/auth/google/start", get(google_oauth_start_handler))
        .route(
            "/api/v1/auth/google/callback",
            get(google_oauth_callback_handler),
        )
        .route(
            "/api/v1/auth/me",
            get(me_handler).delete(delete_account_handler),
        )
        .route(
            "/api/v1/vault/charts",
            get(list_vault_charts_handler).post(create_vault_chart_handler),
        )
        .route(
            "/api/v1/vault/charts/{id}",
            axum::routing::delete(delete_vault_chart_handler),
        )
        .route("/api/v1/billing/plans", get(billing_plans_handler))
        .route("/api/v1/billing/checkout", post(billing_checkout_handler))
        .route("/api/v1/billing/portal", post(billing_portal_handler))
        .route(
            "/api/v1/alerts/transits",
            get(get_transit_alerts_handler).put(update_transit_alerts_handler),
        )
        .route(
            "/api/v1/alerts/transits/send-test",
            post(send_test_transit_digest_handler),
        )
        .route(
            "/api/v1/alerts/transits/unsubscribe",
            get(unsubscribe_transit_alerts_handler).post(unsubscribe_transit_alerts_handler),
        )
        .route("/api/v1/admin/overview", get(admin_overview_handler))
        .route("/api/v1/admin/health", get(admin_health_handler))
        .route("/api/v1/admin/users", get(admin_users_handler))
        .route(
            "/api/v1/admin/users/{id}/action",
            post(admin_user_action_handler),
        )
        .route(
            "/api/v1/admin/billing-events",
            get(admin_billing_events_handler),
        )
        .route_layer(middleware::from_fn_with_state(
            (api_limiter.clone(), trust_proxy),
            rate_limit_middleware,
        ));

    let auth_runtime = AuthRuntime {
        auth_required: config.auth_required,
        auth: config.auth.clone(),
        turnstile: config.turnstile.clone(),
        google_oauth: config.google_oauth.clone(),
        email_verification_required: config.email_verification_required,
        allow_password_signup: config.allow_password_signup,
        admin_emails: config.admin_emails.clone(),
        robots_noindex: config.robots_noindex,
        alerts: config.alerts.clone(),
        trust_proxy_headers: config.trust_proxy_headers,
        http: shared_http.clone(),
    };
    let billing_runtime = BillingRuntime {
        config: config.billing.clone(),
        http: shared_http.clone(),
    };
    let alerts_runtime = AlertsRuntime {
        config: config.alerts.clone(),
        http: shared_http,
    };
    let telemetry = Arc::new(ApiTelemetry::new());

    let mut router = Router::new()
        .route("/api/v1/health", get(health_handler))
        .route("/api/v1/billing/webhook", post(dodo_webhook_handler))
        .route(
            "/api/v1/billing/gumroad/webhook",
            post(gumroad_webhook_handler),
        )
        .merge(math_routes)
        .merge(interpret_routes)
        .merge(saas_routes)
        .layer(Extension(auth_runtime))
        .layer(Extension(billing_runtime))
        .layer(Extension(alerts_runtime))
        .layer(Extension(Arc::clone(&telemetry)))
        .layer(middleware::from_fn_with_state(
            telemetry,
            telemetry_middleware,
        ))
        .with_state(state);

    if let Some(ref dist_dir) = config.frontend_dist {
        let index_file = dist_dir.join("index.html");
        if dist_dir.is_dir() && index_file.is_file() {
            // `/admin` is never SEO-indexed; serve the raw SPA shell directly.
            router = router.route_service("/admin", ServeFile::new(&index_file));

            // Server-inject unique `<title>`, `<meta>`, `<link rel="canonical">`, `og:image`,
            // `FAQPage` JSON-LD, and `<noscript>` copy on all 49 indexable SPA routes
            // (13 core/calculator/legal routes + 36 Sun/Moon/Rising zodiac sign guides).
            let sign_guides = crate::api::seo::all_sign_guide_routes();
            match std::fs::read_to_string(&index_file) {
                Ok(template) => {
                    for meta in crate::api::seo::SEO_ROUTE_METAS {
                        let html = Arc::new(crate::api::seo::render_seo_html(&template, meta));
                        router = router.route(
                            meta.path,
                            get(move || {
                                let html = Arc::clone(&html);
                                async move { Html((*html).clone()) }
                            }),
                        );
                    }
                    for guide in &sign_guides {
                        let view = guide.as_view();
                        let html =
                            Arc::new(crate::api::seo::render_seo_html_view(&template, &view));
                        router = router.route(
                            &guide.path,
                            get(move || {
                                let html = Arc::clone(&html);
                                async move { Html((*html).clone()) }
                            }),
                        );
                    }
                }
                Err(_) => {
                    for meta in crate::api::seo::SEO_ROUTE_METAS {
                        router = router.route_service(meta.path, ServeFile::new(&index_file));
                    }
                    for guide in &sign_guides {
                        router = router.route_service(&guide.path, ServeFile::new(&index_file));
                    }
                }
            }
            let static_service =
                ServeDir::new(dist_dir).not_found_service(ServeFile::new(index_file));
            router = router.fallback_service(static_service);
        }
    }

    let csp = if config.turnstile.is_enabled() {
        "default-src 'self'; script-src 'self' https://challenges.cloudflare.com https://static.cloudflareinsights.com; frame-src 'self' https://challenges.cloudflare.com; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' https://cloudflareinsights.com; frame-ancestors 'none'; base-uri 'self'"
    } else {
        "default-src 'self'; script-src 'self' https://static.cloudflareinsights.com; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' https://cloudflareinsights.com; frame-ancestors 'none'; base-uri 'self'"
    };

    if config.robots_noindex {
        router = router.layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-robots-tag"),
            HeaderValue::from_static("noindex, nofollow"),
        ));
    }

    router
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static(csp),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("strict-transport-security"),
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-frame-options"),
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(cors)
        .layer(trace)
}

async fn rate_limit_middleware(
    State((limiter, trust_proxy_headers)): State<(IpRateLimiter, bool)>,
    request: Request,
    next: Next,
) -> Response {
    let peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |ci| ci.0.ip());
    let client_ip = extract_client_ip(request.headers(), peer_ip, trust_proxy_headers);

    match limiter.check(client_ip) {
        Ok(()) => next.run(request).await,
        Err(retry_after) => {
            let mut resp = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ApiErrorBody {
                    code: "rate_limited".to_string(),
                    message: format!(
                        "Too many requests from your client. Retry after {retry_after} seconds."
                    ),
                    details: Some(serde_json::json!({ "retry_after_seconds": retry_after })),
                }),
            )
                .into_response();
            if let Ok(hv) = HeaderValue::from_str(&retry_after.to_string()) {
                resp.headers_mut()
                    .insert(HeaderName::from_static("retry-after"), hv);
            }
            resp
        }
    }
}

fn build_cors_layer(origin_str: &str) -> CorsLayer {
    let allow_origin = HeaderValue::from_str(origin_str)
        .map(AllowOrigin::exact)
        .unwrap_or_else(|_| AllowOrigin::exact(HeaderValue::from_static("http://localhost:5173")));

    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            axum::http::header::CONTENT_TYPE,
            axum::http::header::ACCEPT,
            axum::http::header::AUTHORIZATION,
        ])
        .allow_credentials(true)
}

/// Structured JSON error envelope returned by all API routes.
#[derive(Debug, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

/// Typed API error mapping cleanly to HTTP status codes with zero panics.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub body: ApiErrorBody,
}

impl ApiError {
    pub(crate) fn unprocessable(
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<serde_json::Value>,
    ) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details,
            },
        }
    }

    pub(crate) fn unauthorized(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }

    pub(crate) fn forbidden(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }

    pub(crate) fn payment_required(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::PAYMENT_REQUIRED,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }

    pub(crate) fn not_found(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }

    pub(crate) fn conflict(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }

    pub(crate) fn service_unavailable(
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<serde_json::Value>,
    ) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details,
            },
        }
    }

    pub(crate) fn bad_gateway(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }

    pub(crate) fn internal(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            body: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details: None,
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}

// -----------------------------------------------------------------------------
// GET /api/v1/health
// -----------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
pub struct ComponentHealth {
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub database: ComponentHealth,
    pub ephemeris: EphemerisStatus,
    pub llm: ComponentHealth,
    pub llm_queue: QueueSnapshot,
}

async fn health_handler(State(state): State<AppState>) -> (StatusCode, Json<HealthResponse>) {
    let db_health = match check_health(&state.pool).await {
        Ok(count) => ComponentHealth {
            ok: true,
            detail: format!("connected ({count} locations loaded)"),
        },
        Err(err) => ComponentHealth {
            ok: false,
            detail: format!("unavailable: {err}"),
        },
    };

    let llm_health = match state.interpreter.probe_health().await {
        Ok(detail) => ComponentHealth { ok: true, detail },
        Err(err) => ComponentHealth {
            ok: false,
            detail: err.to_string(),
        },
    };
    let llm_queue = state.interpreter.queue_snapshot();
    let ephe_status = state.ephemeris.status();

    let (status_code, status_label) = if !db_health.ok {
        (StatusCode::SERVICE_UNAVAILABLE, "unhealthy")
    } else if !llm_health.ok {
        // Math & atlas are healthy; AI interpreter is offline (will return 503 on /interpret).
        (StatusCode::OK, "degraded_llm_offline")
    } else {
        (StatusCode::OK, "ok")
    };

    (
        status_code,
        Json(HealthResponse {
            status: status_label.to_string(),
            database: db_health,
            ephemeris: ephe_status,
            llm: llm_health,
            llm_queue,
        }),
    )
}

// -----------------------------------------------------------------------------
// GET /api/v1/locations/search
// -----------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct LocationSearchParams {
    pub q: String,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LocationSearchResponse {
    pub query: String,
    pub count: usize,
    pub attribution: String,
    pub locations: Vec<LocationRecord>,
}

async fn search_locations_handler(
    State(state): State<AppState>,
    Extension(telemetry): Extension<Arc<ApiTelemetry>>,
    Query(params): Query<LocationSearchParams>,
) -> Result<Json<LocationSearchResponse>, ApiError> {
    let trimmed = params.q.trim();
    let char_len = trimmed.chars().count();
    if char_len < 2 {
        return Err(ApiError::unprocessable(
            "query_too_short",
            "Location search query must contain at least 2 characters.",
            None,
        ));
    }
    if char_len > 100 {
        return Err(ApiError::unprocessable(
            "query_too_long",
            "Location search query must not exceed 100 characters.",
            None,
        ));
    }

    let limit = params.limit.unwrap_or(10);
    let clamped_limit = limit.clamp(1, 25) as usize;
    let (mut locations, strong_local_match) =
        search_locations_with_match_info(&state.pool, trimmed, limit)
            .await
            .map_err(|err| {
                ApiError::internal("database_error", format!("Location search failed: {err}"))
            })?;

    let mut used_osm = false;
    if !strong_local_match && char_len >= 3 {
        let osm_hits =
            search_photon_fallback(&state.pool, trimmed, limit.clamp(1, 8) as usize).await;
        telemetry.record_photon(true, None);
        if !osm_hits.is_empty() {
            used_osm = true;
            let mut merged: Vec<LocationRecord> = Vec::with_capacity(clamped_limit);
            let mut seen = std::collections::HashSet::new();
            for rec in osm_hits.into_iter().chain(locations) {
                let key = (rec.name.to_lowercase(), rec.country_code.clone());
                if seen.insert(key) {
                    merged.push(rec);
                    if merged.len() >= clamped_limit {
                        break;
                    }
                }
            }
            locations = merged;
        }
    }

    let attribution = if used_osm {
        "Geographic data from GeoNames (https://www.geonames.org/, CC-BY 4.0) and OpenStreetMap via Photon (ODbL)."
    } else {
        "Geographic data from GeoNames (https://www.geonames.org/) under CC-BY 4.0."
    };

    Ok(Json(LocationSearchResponse {
        query: trimmed.to_string(),
        count: locations.len(),
        attribution: attribution.to_string(),
        locations,
    }))
}

// -----------------------------------------------------------------------------
// POST /api/v1/charts/natal
// -----------------------------------------------------------------------------

/// Typed HTTP request payload for `POST /api/v1/charts/natal`.
#[derive(Debug, Deserialize)]
pub struct NatalChartApiRequest {
    /// Local birth date (`YYYY-MM-DD`).
    pub date: String,
    /// Local birth time (`HH:MM` or `HH:MM:SS`). Omit or pass `null` when `unknown_time = true`.
    #[serde(default)]
    pub time: Option<String>,
    /// Activate Unknown Birth Time mode (FR-005): defaults calculation to `12:00:00` local time
    /// and omits Ascendant, Midheaven, houses, Part of Fortune, and angle aspects.
    #[serde(default)]
    pub unknown_time: bool,
    /// Canonical IANA timezone identifier (e.g. `"Europe/London"`, `"Asia/Kathmandu"`).
    pub timezone: String,
    /// Required only when local time falls inside a fall-back DST fold (`"earlier"` | `"later"`).
    #[serde(default)]
    pub disambiguation: Option<DstDisambiguation>,
    /// Birth latitude in decimal degrees (`-90.0..=90.0`).
    pub latitude: f64,
    /// Birth longitude in decimal degrees (`-180.0..=180.0`).
    pub longitude: f64,
    #[serde(default)]
    pub zodiac_mode: ZodiacMode,
    #[serde(default)]
    pub house_system: NatalHouseSystem,
    #[serde(default)]
    pub polar_fallback: PolarHouseFallback,
    #[serde(default)]
    pub node_mode: NodeMode,
    #[serde(default)]
    pub include_minor_aspects: bool,
    #[serde(default)]
    pub style: ReadingStyle,
    #[serde(default)]
    pub tone: ReadingTone,
    #[serde(default)]
    pub section_index: Option<u8>,
}

/// Request payload for `POST /api/ai/section` single-section regeneration.
#[derive(Debug, Deserialize)]
pub struct SingleSectionApiRequest {
    pub natal: NatalChartApiRequest,
    #[serde(default)]
    pub style: ReadingStyle,
    #[serde(default)]
    pub tone: ReadingTone,
    pub section_index: u8,
}

async fn natal_chart_handler(
    State(state): State<AppState>,
    Json(payload): Json<NatalChartApiRequest>,
) -> Result<Json<NatalChart>, ApiError> {
    let request = parse_chart_request(payload)?;
    // Pure CPU calculation takes ~0.5–2 ms; runs cleanly without blocking the DB or LLM.
    let chart = compute_natal_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let pool = state.pool.clone();
    tokio::spawn(async move {
        record_daily_event(&pool, "chart:natal").await;
    });
    Ok(Json(chart))
}

/// `POST /api/v1/charts/natal/interpret` — Server-Sent Events (SSE) endpoint streaming the
/// 4-section (or single `section_index`) AI reading from the configured cloud or local LLM.
async fn interpret_natal_chart_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<NatalChartApiRequest>,
) -> Result<Response, ApiError> {
    let options = ReadingOptions {
        style: payload.style,
        tone: payload.tone,
    };
    let section_index = payload.section_index;
    if let Some(idx) = section_index
        && InterpretSection::from_index(idx).is_none()
    {
        return Err(ApiError::unprocessable(
            "invalid_section_index",
            format!("section_index must be between 1 and 4 (received {idx})."),
            Some(serde_json::json!({ "valid_range": [1, 4] })),
        ));
    }

    let request = parse_chart_request(payload)?;
    let chart = compute_natal_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = match section_index {
        Some(idx) => {
            let sec = InterpretSection::from_index(idx).ok_or_else(|| {
                ApiError::unprocessable("invalid_section_index", "bad index", None)
            })?;
            vec![build_section_prompt_with_options(&chart, sec, options)]
        }
        None => build_all_section_prompts_with_options(&chart, options),
    };
    let cache_payload = serde_json::json!({
        "chart": &chart,
        "options": &options,
        "section_index": section_index,
    });

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "natal",
        options.style,
        section_index,
        &cache_payload,
        prompts,
    )
    .await
}

/// `POST /api/ai/section` — Stream a single regenerated natal reading section reusing
/// the canonical KV-cached system prefix (`cache_prompt: true`).
async fn regenerate_section_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<SingleSectionApiRequest>,
) -> Result<Response, ApiError> {
    let Some(sec) = InterpretSection::from_index(payload.section_index) else {
        return Err(ApiError::unprocessable(
            "invalid_section_index",
            format!(
                "section_index must be between 1 and 4 (received {}).",
                payload.section_index
            ),
            Some(serde_json::json!({ "valid_range": [1, 4] })),
        ));
    };
    let options = ReadingOptions {
        style: payload.style,
        tone: payload.tone,
    };
    let request = parse_chart_request(payload.natal)?;
    let chart = compute_natal_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = vec![build_section_prompt_with_options(&chart, sec, options)];
    let cache_payload = serde_json::json!({
        "chart": &chart,
        "options": &options,
        "section_index": Some(payload.section_index),
    });

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "natal",
        options.style,
        Some(payload.section_index),
        &cache_payload,
        prompts,
    )
    .await
}

fn parse_chart_request(payload: NatalChartApiRequest) -> Result<NatalChartRequest, ApiError> {
    let date: Date = payload.date.trim().parse().map_err(|e| {
        ApiError::unprocessable(
            "invalid_date",
            format!(
                "Invalid birth date '{}': expected YYYY-MM-DD ({e})",
                payload.date
            ),
            None,
        )
    })?;

    let time: Option<Time> = if payload.unknown_time {
        None
    } else {
        match payload.time.as_deref().map(str::trim) {
            Some(t) if !t.is_empty() => {
                let parsed: Time = t.parse().map_err(|e| {
                    ApiError::unprocessable(
                        "invalid_time",
                        format!("Invalid birth time '{t}': expected HH:MM or HH:MM:SS ({e})"),
                        None,
                    )
                })?;
                Some(parsed)
            }
            _ => {
                return Err(ApiError::unprocessable(
                    "missing_birth_time",
                    "Birth time is required unless unknown_time is set to true.",
                    None,
                ));
            }
        }
    };

    Ok(NatalChartRequest {
        birth: LocalBirthInput {
            date,
            time,
            timezone: payload.timezone,
            disambiguation: payload.disambiguation,
        },
        latitude: payload.latitude,
        longitude: payload.longitude,
        options: NatalChartOptions {
            zodiac_mode: payload.zodiac_mode,
            house_system: payload.house_system,
            polar_fallback: payload.polar_fallback,
            node_mode: payload.node_mode,
            include_minor_aspects: payload.include_minor_aspects,
            orb_table: OrbTable::default(),
        },
    })
}

/// Typed HTTP request payload for `POST /api/v1/charts/transits` and `/transits/interpret`.
#[derive(Debug, Deserialize)]
pub struct TransitChartApiRequest {
    pub natal: NatalChartApiRequest,
    /// Target local date for transits (`YYYY-MM-DD`).
    pub transit_date: String,
    /// Target local time for transits (`HH:MM` or `HH:MM:SS`).
    pub transit_time: String,
    /// Canonical IANA timezone identifier for the target transit instant.
    pub transit_timezone: String,
    #[serde(default)]
    pub transit_disambiguation: Option<DstDisambiguation>,
}

async fn transit_chart_handler(
    State(state): State<AppState>,
    Json(payload): Json<TransitChartApiRequest>,
) -> Result<Json<TransitChart>, ApiError> {
    let request = parse_transit_request(payload)?;
    let chart = compute_transit_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let pool = state.pool.clone();
    tokio::spawn(async move {
        record_daily_event(&pool, "chart:transits").await;
    });
    Ok(Json(chart))
}

async fn interpret_transits_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<TransitChartApiRequest>,
) -> Result<Response, ApiError> {
    let request = parse_transit_request(payload)?;
    let chart = compute_transit_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = build_transit_section_prompts(&chart);
    let cache_payload = serde_json::to_value(&chart).unwrap_or_default();

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "transits",
        ReadingStyle::Deep,
        None,
        &cache_payload,
        prompts,
    )
    .await
}

fn parse_transit_request(payload: TransitChartApiRequest) -> Result<TransitChartRequest, ApiError> {
    let natal = parse_chart_request(payload.natal)?;
    let t_date: Date = payload.transit_date.trim().parse().map_err(|e| {
        ApiError::unprocessable(
            "invalid_transit_date",
            format!(
                "Invalid transit date '{}': expected YYYY-MM-DD ({e})",
                payload.transit_date
            ),
            None,
        )
    })?;
    let t_time: Time = payload.transit_time.trim().parse().map_err(|e| {
        ApiError::unprocessable(
            "invalid_transit_time",
            format!(
                "Invalid transit time '{}': expected HH:MM or HH:MM:SS ({e})",
                payload.transit_time
            ),
            None,
        )
    })?;

    Ok(TransitChartRequest {
        natal,
        transit_time: LocalBirthInput {
            date: t_date,
            time: Some(t_time),
            timezone: payload.transit_timezone,
            disambiguation: payload.transit_disambiguation,
        },
        transit_orbs: TransitOrbTable::default(),
    })
}

/// Typed HTTP request payload for `POST /api/v1/charts/synastry` and `/synastry/interpret`.
#[derive(Debug, Deserialize)]
pub struct SynastryApiRequest {
    #[serde(default)]
    pub label_a: String,
    #[serde(default)]
    pub label_b: String,
    pub person_a: NatalChartApiRequest,
    pub person_b: NatalChartApiRequest,
}

async fn synastry_chart_handler(
    State(state): State<AppState>,
    Json(payload): Json<SynastryApiRequest>,
) -> Result<Json<SynastryChart>, ApiError> {
    let request = parse_synastry_request(payload)?;
    let chart = compute_synastry(&state.ephemeris, &request).map_err(map_chart_error)?;
    let pool = state.pool.clone();
    tokio::spawn(async move {
        record_daily_event(&pool, "chart:synastry").await;
    });
    Ok(Json(chart))
}

async fn interpret_synastry_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<SynastryApiRequest>,
) -> Result<Response, ApiError> {
    let request = parse_synastry_request(payload)?;
    let chart = compute_synastry(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = build_synastry_section_prompts(&chart);
    let cache_payload = serde_json::to_value(&chart).unwrap_or_default();

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "synastry",
        ReadingStyle::Deep,
        None,
        &cache_payload,
        prompts,
    )
    .await
}

fn parse_synastry_request(payload: SynastryApiRequest) -> Result<SynastryRequest, ApiError> {
    let person_a = parse_chart_request(payload.person_a)?;
    let person_b = parse_chart_request(payload.person_b)?;
    Ok(SynastryRequest {
        label_a: payload.label_a,
        label_b: payload.label_b,
        person_a,
        person_b,
        synastry_orbs: SynastryOrbTable::default(),
    })
}

/// Typed HTTP request payload for `POST /api/v1/charts/progressions` and `/progressions/interpret`.
#[derive(Debug, Deserialize)]
pub struct ProgressionApiRequest {
    pub natal: NatalChartApiRequest,
    /// Target local date for Secondary Progressions (`YYYY-MM-DD`, must be `>=` birth date).
    pub target_date: String,
    /// Target local time (`HH:MM` or `HH:MM:SS`).
    pub target_time: String,
    /// Canonical IANA timezone identifier for the target instant.
    pub target_timezone: String,
    #[serde(default)]
    pub target_disambiguation: Option<DstDisambiguation>,
}

async fn progression_chart_handler(
    State(state): State<AppState>,
    Json(payload): Json<ProgressionApiRequest>,
) -> Result<Json<ProgressedChart>, ApiError> {
    let request = parse_progression_request(payload)?;
    let chart =
        compute_secondary_progressions(&state.ephemeris, &request).map_err(map_chart_error)?;
    let pool = state.pool.clone();
    tokio::spawn(async move {
        record_daily_event(&pool, "chart:progressions").await;
    });
    Ok(Json(chart))
}

async fn interpret_progressions_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<ProgressionApiRequest>,
) -> Result<Response, ApiError> {
    let request = parse_progression_request(payload)?;
    let chart =
        compute_secondary_progressions(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = build_progression_section_prompts(&chart);
    let cache_payload = serde_json::to_value(&chart).unwrap_or_default();

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "progressions",
        ReadingStyle::Deep,
        None,
        &cache_payload,
        prompts,
    )
    .await
}

fn parse_progression_request(
    payload: ProgressionApiRequest,
) -> Result<ProgressionRequest, ApiError> {
    let natal = parse_chart_request(payload.natal)?;
    let t_date: Date = payload.target_date.trim().parse().map_err(|e| {
        ApiError::unprocessable(
            "invalid_target_date",
            format!(
                "Invalid target date '{}': expected YYYY-MM-DD ({e})",
                payload.target_date
            ),
            None,
        )
    })?;
    let t_time: Time = payload.target_time.trim().parse().map_err(|e| {
        ApiError::unprocessable(
            "invalid_target_time",
            format!(
                "Invalid target time '{}': expected HH:MM or HH:MM:SS ({e})",
                payload.target_time
            ),
            None,
        )
    })?;

    Ok(ProgressionRequest {
        natal,
        target_time: LocalBirthInput {
            date: t_date,
            time: Some(t_time),
            timezone: payload.target_timezone,
            disambiguation: payload.target_disambiguation,
        },
        progression_orbs: ProgressionOrbTable::default(),
    })
}

/// Typed HTTP request payload for `POST /api/v1/charts/solar-return` and `/solar-return/interpret`.
#[derive(Debug, Deserialize)]
pub struct SolarReturnApiRequest {
    pub natal: NatalChartApiRequest,
    pub return_year: i16,
    #[serde(default)]
    pub return_latitude: Option<f64>,
    #[serde(default)]
    pub return_longitude: Option<f64>,
    #[serde(default)]
    pub return_timezone: Option<String>,
}

async fn solar_return_chart_handler(
    State(state): State<AppState>,
    Json(payload): Json<SolarReturnApiRequest>,
) -> Result<Json<SolarReturnChart>, ApiError> {
    let request = parse_solar_return_request(payload)?;
    let chart = compute_solar_return(&state.ephemeris, &request).map_err(map_chart_error)?;
    let pool = state.pool.clone();
    tokio::spawn(async move {
        record_daily_event(&pool, "chart:solar_return").await;
    });
    Ok(Json(chart))
}

async fn interpret_solar_return_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<SolarReturnApiRequest>,
) -> Result<Response, ApiError> {
    let request = parse_solar_return_request(payload)?;
    let chart = compute_solar_return(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = build_solar_return_section_prompts(&chart);
    let cache_payload = serde_json::to_value(&chart).unwrap_or_default();

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "solar_return",
        ReadingStyle::Deep,
        None,
        &cache_payload,
        prompts,
    )
    .await
}

fn parse_solar_return_request(
    payload: SolarReturnApiRequest,
) -> Result<SolarReturnRequest, ApiError> {
    let natal = parse_chart_request(payload.natal)?;
    Ok(SolarReturnRequest {
        natal,
        return_year: payload.return_year,
        return_latitude: payload.return_latitude,
        return_longitude: payload.return_longitude,
        return_timezone: payload.return_timezone,
        sr_orbs: SolarReturnOrbTable::default(),
    })
}

async fn composite_chart_handler(
    State(state): State<AppState>,
    Json(payload): Json<SynastryApiRequest>,
) -> Result<Json<CompositeChart>, ApiError> {
    let request = parse_composite_request(payload)?;
    let chart = compute_composite_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let pool = state.pool.clone();
    tokio::spawn(async move {
        record_daily_event(&pool, "chart:composite").await;
    });
    Ok(Json(chart))
}

async fn interpret_composite_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<SynastryApiRequest>,
) -> Result<Response, ApiError> {
    let request = parse_composite_request(payload)?;
    let chart = compute_composite_chart(&state.ephemeris, &request).map_err(map_chart_error)?;
    let prompts = build_composite_section_prompts(&chart);
    let cache_payload = serde_json::to_value(&chart).unwrap_or_default();

    serve_reading_with_saas(
        &state,
        &auth_rt,
        &headers,
        "composite",
        ReadingStyle::Deep,
        None,
        &cache_payload,
        prompts,
    )
    .await
}

fn parse_composite_request(payload: SynastryApiRequest) -> Result<CompositeRequest, ApiError> {
    let person_a = parse_chart_request(payload.person_a)?;
    let person_b = parse_chart_request(payload.person_b)?;
    Ok(CompositeRequest {
        label_a: payload.label_a,
        label_b: payload.label_b,
        person_a,
        person_b,
    })
}

async fn ask_chart_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<ChartAskRequest>,
) -> Result<Response, ApiError> {
    let (tier, pending_usage) = authorize_and_route_ask(&state, &auth_rt, &headers).await?;
    let prepared = prepare_ask(payload).map_err(map_ask_validation_error)?;

    let stream = state
        .interpreter
        .start_ask_stream_for_tier(prepared, tier)
        .await
        .map_err(map_interpreter_error)?;

    commit_ask_usage(&state, pending_usage).await;

    Ok(Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response())
}

fn map_ask_validation_error(err: AskValidationError) -> ApiError {
    let details = match &err {
        AskValidationError::QuestionTooLong { max_chars, .. } => {
            Some(serde_json::json!({ "max_chars": max_chars }))
        }
        AskValidationError::ChartDataTooLarge { max_bytes } => {
            Some(serde_json::json!({ "max_bytes": max_bytes }))
        }
        _ => None,
    };
    ApiError::unprocessable(err.code(), err.to_string(), details)
}

fn map_interpreter_error(err: InterpreterError) -> ApiError {
    ApiError::service_unavailable(
        "llm_unavailable",
        err.to_string(),
        Some(serde_json::json!({
            "fallback_policy": "zero_fallback",
            "hint": "Check cloud LLM configuration (LLM_API_URL / LLM_API_KEY) or local LLM server status and retry.",
        })),
    )
}

fn map_chart_error(err: ChartError) -> ApiError {
    match err {
        ChartError::Time(te) => match &te {
            TimeError::AmbiguousLocalTime(details) => ApiError::unprocessable(
                "ambiguous_local_time",
                te.to_string(),
                serde_json::to_value(details).ok(),
            ),
            TimeError::NonExistentLocalTime(details) => ApiError::unprocessable(
                "non_existent_local_time",
                te.to_string(),
                serde_json::to_value(details).ok(),
            ),
            TimeError::InvalidTimezone { .. } => {
                ApiError::unprocessable("invalid_timezone", te.to_string(), None)
            }
            TimeError::DateOutOfRange { .. } => {
                ApiError::unprocessable("date_out_of_range", te.to_string(), None)
            }
            TimeError::TimestampConversion { .. } => {
                ApiError::unprocessable("timestamp_conversion_error", te.to_string(), None)
            }
        },
        ChartError::Ephemeris(ee) => match ee {
            EphemerisError::InvalidCoordinates { .. } => {
                ApiError::unprocessable("invalid_coordinates", ee.to_string(), None)
            }
            other => ApiError::internal("ephemeris_error", other.to_string()),
        },
        ChartError::TargetBeforeBirth { .. } => {
            ApiError::unprocessable("target_before_birth", err.to_string(), None)
        }
        ChartError::SolarReturnYearOutOfRange { .. } => {
            ApiError::unprocessable("solar_return_year_out_of_range", err.to_string(), None)
        }
        ChartError::SolarReturnConvergenceFailed { .. } => {
            ApiError::internal("solar_return_convergence_failed", err.to_string())
        }
    }
}
