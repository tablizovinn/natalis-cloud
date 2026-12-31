// SPDX-License-Identifier: AGPL-3.0-or-later

//! Zero-PII daily anonymous funnel counters for the Founder Admin Dashboard (`/admin`).

use sqlx::PgPool;
use tracing::debug;

/// Record a single anonymous daily counter increment in PostgreSQL.
///
/// Errors are logged at `debug` level and swallowed so analytics can never disrupt
/// astronomical calculations, auth, or billing requests.
pub async fn record_daily_event(pool: &PgPool, event_key: &str) {
    let key = event_key.trim();
    if key.is_empty() || key.len() > 64 {
        return;
    }
    let res = sqlx::query(
        "INSERT INTO daily_analytics (day, event_key, count, updated_at) \
         VALUES (CURRENT_DATE, $1, 1, NOW()) \
         ON CONFLICT (day, event_key) DO UPDATE SET \
             count = daily_analytics.count + 1, \
             updated_at = NOW()",
    )
    .bind(key)
    .execute(pool)
    .await;

    if let Err(err) = res {
        debug!(event_key = %key, error = %err, "failed to record daily analytics counter");
    }
}

/// Strictly allowlisted event keys accepted from the unauthenticated client endpoint.
#[must_use]
pub fn is_allowed_client_event(key: &str) -> bool {
    matches!(key.trim(), "page:pricing")
}

/// Parse comma-separated `ADMIN_EMAILS` into normalized lowercase email strings.
#[must_use]
pub fn parse_admin_emails(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s.contains('@'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlists_only_pricing_client_event() {
        assert!(is_allowed_client_event("page:pricing"));
        assert!(is_allowed_client_event("  page:pricing  "));
        assert!(!is_allowed_client_event("billing:pro_activated"));
        assert!(!is_allowed_client_event("arbitrary:key"));
        assert!(!is_allowed_client_event(""));
    }

    #[test]
    fn parses_comma_separated_admin_emails() {
        let parsed =
            parse_admin_emails(" Natalis.Support@gmail.com , , tablizovinn@gmail.com, bad ");
        assert_eq!(
            parsed,
            vec![
                "natalis.support@gmail.com".to_string(),
                "tablizovinn@gmail.com".to_string()
            ]
        );
        assert!(parse_admin_emails("").is_empty());
    }
}
