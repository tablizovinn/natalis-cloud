// SPDX-License-Identifier: AGPL-3.0-or-later

//! SaaS account authentication, PostgreSQL cloud chart vault, reading cache,
//! Free/Pro/Chart-Pass quota enforcement (Phase 2A), and Creem billing (Phase 3).

pub mod alerts;
pub mod auth;
pub mod billing;
pub mod store;
pub mod turnstile;

pub use alerts::{
    AlertError, AlertsConfig, DueAlertTarget, RenderedDigest, TransitAlertPref,
    WeeklyPeakTransitHit, build_unsubscribe_url, disable_alert_pref, get_alert_pref,
    mark_alert_sent, parse_saved_birth_input, render_weekly_digest_email,
    run_due_weekly_digest_batch, scan_weekly_peak_transits, send_resend_email, upsert_alert_pref,
};

pub use auth::{AuthError, AuthService, SESSION_COOKIE_NAME, SessionClaims};
pub use billing::{
    BillingConfig, BillingError, BillingPlanInfo, CHART_PASS_ASK_CREDITS,
    CHART_PASS_REPORT_CREDITS, DEFAULT_CREEM_LIVE_API_URL, DEFAULT_CREEM_TEST_API_URL,
    SubscriptionSummary, WebhookOutcome, build_plans_catalog, create_creem_checkout_session,
    create_creem_portal_session, get_latest_subscription, get_latest_subscription_customer_id,
    process_creem_webhook, verify_creem_signature,
};
pub use store::{
    AiAccessDecision, CachedReading, CachedSection, FREE_MAX_VAULT_CHARTS, FREE_MONTHLY_ASKS,
    FREE_MONTHLY_PREVIEWS, PRO_MONTHLY_ASKS, PRO_MONTHLY_REPORTS, PublicUser, SaasError,
    SavedChartRecord, TierLimits, UsageSnapshot, UserRecord, authorize_ai_ask,
    authorize_ai_reading, compute_reading_cache_key, count_saved_charts, create_saved_chart,
    create_user, current_period_ym, delete_saved_chart, delete_user, find_user_by_email,
    find_user_by_id, get_cached_reading, get_or_create_usage, list_saved_charts, record_ask_usage,
    record_reading_usage, save_cached_reading,
};
pub use turnstile::{
    DEFAULT_TURNSTILE_VERIFY_URL, TurnstileConfig, TurnstileError, verify_turnstile_token,
};
