// SPDX-License-Identifier: AGPL-3.0-or-later

//! Cloud-ready HTTP API server for Natalis (`natalis-server`).
//!
//! Performs fail-fast startup validation of Swiss Ephemeris `.se1` files and PostgreSQL
//! connectivity, runs embedded `sqlx` migrations idempotently, configures OpenAI-compatible
//! cloud LLM routing (e.g. OpenRouter Free/Pro models) or optional local `llama-server` mode,
//! and serves the deterministic math + offline GeoNames atlas endpoints with graceful shutdown.

use natalis::api::{ApiConfig, AppState, build_router};
use natalis::db::{connect_pool, run_migrations};
use natalis::ephemeris::EphemerisEngine;
use natalis::interpreter::{
    DEFAULT_FREE_MODEL, DEFAULT_OPENROUTER_API_URL, DEFAULT_PRO_MODEL, LlmConfig, LlmInterpreter,
    LlmProviderMode,
};
use natalis::saas::{
    AlertsConfig, AuthService, BillingConfig, GoogleOAuthConfig, TurnstileConfig,
    run_due_weekly_digest_batch,
};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("natalis=info,tower_http=info")),
        )
        .init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            error!("{msg}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let ephe_path = std::env::var("EPHE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("../ephe"));
    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| "DATABASE_URL environment variable is required".to_string())?;
    let llm_config = load_llm_config_from_env()?;
    let bind_raw = non_empty_env("BIND_ADDR")
        .or_else(|| non_empty_env("PORT").map(|p| format!("0.0.0.0:{p}")))
        .unwrap_or_else(|| "127.0.0.1:3000".to_string());
    let bind_addr: SocketAddr = bind_raw
        .parse()
        .map_err(|e| format!("invalid BIND_ADDR/PORT '{bind_raw}': {e}"))?;
    let cors_allowed_origin = std::env::var("CORS_ALLOWED_ORIGIN")
        .unwrap_or_else(|_| "http://localhost:5173".to_string());
    let frontend_dist = std::env::var("FRONTEND_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("../frontend/dist"));

    // 1. Fail-fast ephemeris verification (refuses startup if .se1 files are missing or corrupt).
    let ephemeris = Arc::new(
        EphemerisEngine::new(&ephe_path)
            .map_err(|e| format!("fatal ephemeris startup check failed: {e}"))?,
    );
    info!(ephe_dir = %ephe_path.display(), "verified Swiss Ephemeris DE441 .se1 files");

    // 2. Fail-fast PostgreSQL connection and idempotent migrations.
    let pool = connect_pool(&database_url)
        .await
        .map_err(|e| format!("fatal PostgreSQL connection failed: {e}"))?;
    run_migrations(&pool)
        .await
        .map_err(|e| format!("fatal database migration failed: {e}"))?;
    info!("connected to PostgreSQL and verified migrations");

    let http_client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("natalis-server/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("failed to construct HTTP client: {e}"))?;

    let api_key_configured = llm_config
        .api_key
        .as_deref()
        .is_some_and(|k| !k.trim().is_empty());
    let provider_mode = llm_config.provider_mode;
    let free_model = llm_config.free_model.clone();
    let pro_model = llm_config.pro_model.clone();
    let fallback_model = llm_config.fallback_model.clone();
    let disable_reasoning = llm_config.disable_reasoning;

    let interpreter = LlmInterpreter::from_config(llm_config, http_client);
    info!(
        provider_mode = provider_mode.as_str(),
        llm_api_url = interpreter.api_url(),
        free_model = %free_model,
        pro_model = %pro_model,
        fallback_model = ?fallback_model,
        disable_reasoning,
        max_concurrency = interpreter.queue_snapshot().max_concurrency,
        api_key_configured,
        "initialized LLM interpreter"
    );
    if provider_mode == LlmProviderMode::Cloud && !api_key_configured {
        warn!(
            "LLM_API_KEY is empty in cloud mode; chart math runs normally, \
             AI endpoints will return HTTP 503 until configured"
        );
    }

    let state = AppState {
        ephemeris: Arc::clone(&ephemeris),
        pool: pool.clone(),
        interpreter,
    };

    let serving_static = frontend_dist.join("index.html").is_file();
    if serving_static {
        info!(dir = %frontend_dist.display(), "serving production frontend SPA bundle");
    }

    let auth_required = parse_optional_bool_env("AUTH_REQUIRED", true)?;
    let cookie_secure = parse_optional_bool_env("COOKIE_SECURE", false)?;
    let auth = match non_empty_env("JWT_SECRET") {
        Some(secret) if secret.len() >= 32 => AuthService::new(secret.into_bytes(), cookie_secure)
            .map_err(|e| format!("invalid JWT_SECRET: {e}"))?,
        Some(_) => {
            return Err("JWT_SECRET must be at least 32 characters long".to_string());
        }
        None => {
            warn!(
                "JWT_SECRET is unset; generating ephemeral dev signing secret (sessions reset on restart)"
            );
            AuthService::ephemeral_random(cookie_secure)
        }
    };
    info!(
        auth_required,
        cookie_secure, "initialized SaaS auth service"
    );

    let billing = load_billing_config_from_env();
    info!(
        billing_provider = billing.effective_provider(),
        billing_checkout_configured = billing.is_checkout_configured(),
        billing_dodo_webhook_configured = billing.is_webhook_configured(),
        billing_gumroad_webhook_configured = billing.is_gumroad_webhook_configured(),
        "initialized dual-provider billing config (Dodo Payments + Gumroad)"
    );

    let alerts = load_alerts_config_from_env()?;
    info!(
        alerts_email_configured = alerts.is_email_configured(),
        alerts_cron_enabled = alerts.cron_enabled,
        "initialized weekly transit alerts config"
    );
    if alerts.cron_enabled && alerts.is_email_configured() {
        let cron_pool = pool.clone();
        let cron_ephe = Arc::clone(&ephemeris);
        let cron_http = reqwest::Client::new();
        let cron_cfg = alerts.clone();
        let cron_auth = auth.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(6 * 60 * 60));
            loop {
                interval.tick().await;
                let _ = run_due_weekly_digest_batch(
                    &cron_pool, &cron_ephe, &cron_http, &cron_cfg, &cron_auth,
                )
                .await;
            }
        });
    }

    let trust_proxy_headers = parse_optional_bool_env("TRUST_PROXY_HEADERS", false)?;
    let turnstile = load_turnstile_config_from_env();
    let google_oauth = load_google_oauth_config_from_env(&cors_allowed_origin);
    let email_verification_required =
        parse_optional_bool_env("EMAIL_VERIFICATION_REQUIRED", alerts.is_email_configured())?;
    let default_allow_password_signup = !google_oauth.is_enabled() || alerts.is_email_configured();
    let allow_password_signup =
        parse_optional_bool_env("ALLOW_PASSWORD_SIGNUP", default_allow_password_signup)?;
    let admin_emails = non_empty_env("ADMIN_EMAILS")
        .map(|raw| natalis::saas::parse_admin_emails(&raw))
        .unwrap_or_default();
    let robots_noindex = parse_optional_bool_env("ROBOTS_NOINDEX", false)?;
    info!(
        trust_proxy_headers,
        turnstile_enabled = turnstile.is_enabled(),
        google_oauth_enabled = google_oauth.is_enabled(),
        email_verification_required,
        allow_password_signup,
        admin_count = admin_emails.len(),
        robots_noindex,
        "initialized edge hardening & anti-abuse config"
    );

    let router = build_router(
        state,
        &ApiConfig {
            cors_allowed_origin,
            frontend_dist: serving_static.then_some(frontend_dist),
            auth_required,
            auth,
            billing,
            alerts,
            trust_proxy_headers,
            turnstile,
            google_oauth,
            email_verification_required,
            allow_password_signup,
            admin_emails,
            robots_noindex,
            ..Default::default()
        },
    );

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("failed to bind {bind_addr}: {e}"))?;
    info!(%bind_addr, "natalis-server listening");

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .map_err(|e| format!("HTTP server error: {e}"))?;

    info!("natalis-server shut down cleanly");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            error!("failed to install Ctrl+C handler: {err}");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(err) => {
                error!("failed to install SIGTERM handler: {err}");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }

    info!("shutdown signal received");
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn load_llm_config_from_env() -> Result<LlmConfig, String> {
    let provider_mode = match non_empty_env("LLM_PROVIDER") {
        Some(raw) => LlmProviderMode::from_env_str(&raw)?,
        None => LlmProviderMode::Cloud,
    };

    let legacy_model = non_empty_env("LLM_MODEL");
    let api_key = non_empty_env("LLM_API_KEY");
    let fallback_model = non_empty_env("LLM_MODEL_FALLBACK");
    let site_url = non_empty_env("LLM_SITE_URL");
    let app_name = non_empty_env("LLM_APP_NAME").or_else(|| Some("Natalis".to_string()));

    let (
        default_url,
        default_free,
        default_pro,
        default_concurrency,
        default_cache_prompt,
        default_disable_reasoning,
    ) = match provider_mode {
        LlmProviderMode::Cloud => (
            DEFAULT_OPENROUTER_API_URL,
            DEFAULT_FREE_MODEL,
            DEFAULT_PRO_MODEL,
            32_usize,
            false,
            true,
        ),
        LlmProviderMode::Local => (
            "http://127.0.0.1:8080/v1/chat/completions",
            "local-natalis",
            "local-natalis",
            1_usize,
            true,
            false,
        ),
    };

    let api_url = non_empty_env("LLM_API_URL").unwrap_or_else(|| default_url.to_string());
    let free_model = non_empty_env("LLM_MODEL_FREE")
        .or_else(|| legacy_model.clone())
        .unwrap_or_else(|| default_free.to_string());
    let pro_model = non_empty_env("LLM_MODEL_PRO")
        .or(legacy_model)
        .unwrap_or_else(|| default_pro.to_string());
    let max_concurrency = non_empty_env("LLM_MAX_CONCURRENCY")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(default_concurrency);
    let send_cache_prompt = parse_optional_bool_env("LLM_SEND_CACHE_PROMPT", default_cache_prompt)?;
    let disable_reasoning =
        parse_optional_bool_env("LLM_DISABLE_REASONING", default_disable_reasoning)?;

    Ok(LlmConfig {
        provider_mode,
        api_url,
        api_key,
        free_model,
        pro_model,
        fallback_model,
        max_concurrency,
        site_url,
        app_name,
        send_cache_prompt,
        disable_reasoning,
    })
}

fn load_billing_config_from_env() -> BillingConfig {
    let default_return_url = non_empty_env("LLM_SITE_URL")
        .or_else(|| non_empty_env("CORS_ALLOWED_ORIGIN"))
        .map(|origin| format!("{}/?billing=success", origin.trim_end_matches('/')));

    BillingConfig {
        active_provider: non_empty_env("BILLING_PROVIDER"),
        api_key: non_empty_env("DODO_PAYMENTS_API_KEY"),
        webhook_secret: non_empty_env("DODO_PAYMENTS_WEBHOOK_SECRET"),
        environment: non_empty_env("DODO_PAYMENTS_ENVIRONMENT"),
        api_base_url: non_empty_env("DODO_PAYMENTS_API_BASE_URL"),
        return_url: non_empty_env("DODO_PAYMENTS_RETURN_URL").or(default_return_url),
        pro_monthly_product_id: non_empty_env("DODO_PAYMENTS_PRODUCT_PRO_MONTHLY"),
        pro_yearly_product_id: non_empty_env("DODO_PAYMENTS_PRODUCT_PRO_YEARLY"),
        chart_pass_product_id: non_empty_env("DODO_PAYMENTS_PRODUCT_CHART_PASS"),
        gumroad_seller_id: non_empty_env("GUMROAD_SELLER_ID"),
        gumroad_webhook_token: non_empty_env("GUMROAD_WEBHOOK_TOKEN"),
        gumroad_pro_monthly_url: non_empty_env("GUMROAD_PRODUCT_PRO_MONTHLY_URL"),
        gumroad_pro_yearly_url: non_empty_env("GUMROAD_PRODUCT_PRO_YEARLY_URL"),
        gumroad_chart_pass_url: non_empty_env("GUMROAD_PRODUCT_CHART_PASS_URL"),
        gumroad_pro_monthly_id: non_empty_env("GUMROAD_PRODUCT_PRO_MONTHLY_ID"),
        gumroad_pro_yearly_id: non_empty_env("GUMROAD_PRODUCT_PRO_YEARLY_ID"),
        gumroad_chart_pass_id: non_empty_env("GUMROAD_PRODUCT_CHART_PASS_ID"),
    }
}

fn load_turnstile_config_from_env() -> TurnstileConfig {
    let default_cfg = TurnstileConfig::default();
    TurnstileConfig {
        site_key: non_empty_env("TURNSTILE_SITE_KEY"),
        secret_key: non_empty_env("TURNSTILE_SECRET_KEY"),
        verify_url: non_empty_env("TURNSTILE_VERIFY_URL").unwrap_or(default_cfg.verify_url),
    }
}

fn load_google_oauth_config_from_env(cors_allowed_origin: &str) -> GoogleOAuthConfig {
    let default_cfg = GoogleOAuthConfig::default();
    let default_redirect = non_empty_env("LLM_SITE_URL")
        .unwrap_or_else(|| cors_allowed_origin.to_string())
        .trim_end_matches('/')
        .to_string();
    let redirect_uri = non_empty_env("GOOGLE_OAUTH_REDIRECT_URI")
        .or_else(|| Some(format!("{default_redirect}/api/v1/auth/google/callback")));

    GoogleOAuthConfig {
        client_id: non_empty_env("GOOGLE_OAUTH_CLIENT_ID"),
        client_secret: non_empty_env("GOOGLE_OAUTH_CLIENT_SECRET"),
        redirect_uri,
        auth_url: non_empty_env("GOOGLE_OAUTH_AUTH_URL").unwrap_or(default_cfg.auth_url),
        token_url: non_empty_env("GOOGLE_OAUTH_TOKEN_URL").unwrap_or(default_cfg.token_url),
        userinfo_url: non_empty_env("GOOGLE_OAUTH_USERINFO_URL")
            .unwrap_or(default_cfg.userinfo_url),
    }
}

fn load_alerts_config_from_env() -> Result<AlertsConfig, String> {
    let default_cfg = AlertsConfig::default();
    Ok(AlertsConfig {
        resend_api_key: non_empty_env("RESEND_API_KEY"),
        resend_api_url: non_empty_env("RESEND_API_URL").unwrap_or(default_cfg.resend_api_url),
        email_from: non_empty_env("EMAIL_FROM").unwrap_or(default_cfg.email_from),
        app_url: non_empty_env("LLM_SITE_URL").unwrap_or(default_cfg.app_url),
        cron_enabled: parse_optional_bool_env("TRANSIT_ALERTS_CRON_ENABLED", false)?,
    })
}

fn parse_optional_bool_env(name: &str, default_val: bool) -> Result<bool, String> {
    match non_empty_env(name) {
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            other => Err(format!(
                "invalid {name} '{other}': expected 'true' or 'false'"
            )),
        },
        None => Ok(default_val),
    }
}
