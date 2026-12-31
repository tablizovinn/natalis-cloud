// SPDX-License-Identifier: AGPL-3.0-or-later

//! SaaS account authentication, PostgreSQL cloud chart vault, reading cache,
//! Free/Pro/Chart-Pass quota enforcement (Phase 2A), and Dodo Payments billing (Phase 3).

pub mod alerts;
pub mod analytics;
pub mod auth;
pub mod billing;
pub mod oauth;
pub mod store;
pub mod turnstile;

pub use analytics::{is_allowed_client_event, parse_admin_emails, record_daily_event};

pub use alerts::{
    AlertError, AlertsConfig, DueAlertTarget, RenderedDigest, TransitAlertPref,
    WeeklyPeakTransitHit, build_unsubscribe_url, disable_alert_pref, get_alert_pref,
    mark_alert_sent, parse_saved_birth_input, render_weekly_digest_email,
    run_due_weekly_digest_batch, scan_weekly_peak_transits, send_resend_email,
    send_verification_code_email, upsert_alert_pref,
};

pub use auth::{
    AuthError, AuthService, OAUTH_STATE_COOKIE_NAME, OAUTH_STATE_TTL_SECONDS, SESSION_COOKIE_NAME,
    SessionClaims, canonicalize_email, extract_cookie_value, generate_verification_code,
    hash_verification_code, is_disposable_email_domain,
};
pub use billing::{
    BillingConfig, BillingError, BillingPlanInfo, CHART_PASS_ASK_CREDITS,
    CHART_PASS_REPORT_CREDITS, DEFAULT_DODO_LIVE_API_URL, DEFAULT_DODO_TEST_API_URL,
    DEFAULT_GUMROAD_PORTAL_URL, SubscriptionSummary, WEBHOOK_TIMESTAMP_TOLERANCE_SECS,
    WebhookOutcome, build_gumroad_checkout_url, build_plans_catalog, create_dodo_checkout_session,
    create_dodo_portal_session, get_latest_subscription, get_latest_subscription_customer_id,
    process_dodo_webhook, process_gumroad_webhook, verify_dodo_signature, verify_gumroad_token,
};
pub use oauth::{
    DEFAULT_GOOGLE_AUTH_URL, DEFAULT_GOOGLE_TOKEN_URL, DEFAULT_GOOGLE_USERINFO_URL,
    GoogleOAuthConfig, GoogleOAuthError, GoogleUserProfile, build_google_authorize_url,
    exchange_google_code_for_profile,
};
pub use store::{
    AiAccessDecision, CachedReading, CachedSection, FREE_MAX_VAULT_CHARTS, FREE_MONTHLY_ASKS,
    FREE_MONTHLY_PREVIEWS, PRO_MONTHLY_ASKS, PRO_MONTHLY_REPORTS, PublicUser, SaasError,
    SavedChartRecord, TierLimits, UsageSnapshot, UserRecord, VERIFICATION_CODE_TTL_SECONDS,
    VERIFICATION_MAX_ATTEMPTS, VERIFICATION_RESEND_COOLDOWN_SECONDS, VerifyCodeOutcome,
    authorize_ai_ask, authorize_ai_reading, compute_reading_cache_key, count_saved_charts,
    create_saved_chart, create_user, current_period_ym, delete_saved_chart, delete_user,
    find_user_by_email, find_user_by_id, get_cached_reading, get_or_create_usage,
    list_saved_charts, record_ask_usage, record_reading_usage, save_cached_reading,
    store_verification_code, upsert_google_user, verification_resend_cooldown_remaining,
    verify_user_email_code,
};
pub use turnstile::{
    DEFAULT_TURNSTILE_VERIFY_URL, TurnstileConfig, TurnstileError, verify_turnstile_token,
};
