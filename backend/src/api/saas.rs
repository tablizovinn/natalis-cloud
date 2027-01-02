// SPDX-License-Identifier: AGPL-3.0-or-later

//! HTTP handlers & SSE caching helpers for Phase 2A SaaS endpoints:
//! - `POST   /api/v1/auth/register`
//! - `POST   /api/v1/auth/login`
//! - `POST   /api/v1/auth/logout`
//! - `GET    /api/v1/auth/me`
//! - `GET    /api/v1/vault/charts`
//! - `POST   /api/v1/vault/charts`
//! - `DELETE /api/v1/vault/charts/{id}`

use crate::api::telemetry::ApiTelemetry;
use crate::api::{ApiError, AppState, extract_client_ip};
use crate::interpreter::AiTier;
use crate::interpreter::prompts::{ReadingStyle, SectionPrompt};
use crate::saas::alerts::{AlertsConfig, send_verification_code_email};
use crate::saas::analytics::record_daily_event;
use crate::saas::auth::{
    AuthError, AuthService, OAUTH_STATE_COOKIE_NAME, canonicalize_email, extract_cookie_value,
    extract_token_from_headers, generate_verification_code, hash_password, hash_verification_code,
    is_disposable_email_domain, normalize_email, validate_password, verify_password,
};
use crate::saas::billing::{SubscriptionSummary, get_latest_subscription};
use crate::saas::oauth::{
    GoogleOAuthConfig, GoogleOAuthError, build_google_authorize_url,
    exchange_google_code_for_profile,
};
use crate::saas::store::{
    CachedReading, CachedSection, PublicUser, SaasError, SavedChartRecord, TierLimits,
    UsageSnapshot, UserRecord, VERIFICATION_CODE_TTL_SECONDS, VERIFICATION_RESEND_COOLDOWN_SECONDS,
    VerifyCodeOutcome, authorize_ai_ask, authorize_ai_reading, compute_reading_cache_key,
    create_saved_chart, create_user, current_period_ym, delete_saved_chart, delete_user,
    find_user_by_email, find_user_by_id, get_cached_reading, get_or_create_usage,
    list_saved_charts, record_ask_usage, record_reading_usage, save_cached_reading,
    store_verification_code, upsert_google_user, verification_resend_cooldown_remaining,
    verify_user_email_code,
};
use crate::saas::turnstile::{TurnstileConfig, TurnstileError, verify_turnstile_token};
use axum::Json;
use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tracing::{info, warn};
use uuid::Uuid;

/// Runtime auth & enforcement settings injected via Axum `Extension`.
#[derive(Debug, Clone)]
pub struct AuthRuntime {
    pub auth_required: bool,
    pub auth: AuthService,
    pub turnstile: TurnstileConfig,
    pub google_oauth: GoogleOAuthConfig,
    pub email_verification_required: bool,
    pub allow_password_signup: bool,
    pub admin_emails: Vec<String>,
    pub robots_noindex: bool,
    pub alerts: AlertsConfig,
    pub trust_proxy_headers: bool,
    pub http: reqwest::Client,
}

impl AuthRuntime {
    #[must_use]
    pub fn is_admin_user(&self, user: &UserRecord) -> bool {
        user.email_verified
            && self
                .admin_emails
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(&user.email))
    }
}

#[derive(Debug, Serialize)]
pub struct AuthConfigResponse {
    pub turnstile_enabled: bool,
    pub turnstile_site_key: Option<String>,
    pub google_oauth_enabled: bool,
    pub email_verification_required: bool,
    pub allow_password_signup: bool,
}

#[derive(Debug, Deserialize)]
pub struct VerifyEmailRequest {
    pub code: String,
}

#[derive(Debug, Deserialize)]
pub struct GoogleCallbackQuery {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub turnstile_token: Option<String>,
    #[serde(default)]
    pub accept_terms: bool,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub user: PublicUser,
    pub token: String,
    pub usage: UsageSnapshot,
    pub limits: TierLimits,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub user: PublicUser,
    pub usage: UsageSnapshot,
    pub limits: TierLimits,
    pub vault_count: i64,
    pub subscription: Option<SubscriptionSummary>,
    pub is_admin: bool,
}

#[derive(Debug, Deserialize)]
pub struct SaveChartRequest {
    pub label: String,
    pub birth_input: Value,
}

#[derive(Debug, Serialize)]
pub struct VaultListResponse {
    pub charts: Vec<SavedChartRecord>,
    pub count: usize,
    pub max_charts: Option<i64>,
}

/// Resolve an optional authenticated user from `Authorization: Bearer` or session cookie.
pub async fn resolve_optional_user(
    state: &AppState,
    auth_rt: &AuthRuntime,
    headers: &HeaderMap,
) -> Result<Option<UserRecord>, ApiError> {
    let Some(token) = extract_token_from_headers(headers) else {
        return Ok(None);
    };
    let claims = auth_rt.auth.verify_token(&token).map_err(|_| {
        ApiError::unauthorized("invalid_session", "Session token is invalid or expired.")
    })?;
    let user = find_user_by_id(&state.pool, claims.sub)
        .await
        .map_err(map_saas_error)?;
    Ok(user)
}

/// Require a valid authenticated user session (`401` if missing or invalid).
pub async fn require_user(
    state: &AppState,
    auth_rt: &AuthRuntime,
    headers: &HeaderMap,
) -> Result<UserRecord, ApiError> {
    match resolve_optional_user(state, auth_rt, headers).await? {
        Some(u) => Ok(u),
        None => Err(ApiError::unauthorized(
            "auth_required",
            "Sign in or create a free account to use AI readings and cloud saving.",
        )),
    }
}

pub async fn auth_config_handler(
    Extension(auth_rt): Extension<AuthRuntime>,
) -> Json<AuthConfigResponse> {
    Json(AuthConfigResponse {
        turnstile_enabled: auth_rt.turnstile.is_enabled(),
        turnstile_site_key: auth_rt.turnstile.public_site_key(),
        google_oauth_enabled: auth_rt.google_oauth.is_enabled(),
        email_verification_required: auth_rt.email_verification_required,
        allow_password_signup: auth_rt.allow_password_signup,
    })
}

pub async fn register_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(telemetry): Extension<Arc<ApiTelemetry>>,
    headers: HeaderMap,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    Json(payload): Json<RegisterRequest>,
) -> Result<Response, ApiError> {
    if !auth_rt.allow_password_signup {
        return Err(ApiError::forbidden(
            "password_signup_disabled",
            "Email/password signups are currently disabled. Use Continue with Google to create a verified free account.",
        ));
    }

    let peer_ip = connect_info.map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |Extension(ci)| ci.0.ip());
    let client_ip = extract_client_ip(&headers, peer_ip, auth_rt.trust_proxy_headers);

    verify_turnstile_token(
        &auth_rt.http,
        &auth_rt.turnstile,
        payload.turnstile_token.as_deref(),
        Some(client_ip),
    )
    .await
    .map_err(map_turnstile_error)?;

    let email = normalize_email(&payload.email).map_err(map_auth_error)?;
    validate_password(&payload.password).map_err(map_auth_error)?;
    if !payload.accept_terms {
        return Err(ApiError::unprocessable(
            "terms_required",
            "You must confirm you are at least 18 years old and agree to the Terms of Service, Privacy Policy, and Disclaimer.",
            None,
        ));
    }

    if is_disposable_email_domain(&email) {
        return Err(ApiError::unprocessable(
            "disposable_email_not_allowed",
            "Disposable or temporary email addresses are not allowed. Please use a permanent email or Continue with Google.",
            None,
        ));
    }

    let canonical = canonicalize_email(&email);
    let email_hmac = auth_rt.auth.hmac_canonical_email(&canonical);
    let email_verified = !auth_rt.email_verification_required;

    let password_hash = hash_password(&payload.password).map_err(map_auth_error)?;
    let user = create_user(
        &state.pool,
        &email,
        &canonical,
        &password_hash,
        &payload.display_name,
        email_verified,
        &email_hmac,
    )
    .await
    .map_err(map_saas_error)?;
    record_daily_event(&state.pool, "auth:signup_email").await;

    if !user.email_verified {
        let code = generate_verification_code();
        let code_hash = hash_verification_code(user.id, &code);
        if let Err(err) = store_verification_code(
            &state.pool,
            user.id,
            &code_hash,
            VERIFICATION_CODE_TTL_SECONDS,
        )
        .await
        {
            warn!("failed to store email verification code: {err}");
        } else {
            match send_verification_code_email(
                &auth_rt.http,
                &auth_rt.alerts,
                &user.email,
                &user.display_name,
                &code,
            )
            .await
            {
                Ok(true) => telemetry.record_email(true, None),
                Ok(false) => {}
                Err(err) => {
                    let msg = err.to_string();
                    telemetry.record_email(false, Some(&msg));
                    warn!("failed to deliver email verification code: {msg}");
                }
            }
        }
    }

    let token = auth_rt
        .auth
        .issue_token(user.id, &user.email)
        .map_err(map_auth_error)?;
    let period = current_period_ym();
    let usage = get_or_create_usage(&state.pool, user.id, &period)
        .await
        .map_err(map_saas_error)?;
    let limits = TierLimits::for_tier(&user.tier);

    let mut resp = (
        StatusCode::CREATED,
        Json(AuthResponse {
            user: user.to_public(),
            token: token.clone(),
            usage,
            limits,
        }),
    )
        .into_response();

    if let Ok(cookie) = HeaderValue::from_str(&auth_rt.auth.build_session_cookie(&token)) {
        resp.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(resp)
}

pub async fn login_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Json(payload): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let email = normalize_email(&payload.email).map_err(map_auth_error)?;
    let Some(user) = find_user_by_email(&state.pool, &email)
        .await
        .map_err(map_saas_error)?
    else {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid email or password.",
        ));
    };

    let Some(ref hash) = user.password_hash else {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "This account uses passwordless sign-in.",
        ));
    };

    if !verify_password(&payload.password, hash) {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid email or password.",
        ));
    }

    let token = auth_rt
        .auth
        .issue_token(user.id, &user.email)
        .map_err(map_auth_error)?;
    let period = current_period_ym();
    let usage = get_or_create_usage(&state.pool, user.id, &period)
        .await
        .map_err(map_saas_error)?;
    let limits = TierLimits::for_tier(&user.tier);

    let mut resp = (
        StatusCode::OK,
        Json(AuthResponse {
            user: user.to_public(),
            token: token.clone(),
            usage,
            limits,
        }),
    )
        .into_response();

    if let Ok(cookie) = HeaderValue::from_str(&auth_rt.auth.build_session_cookie(&token)) {
        resp.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(resp)
}

pub async fn logout_handler(Extension(auth_rt): Extension<AuthRuntime>) -> Response {
    let mut resp = (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response();
    if let Ok(cookie) = HeaderValue::from_str(&auth_rt.auth.build_clear_cookie()) {
        resp.headers_mut().append(header::SET_COOKIE, cookie);
    }
    resp
}

pub async fn delete_account_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    let canonical = canonicalize_email(&user.email);
    let email_hmac = auth_rt.auth.hmac_canonical_email(&canonical);
    delete_user(&state.pool, user.id, &email_hmac)
        .await
        .map_err(map_saas_error)?;

    let mut resp = (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "deleted": true })),
    )
        .into_response();
    if let Ok(cookie) = HeaderValue::from_str(&auth_rt.auth.build_clear_cookie()) {
        resp.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(resp)
}

pub async fn verify_email_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<VerifyEmailRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    if user.email_verified {
        return Ok(Json(serde_json::json!({
            "ok": true,
            "email_verified": true,
        })));
    }

    let code = payload.code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(ApiError::unprocessable(
            "invalid_verification_code",
            "Enter the 6-digit verification code from your email.",
            None,
        ));
    }

    let code_hash = hash_verification_code(user.id, code);
    match verify_user_email_code(&state.pool, user.id, &code_hash)
        .await
        .map_err(map_saas_error)?
    {
        VerifyCodeOutcome::Verified => Ok(Json(serde_json::json!({
            "ok": true,
            "email_verified": true,
        }))),
        VerifyCodeOutcome::InvalidCode { attempts_left } => Err(ApiError::unprocessable(
            "invalid_verification_code",
            format!("Incorrect verification code. {attempts_left} attempt(s) remaining."),
            Some(serde_json::json!({ "attempts_left": attempts_left })),
        )),
        VerifyCodeOutcome::Expired | VerifyCodeOutcome::NotFound => Err(ApiError::unprocessable(
            "verification_code_expired",
            "Your verification code has expired. Click Resend Code to get a new one.",
            None,
        )),
        VerifyCodeOutcome::TooManyAttempts => Err(ApiError {
            status: StatusCode::TOO_MANY_REQUESTS,
            body: crate::api::ApiErrorBody {
                code: "verification_too_many_attempts".to_string(),
                message: "Too many incorrect attempts. Click Resend Code for a fresh code."
                    .to_string(),
                details: None,
            },
        }),
    }
}

pub async fn resend_verification_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    Extension(telemetry): Extension<Arc<ApiTelemetry>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    if user.email_verified {
        return Ok(Json(serde_json::json!({
            "ok": true,
            "already_verified": true,
            "sent": false,
        })));
    }

    let remaining = verification_resend_cooldown_remaining(
        &state.pool,
        user.id,
        VERIFICATION_RESEND_COOLDOWN_SECONDS,
    )
    .await
    .map_err(map_saas_error)?;
    if remaining > 0 {
        return Err(ApiError {
            status: StatusCode::TOO_MANY_REQUESTS,
            body: crate::api::ApiErrorBody {
                code: "resend_cooldown".to_string(),
                message: format!("Please wait {remaining}s before requesting another code."),
                details: Some(serde_json::json!({ "retry_after": remaining })),
            },
        });
    }

    let code = generate_verification_code();
    let code_hash = hash_verification_code(user.id, &code);
    store_verification_code(
        &state.pool,
        user.id,
        &code_hash,
        VERIFICATION_CODE_TTL_SECONDS,
    )
    .await
    .map_err(map_saas_error)?;

    let sent = send_verification_code_email(
        &auth_rt.http,
        &auth_rt.alerts,
        &user.email,
        &user.display_name,
        &code,
    )
    .await
    .map_err(|e| {
        let msg = e.to_string();
        telemetry.record_email(false, Some(&msg));
        warn!("failed to resend verification code: {msg}");
        ApiError::internal(
            "email_delivery_failed",
            "Unable to send verification email right now. Please try again shortly.",
        )
    })?;
    if sent {
        telemetry.record_email(true, None);
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "sent": sent,
    })))
}

pub async fn google_oauth_start_handler(
    Extension(auth_rt): Extension<AuthRuntime>,
) -> Result<Response, ApiError> {
    if !auth_rt.google_oauth.is_enabled() {
        return Err(ApiError::service_unavailable(
            "google_oauth_not_configured",
            "Google Sign-In is not configured on this server.",
            None,
        ));
    }

    let state = auth_rt.auth.issue_oauth_state().map_err(map_auth_error)?;
    let url = build_google_authorize_url(&auth_rt.google_oauth, &state).map_err(|e| match e {
        GoogleOAuthError::NotConfigured => ApiError::service_unavailable(
            "google_oauth_not_configured",
            "Google Sign-In is not configured on this server.",
            None,
        ),
        other => ApiError::bad_gateway("google_oauth_error", other.to_string()),
    })?;

    let mut resp = Redirect::temporary(&url).into_response();
    if let Ok(cookie) = HeaderValue::from_str(&auth_rt.auth.build_oauth_state_cookie(&state)) {
        resp.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(resp)
}

pub async fn google_oauth_callback_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Query(query): Query<GoogleCallbackQuery>,
) -> Response {
    let clear_state = auth_rt.auth.build_clear_oauth_state_cookie();
    let redirect_with_clear = |target: &str| {
        let mut resp = Redirect::temporary(target).into_response();
        if let Ok(cookie) = HeaderValue::from_str(&clear_state) {
            resp.headers_mut().append(header::SET_COOKIE, cookie);
        }
        resp
    };

    if query.error.is_some() {
        return redirect_with_clear("/?auth_error=google_auth_cancelled");
    }

    let Some(code) = query
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return redirect_with_clear("/?auth_error=google_auth_cancelled");
    };
    let Some(callback_state) = query
        .state
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return redirect_with_clear("/?auth_error=google_state_invalid");
    };
    let Some(cookie_state) = extract_cookie_value(&headers, OAUTH_STATE_COOKIE_NAME) else {
        return redirect_with_clear("/?auth_error=google_state_invalid");
    };
    if cookie_state != callback_state || auth_rt.auth.verify_oauth_state(callback_state).is_err() {
        return redirect_with_clear("/?auth_error=google_state_invalid");
    }

    let profile =
        match exchange_google_code_for_profile(&auth_rt.http, &auth_rt.google_oauth, code).await {
            Ok(p) => p,
            Err(err) => {
                warn!(error = %err, "Google OAuth code exchange failed");
                return redirect_with_clear("/?auth_error=google_oauth_failed");
            }
        };

    let Ok(email) = normalize_email(&profile.email) else {
        return redirect_with_clear("/?auth_error=google_oauth_failed");
    };
    if is_disposable_email_domain(&email) {
        return redirect_with_clear("/?auth_error=disposable_email_not_allowed");
    }

    let canonical = canonicalize_email(&email);
    let email_hmac = auth_rt.auth.hmac_canonical_email(&canonical);
    let user = match upsert_google_user(
        &state.pool,
        &profile.sub,
        &email,
        &canonical,
        &profile.name,
        &email_hmac,
    )
    .await
    {
        Ok(u) => u,
        Err(err) => {
            warn!(error = %err, "failed to upsert Google OAuth user");
            return redirect_with_clear("/?auth_error=google_oauth_failed");
        }
    };
    record_daily_event(&state.pool, "auth:login_google").await;

    let Ok(token) = auth_rt.auth.issue_token(user.id, &user.email) else {
        return redirect_with_clear("/?auth_error=google_oauth_failed");
    };

    let mut resp = redirect_with_clear("/?auth=google_ok");
    if let Ok(session_cookie) = HeaderValue::from_str(&auth_rt.auth.build_session_cookie(&token)) {
        resp.headers_mut()
            .append(header::SET_COOKIE, session_cookie);
    }
    resp
}

pub async fn me_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
) -> Result<Json<MeResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    let period = current_period_ym();
    let usage = get_or_create_usage(&state.pool, user.id, &period)
        .await
        .map_err(map_saas_error)?;
    let vault_count = crate::saas::store::count_saved_charts(&state.pool, user.id)
        .await
        .map_err(map_saas_error)?;
    let subscription = get_latest_subscription(&state.pool, user.id)
        .await
        .map_err(map_saas_error)?;
    let limits = TierLimits::for_tier(&user.tier);

    let is_admin = auth_rt.is_admin_user(&user);
    Ok(Json(MeResponse {
        user: user.to_public(),
        usage,
        limits,
        vault_count,
        subscription,
        is_admin,
    }))
}

pub async fn list_vault_charts_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
) -> Result<Json<VaultListResponse>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    let charts = list_saved_charts(&state.pool, user.id)
        .await
        .map_err(map_saas_error)?;
    let count = charts.len();
    let max_charts = TierLimits::for_tier(&user.tier).max_vault_charts;
    Ok(Json(VaultListResponse {
        charts,
        count,
        max_charts,
    }))
}

pub async fn create_vault_chart_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Json(payload): Json<SaveChartRequest>,
) -> Result<(StatusCode, Json<SavedChartRecord>), ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    let label = payload.label.trim();
    if label.is_empty() || label.chars().count() > 120 {
        return Err(ApiError::unprocessable(
            "invalid_label",
            "Chart label must be between 1 and 120 characters.",
            None,
        ));
    }
    if !payload.birth_input.is_object() {
        return Err(ApiError::unprocessable(
            "invalid_birth_input",
            "birth_input must be a JSON object.",
            None,
        ));
    }

    let record = create_saved_chart(&state.pool, &user, label, &payload.birth_input)
        .await
        .map_err(map_saas_error)?;
    Ok((StatusCode::CREATED, Json(record)))
}

pub async fn delete_vault_chart_handler(
    State(state): State<AppState>,
    Extension(auth_rt): Extension<AuthRuntime>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user = require_user(&state, &auth_rt, &headers).await?;
    delete_saved_chart(&state.pool, user.id, id)
        .await
        .map_err(map_saas_error)?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": id })))
}

/// Authorize, check PostgreSQL `reading_cache`, route to the correct `AiTier` model,
/// record usage ONLY on cache miss after upstream opens cleanly, and cache completed sections.
#[allow(clippy::too_many_arguments)]
pub async fn serve_reading_with_saas(
    state: &AppState,
    auth_rt: &AuthRuntime,
    headers: &HeaderMap,
    engine: &'static str,
    style: ReadingStyle,
    section_index: Option<u8>,
    cache_payload: &Value,
    prompts: Vec<SectionPrompt>,
) -> Result<Response, ApiError> {
    let maybe_user = if auth_rt.auth_required {
        Some(require_user(state, auth_rt, headers).await?)
    } else {
        resolve_optional_user(state, auth_rt, headers).await?
    };

    let Some(user) = maybe_user else {
        // Legacy unauthenticated local/test mode (`auth_required == false`).
        let stream = state
            .interpreter
            .start_prompts_stream_for_tier(prompts, AiTier::Pro, None)
            .await
            .map_err(crate::api::map_interpreter_error)?;
        return Ok(sse_response(stream));
    };

    if auth_rt.email_verification_required && !user.email_verified {
        return Err(ApiError::forbidden(
            "email_not_verified",
            "Please verify your email with the 6-digit code we sent you to unlock AI readings and Q&A.",
        ));
    }

    let period = current_period_ym();
    let is_free_digest_preview =
        engine == "natal" && style == ReadingStyle::Digest && section_index == Some(1);

    // Determine entitlement tier for cache lookup BEFORE touching quotas.
    let cache_lookup_tier = if user.is_pro() {
        Some(AiTier::Pro)
    } else if is_free_digest_preview {
        Some(AiTier::Free)
    } else if user.report_credits > 0 {
        Some(AiTier::Pro)
    } else {
        return Err(map_saas_error(SaasError::ProRequired(format!(
            "Full Deep Dive and {engine} AI readings require Natalis Pro or a Chart Pass credit."
        ))));
    };

    if let Some(lookup_tier) = cache_lookup_tier {
        let model = state.interpreter.model_for_tier(lookup_tier);
        let cache_key = compute_reading_cache_key(engine, model, cache_payload);
        if let Ok(Some(cached)) = get_cached_reading(&state.pool, &cache_key).await {
            info!(
                engine,
                model, "serving reading from PostgreSQL reading_cache ($0 LLM cost)"
            );
            return Ok(sse_response(replay_cached_reading_sse(cached)));
        }
    }

    // Cache miss: enforce quota / credit check without mutating yet.
    let decision = authorize_ai_reading(&state.pool, &user, &period, engine, style, section_index)
        .await
        .map_err(map_saas_error)?;
    let chosen_model = state
        .interpreter
        .model_for_tier(decision.tier_to_route)
        .to_string();
    let cache_key = compute_reading_cache_key(engine, &chosen_model, cache_payload);

    let (cache_tx, cache_rx) = tokio::sync::oneshot::channel();
    let stream = state
        .interpreter
        .start_prompts_stream_for_tier(prompts, decision.tier_to_route, Some(cache_tx))
        .await
        .map_err(crate::api::map_interpreter_error)?;

    // Upstream opened cleanly: now record usage / decrement credit.
    if let Err(err) = record_reading_usage(&state.pool, user.id, &period, decision).await {
        warn!("failed to record reading usage: {err}");
    }
    let analytics_key = if decision.tier_to_route == AiTier::Pro {
        "ai:reading_pro"
    } else {
        "ai:reading_free"
    };
    record_daily_event(&state.pool, analytics_key).await;

    let pool_clone = state.pool.clone();
    let model_clone = chosen_model;
    tokio::spawn(async move {
        if let Ok(sections) = cache_rx.await
            && !sections.is_empty()
        {
            let cached_sections: Vec<CachedSection> = sections
                .into_iter()
                .map(|s| CachedSection {
                    index: s.index,
                    id: s.id,
                    title: s.title,
                    text: s.text,
                })
                .collect();
            if let Err(err) = save_cached_reading(
                &pool_clone,
                &cache_key,
                engine,
                &model_clone,
                &cached_sections,
            )
            .await
            {
                warn!("failed to save reading_cache entry: {err}");
            }
        }
    });

    Ok(sse_response(stream))
}

/// Authorize and route `POST /api/ai/ask` with Free/Pro quota enforcement.
pub async fn authorize_and_route_ask(
    state: &AppState,
    auth_rt: &AuthRuntime,
    headers: &HeaderMap,
) -> Result<
    (
        AiTier,
        Option<(Uuid, String, crate::saas::AiAccessDecision)>,
    ),
    ApiError,
> {
    let maybe_user = if auth_rt.auth_required {
        Some(require_user(state, auth_rt, headers).await?)
    } else {
        resolve_optional_user(state, auth_rt, headers).await?
    };

    let Some(user) = maybe_user else {
        return Ok((AiTier::Pro, None));
    };

    if auth_rt.email_verification_required && !user.email_verified {
        return Err(ApiError::forbidden(
            "email_not_verified",
            "Please verify your email with the 6-digit code we sent you to unlock AI readings and Q&A.",
        ));
    }

    let period = current_period_ym();
    let decision = authorize_ai_ask(&state.pool, &user, &period)
        .await
        .map_err(map_saas_error)?;
    Ok((decision.tier_to_route, Some((user.id, period, decision))))
}

/// Record ask usage after upstream Q&A stream opens cleanly.
pub async fn commit_ask_usage(
    state: &AppState,
    pending: Option<(Uuid, String, crate::saas::AiAccessDecision)>,
) {
    if let Some((user_id, period, decision)) = pending {
        if let Err(err) = record_ask_usage(&state.pool, user_id, &period, decision).await {
            warn!("failed to record ask usage: {err}");
        }
        record_daily_event(&state.pool, "ai:ask").await;
    }
}

fn replay_cached_reading_sse(reading: CachedReading) -> ReceiverStream<Result<Event, Infallible>> {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(32);
    tokio::spawn(async move {
        let meta = serde_json::json!({
            "cached": true,
            "sections": reading.sections.iter().map(|s| serde_json::json!({
                "index": s.index,
                "id": s.id,
                "title": s.title,
            })).collect::<Vec<_>>(),
        });
        let _ = send_sse(&tx, "meta", &meta).await;
        let _ = send_sse(
            &tx,
            "queue",
            &serde_json::json!({
                "status": "started",
                "position": 0,
                "ahead": 0,
                "max_concurrency": 1,
            }),
        )
        .await;

        let mut total_chunks = 0_u64;
        let mut completed = 0_u8;
        for sec in reading.sections {
            let _ = send_sse(
                &tx,
                "section_start",
                &serde_json::json!({
                    "index": sec.index,
                    "id": sec.id,
                    "title": sec.title,
                }),
            )
            .await;
            let _ = send_sse(
                &tx,
                "token",
                &serde_json::json!({
                    "section": sec.id,
                    "text": sec.text,
                }),
            )
            .await;
            total_chunks += 1;
            completed += 1;
            let _ = send_sse(
                &tx,
                "section_done",
                &serde_json::json!({
                    "index": sec.index,
                    "id": sec.id,
                    "chunks_emitted": 1,
                }),
            )
            .await;
        }
        let _ = send_sse(
            &tx,
            "done",
            &serde_json::json!({
                "cached": true,
                "sections_completed": completed,
                "total_chunks_emitted": total_chunks,
            }),
        )
        .await;
    });
    ReceiverStream::new(rx)
}

async fn send_sse(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    event_name: &str,
    payload: &Value,
) -> Result<(), ()> {
    let data = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    tx.send(Ok(Event::default().event(event_name).data(data)))
        .await
        .map_err(|_| ())
}

fn sse_response(stream: ReceiverStream<Result<Event, Infallible>>) -> Response {
    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response()
}

fn map_turnstile_error(err: TurnstileError) -> ApiError {
    match err {
        TurnstileError::MissingToken => ApiError::forbidden(
            "captcha_failed",
            "Please complete the human verification check.",
        ),
        TurnstileError::Rejected(_) => ApiError::forbidden(
            "captcha_failed",
            "Human verification failed. Please retry the check.",
        ),
        TurnstileError::Upstream(detail) => {
            warn!(error = %detail, "Turnstile verification service error");
            ApiError::forbidden(
                "captcha_failed",
                "Human verification service could not be reached. Please try again.",
            )
        }
    }
}

fn map_auth_error(err: AuthError) -> ApiError {
    match err {
        AuthError::InvalidEmail => ApiError::unprocessable("invalid_email", err.to_string(), None),
        AuthError::InvalidPassword => {
            ApiError::unprocessable("invalid_password", err.to_string(), None)
        }
        AuthError::InvalidToken => ApiError::unauthorized("invalid_session", err.to_string()),
        AuthError::HashFailed | AuthError::SigningFailed => {
            ApiError::internal("auth_internal_error", err.to_string())
        }
    }
}

fn map_saas_error(err: SaasError) -> ApiError {
    match err {
        SaasError::EmailAlreadyExists => ApiError::conflict("email_exists", err.to_string()),
        SaasError::ProRequired(msg) => ApiError::forbidden("pro_required", msg),
        SaasError::QuotaExceeded(msg) => ApiError::payment_required("quota_exceeded", msg),
        SaasError::VaultLimitReached => ApiError::forbidden("vault_limit_reached", err.to_string()),
        SaasError::ChartNotFound => ApiError::not_found("chart_not_found", err.to_string()),
        SaasError::Database(e) => {
            ApiError::internal("database_error", format!("Database error: {e}"))
        }
    }
}
