// SPDX-License-Identifier: AGPL-3.0-or-later

//! Founder Admin Console (`/admin`) — server-enforced via `ADMIN_EMAILS`.
//! Displays unit economics (MRR vs AI spend), 30-day funnel & engine analytics,
//! user/subscription support actions, billing webhooks audit log, and staging flags.

import { useCallback, useEffect, useState } from 'react';
import {
  fetchAdminBillingEvents,
  fetchAdminHealth,
  fetchAdminOverview,
  fetchAdminUsers,
  runAdminUserAction,
} from '../api/client';
import type {
  AdminBillingEventsResponse,
  AdminHealthResponse,
  AdminOverviewResponse,
  AdminUserAction,
  AdminUserRow,
  HealthLevel,
} from '../types/chart';

type AdminTab = 'overview' | 'health' | 'users' | 'billing' | 'system';

const HEALTH_LABELS: Readonly<Record<HealthLevel, string>> = {
  healthy: 'Healthy',
  warning: 'Warning',
  failure: 'Failure',
};

function fmtUptime(seconds: number): string {
  const d = Math.floor(seconds / 86400);
  const h = Math.floor((seconds % 86400) / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  if (d > 0) return `${d}d ${h}h ${m}m`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m ${seconds % 60}s`;
}

function fmtOptUsd(val: number | null | undefined, decimals = 4): string {
  if (val === null || val === undefined || Number.isNaN(val)) return '—';
  return `$${val.toFixed(decimals)}`;
}

interface AdminDashboardProps {
  onNavigate: (path: string) => void;
}

const ACTION_LABELS: Readonly<Record<AdminUserAction, string>> = {
  grant_comp_pro: 'Grant 1-year Comp Pro access?',
  revoke_pro: 'Revoke Pro access and expire active subscriptions for this user?',
  add_chart_pass: 'Add +3 report and +25 Q&A credits?',
  reset_credits: 'Reset Chart Pass credits back to 0?',
  reset_monthly_usage: 'Reset current-month usage counters for this user?',
  mark_verified: 'Mark this email address as verified?',
};

function fmtUsd(val: number, decimals = 2): string {
  return `$${val.toFixed(decimals)}`;
}

function shortTimestamp(raw: string | null): string {
  if (!raw) return '—';
  return raw.slice(0, 19).replace('T', ' ');
}

function escapeCsvCell(value: string | number | boolean | null | undefined): string {
  let text = value === null || value === undefined ? '' : String(value);
  if (/^[=+\-@\t\r]/.test(text)) {
    text = `'${text}`;
  }
  return `"${text.replace(/"/g, '""')}"`;
}

export function AdminDashboard({ onNavigate }: AdminDashboardProps) {
  const [tab, setTab] = useState<AdminTab>('overview');
  const [overview, setOverview] = useState<AdminOverviewResponse | null>(null);
  const [health, setHealth] = useState<AdminHealthResponse | null>(null);
  const [autoRefreshHealth, setAutoRefreshHealth] = useState(false);
  const [users, setUsers] = useState<AdminUserRow[]>([]);
  const [userSearch, setUserSearch] = useState('');
  const [billingData, setBillingData] = useState<AdminBillingEventsResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [actionMsg, setActionMsg] = useState<string | null>(null);
  const [busyUserId, setBusyUserId] = useState<string | null>(null);

  const loadOverview = useCallback(async () => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const data = await fetchAdminOverview();
      setOverview(data);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to load admin overview.');
    } finally {
      setLoading(false);
    }
  }, []);

  const loadUsers = useCallback(async (query: string) => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const data = await fetchAdminUsers(query, 80);
      setUsers(data.users);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to load users.');
    } finally {
      setLoading(false);
    }
  }, []);

  const loadBilling = useCallback(async () => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const data = await fetchAdminBillingEvents(80);
      setBillingData(data);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to load billing events.');
    } finally {
      setLoading(false);
    }
  }, []);

  const loadHealth = useCallback(async (fresh = false) => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const data = await fetchAdminHealth(fresh);
      setHealth(data);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to load service health.');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    // Keep top-level health status badge fresh on initial load.
    void loadHealth(false);
  }, [loadHealth]);

  useEffect(() => {
    if (tab === 'overview' || tab === 'system') {
      void loadOverview();
    } else if (tab === 'health') {
      void loadHealth(false);
    } else if (tab === 'users') {
      void loadUsers(userSearch);
    } else if (tab === 'billing') {
      void loadBilling();
    }
  }, [tab, loadOverview, loadHealth, loadUsers, loadBilling, userSearch]);

  useEffect(() => {
    if (tab !== 'health' || !autoRefreshHealth) return;
    const timer = window.setInterval(() => {
      void loadHealth(false);
    }, 30_000);
    return () => window.clearInterval(timer);
  }, [tab, autoRefreshHealth, loadHealth]);

  const handleAction = async (user: AdminUserRow, action: AdminUserAction) => {
    if (!window.confirm(`${user.email}\n\n${ACTION_LABELS[action]}`)) return;
    setBusyUserId(user.id);
    setActionMsg(null);
    setErrorMsg(null);
    try {
      const res = await runAdminUserAction(user.id, action);
      setActionMsg(`${user.email}: ${res.detail}`);
      await loadUsers(userSearch);
      void loadOverview();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Admin action failed.');
    } finally {
      setBusyUserId(null);
    }
  };

  const exportUsersCsv = useCallback(() => {
    const headers = [
      'email',
      'display_name',
      'tier',
      'email_verified',
      'vault_count',
      'free_previews_used',
      'pro_reports_used',
      'ask_messages_used',
      'report_credits',
      'ask_credits',
      'sub_provider',
      'sub_plan',
      'sub_status',
      'sub_period_end',
      'created_at',
    ];
    const rows = users.map((u) =>
      [
        u.email,
        u.display_name,
        u.tier,
        u.email_verified,
        u.vault_count,
        u.free_previews_used,
        u.pro_reports_used,
        u.ask_messages_used,
        u.report_credits,
        u.ask_credits,
        u.sub_provider ?? '',
        u.sub_plan ?? '',
        u.sub_status ?? '',
        u.sub_period_end ?? '',
        u.created_at,
      ]
        .map(escapeCsvCell)
        .join(','),
    );
    const csv = [headers.join(','), ...rows].join('\n');
    const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `natalis-users-${overview?.period_ym ?? 'export'}.csv`;
    document.body.appendChild(link);
    link.click();
    document.body.removeChild(link);
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }, [users, overview?.period_ym]);

  const funnel = overview?.funnel_30d ?? {};
  const totalCharts30d =
    (funnel['chart:natal'] ?? 0) +
    (funnel['chart:transits'] ?? 0) +
    (funnel['chart:synastry'] ?? 0) +
    (funnel['chart:progressions'] ?? 0) +
    (funnel['chart:solar_return'] ?? 0) +
    (funnel['chart:composite'] ?? 0);
  const totalSignups30d =
    (funnel['auth:signup_email'] ?? 0) + (funnel['auth:login_google'] ?? 0);
  const totalAi30d =
    (funnel['ai:reading_free'] ?? 0) +
    (funnel['ai:reading_pro'] ?? 0) +
    (funnel['ai:ask'] ?? 0);
  const funnelItems = [
    { label: 'Charts Calculated', count: totalCharts30d },
    { label: 'AI Readings & Q&A', count: totalAi30d },
    { label: 'Pricing Page Views', count: funnel['page:pricing'] ?? 0 },
    { label: 'Signups / Google Logins', count: totalSignups30d },
    { label: 'Checkouts Started', count: funnel['billing:checkout_started'] ?? 0 },
    {
      label: 'Pro / Chart Pass Completed',
      count: (funnel['billing:pro_activated'] ?? 0) + (funnel['billing:chart_pass_granted'] ?? 0),
    },
  ];
  const maxFunnel = Math.max(1, ...funnelItems.map((i) => i.count));

  const engineItems = [
    { label: 'Natal', count: funnel['chart:natal'] ?? 0 },
    { label: 'Transits', count: funnel['chart:transits'] ?? 0 },
    { label: 'Synastry', count: funnel['chart:synastry'] ?? 0 },
    { label: 'Progressions', count: funnel['chart:progressions'] ?? 0 },
    { label: 'Solar Return', count: funnel['chart:solar_return'] ?? 0 },
    { label: 'Composite', count: funnel['chart:composite'] ?? 0 },
  ];
  const maxEngine = Math.max(1, ...engineItems.map((i) => i.count));

  return (
    <article className="card legal-page admin-page" aria-labelledby="admin-page-heading">
      <div className="legal-page-head no-print">
        <button type="button" className="btn-chip" onClick={() => onNavigate('/')}>
          &larr; Back to App
        </button>
        <div className="legal-nav-tabs" role="tablist" aria-label="Admin sections">
          {([
            ['overview', 'Overview'],
            ['health', 'API & Health'],
            ['users', 'Users & Support'],
            ['billing', 'Billing & Webhooks'],
            ['system', 'Staging & System'],
          ] as const).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              className={tab === id ? 'btn-chip btn-chip-active' : 'btn-chip'}
              onClick={() => setTab(id)}
            >
              {label}
            </button>
          ))}
        </div>
        <button
          type="button"
          className="btn-chip"
          disabled={loading}
          onClick={() => {
            if (tab === 'health') void loadHealth(true);
            else if (tab === 'users') void loadUsers(userSearch);
            else if (tab === 'billing') void loadBilling();
            else void loadOverview();
          }}
        >
          {loading ? 'Refreshing…' : 'Refresh'}
        </button>
      </div>

      <header className="legal-page-title admin-title-row">
        <div>
          <h2 id="admin-page-heading">Founder Admin Console</h2>
          <p className="muted mono">
            Period: {overview?.period_ym ?? '—'} &middot; Zero-PII anonymous funnel analytics
          </p>
        </div>
        <div className="admin-badge-group">
          {health && (
            <button
              type="button"
              className={`admin-health-pill admin-health-${health.overall_status}`}
              onClick={() => setTab('health')}
              title="Open API & Services Health"
            >
              {health.overall_status === 'healthy'
                ? 'All Systems Healthy'
                : health.overall_status === 'warning'
                  ? `${Math.max(1, health.warnings.length)} Warning${health.warnings.length === 1 ? '' : 's'}`
                  : `${Math.max(1, health.failures.length)} Failure${health.failures.length === 1 ? '' : 's'}`}
            </button>
          )}
          {overview && (
            <span
              className={
                overview.environment === 'staging'
                  ? 'admin-env-badge admin-env-staging'
                  : 'admin-env-badge admin-env-prod'
              }
            >
              {overview.environment.toUpperCase()}
            </span>
          )}
        </div>
      </header>

      {errorMsg && (
        <div className="alert alert-danger" role="alert">
          {errorMsg}
        </div>
      )}
      {actionMsg && (
        <div className="alert alert-info" role="status">
          {actionMsg}
        </div>
      )}

      {tab === 'health' && health && (
        <div className="admin-section-stack">
          <div
            className={`admin-health-banner admin-health-banner-${health.overall_status}`}
            role="status"
          >
            <div>
              <strong>
                {health.overall_status === 'healthy'
                  ? 'All core services are healthy.'
                  : health.overall_status === 'warning'
                    ? 'Some services need attention.'
                    : 'One or more critical services are failing.'}
              </strong>
              <p className="muted mono admin-health-checked">
                Last checked: {shortTimestamp(health.checked_at_utc)} UTC
              </p>
              {health.failures.length > 0 && (
                <ul className="admin-health-issues">
                  {health.failures.map((msg) => (
                    <li key={`f-${msg}`}>Failure: {msg}</li>
                  ))}
                </ul>
              )}
              {health.warnings.length > 0 && (
                <ul className="admin-health-issues">
                  {health.warnings.map((msg) => (
                    <li key={`w-${msg}`}>Warning: {msg}</li>
                  ))}
                </ul>
              )}
            </div>
            <label className="admin-auto-refresh">
              <input
                type="checkbox"
                checked={autoRefreshHealth}
                onChange={(e) => setAutoRefreshHealth(e.target.checked)}
              />
              <span>Auto-refresh (30s)</span>
            </label>
          </div>

          <div className="admin-service-grid">
            <section className={`admin-panel admin-service-card admin-card-${health.openrouter.status}`}>
              <div className="admin-service-head">
                <h3>OpenRouter AI</h3>
                <span className={`admin-health-pill admin-health-${health.openrouter.status}`}>
                  {HEALTH_LABELS[health.openrouter.status]}
                </span>
              </div>
              {health.openrouter.probe?.reachable ? (
                <div className="admin-metric-grid">
                  <div>
                    <span className="admin-kpi-label">Today</span>
                    <strong className="mono">{fmtOptUsd(health.openrouter.probe.usage_daily_usd)}</strong>
                  </div>
                  <div>
                    <span className="admin-kpi-label">7 Days</span>
                    <strong className="mono">{fmtOptUsd(health.openrouter.probe.usage_weekly_usd)}</strong>
                  </div>
                  <div>
                    <span className="admin-kpi-label">This Month</span>
                    <strong className="mono">{fmtOptUsd(health.openrouter.probe.usage_monthly_usd)}</strong>
                  </div>
                  <div>
                    <span className="admin-kpi-label">All-Time</span>
                    <strong className="mono">{fmtOptUsd(health.openrouter.probe.usage_total_usd)}</strong>
                  </div>
                  <div>
                    <span className="admin-kpi-label">Remaining Limit</span>
                    <strong className="mono">
                      {health.openrouter.probe.limit_usd === null
                        ? 'Uncapped'
                        : fmtOptUsd(health.openrouter.probe.limit_remaining_usd, 2)}
                    </strong>
                  </div>
                  <div>
                    <span className="admin-kpi-label">Probe Latency</span>
                    <strong className="mono">{health.openrouter.probe.latency_ms} ms</strong>
                  </div>
                </div>
              ) : (
                <p className="muted" style={{ fontSize: '0.84rem' }}>
                  {health.openrouter.probe?.error ?? health.openrouter.note}
                </p>
              )}
              <div className="admin-service-meta mono">
                <span>
                  Models: {health.openrouter.free_model} (Free) &middot; {health.openrouter.pro_model} (Pro)
                </span>
                {health.openrouter.fallback_model && (
                  <span>Fallback: {health.openrouter.fallback_model}</span>
                )}
                <span>
                  Queue: {health.openrouter.queue.active}/{health.openrouter.queue.max_concurrency} active ({health.openrouter.queue.queued} queued)
                </span>
                <span>
                  Since boot: {health.openrouter.telemetry.requests_ok} ok &middot; {health.openrouter.telemetry.upstream_429} 429 &middot; {health.openrouter.telemetry.upstream_5xx} 5xx &middot; {health.openrouter.telemetry.fallback_retries} fallbacks &middot; {health.openrouter.telemetry.network_errors} net err
                </span>
                {health.openrouter.telemetry.last_error && (
                  <span>Last error: {health.openrouter.telemetry.last_error}</span>
                )}
              </div>
              <p className="muted admin-service-note">{health.openrouter.note}</p>
            </section>

            <section className={`admin-panel admin-service-card admin-card-${health.database.status}`}>
              <div className="admin-service-head">
                <h3>PostgreSQL &amp; Storage</h3>
                <span className={`admin-health-pill admin-health-${health.database.status}`}>
                  {HEALTH_LABELS[health.database.status]}
                </span>
              </div>
              {health.database.estimated_disk_mb !== null && (
                <div className="admin-storage-wrap">
                  <div className="admin-funnel-meta mono">
                    <span>
                      Est. Disk: {health.database.estimated_disk_mb.toFixed(1)} MB /{' '}
                      {health.database.volume_budget_mb.toFixed(0)} MB
                    </span>
                    <span>
                      {Math.min(
                        100,
                        Math.round(
                          (health.database.estimated_disk_mb / health.database.volume_budget_mb) *
                            100,
                        ),
                      )}
                      %
                    </span>
                  </div>
                  <div className="admin-funnel-track">
                    <div
                      className={`admin-storage-bar admin-storage-${health.database.status}`}
                      style={{
                        width: `${Math.min(
                          100,
                          (health.database.estimated_disk_mb / health.database.volume_budget_mb) *
                            100,
                        )}%`,
                      }}
                    />
                  </div>
                </div>
              )}
              <div className="admin-metric-grid">
                <div>
                  <span className="admin-kpi-label">Ping Latency</span>
                  <strong className="mono">{health.database.ping_ms} ms</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">DB Size</span>
                  <strong className="mono">
                    {health.database.db_size_mb !== null
                      ? `${health.database.db_size_mb.toFixed(1)} MB`
                      : '—'}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">WAL Logs</span>
                  <strong className="mono">
                    {health.database.wal_size_mb !== null
                      ? `${health.database.wal_size_mb.toFixed(1)} MB (${health.database.wal_files ?? 0})`
                      : 'Restricted'}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Cities Loaded</span>
                  <strong className="mono">
                    {health.database.locations_count !== null
                      ? health.database.locations_count.toLocaleString()
                      : '—'}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Pool Active / Total</span>
                  <strong className="mono">
                    {Math.max(0, health.database.pool_size - health.database.pool_idle)} /{' '}
                    {health.database.pool_size}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Pool Idle</span>
                  <strong className="mono">{health.database.pool_idle}</strong>
                </div>
              </div>
              {health.database.error && (
                <p className="admin-service-note">{health.database.error}</p>
              )}
            </section>

            <section className={`admin-panel admin-service-card admin-card-${health.api.status}`}>
              <div className="admin-service-head">
                <h3>Backend API</h3>
                <span className={`admin-health-pill admin-health-${health.api.status}`}>
                  {HEALTH_LABELS[health.api.status]}
                </span>
              </div>
              <div className="admin-metric-grid">
                <div>
                  <span className="admin-kpi-label">Uptime</span>
                  <strong className="mono">{fmtUptime(health.api.uptime_seconds)}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Total Requests</span>
                  <strong className="mono">{health.api.total_requests.toLocaleString()}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">2xx / 3xx</span>
                  <strong className="mono">{health.api.status_2xx_3xx.toLocaleString()}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">4xx / 5xx</span>
                  <strong className="mono">
                    {health.api.status_4xx} / {health.api.status_5xx}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">5xx Error Rate</span>
                  <strong className="mono">{health.api.error_rate_5xx_pct.toFixed(2)}%</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Avg Latency</span>
                  <strong className="mono">{health.api.avg_latency_ms.toFixed(1)} ms</strong>
                </div>
              </div>
            </section>

            <section className={`admin-panel admin-service-card admin-card-${health.billing.status}`}>
              <div className="admin-service-head">
                <h3>Billing &amp; Webhooks</h3>
                <span className={`admin-health-pill admin-health-${health.billing.status}`}>
                  {HEALTH_LABELS[health.billing.status]}
                </span>
              </div>
              <div className="admin-metric-grid">
                <div>
                  <span className="admin-kpi-label">Provider</span>
                  <strong className="mono">{health.billing.provider}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Checkout</span>
                  <strong>{health.billing.configured ? 'Active' : 'Paused'}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Past Due Subs</span>
                  <strong className="mono">{health.billing.past_due_subscriptions}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Environment</span>
                  <strong className="mono">{health.billing.environment}</strong>
                </div>
              </div>
              <div className="admin-service-meta mono">
                <span>
                  Last webhook: {shortTimestamp(health.billing.last_webhook_at)}
                  {health.billing.last_webhook_event
                    ? ` (${health.billing.last_webhook_event})`
                    : ''}
                </span>
              </div>
            </section>

            <section className={`admin-panel admin-service-card admin-card-${health.integrations.status}`}>
              <div className="admin-service-head">
                <h3>Email &amp; Integrations</h3>
                <span className={`admin-health-pill admin-health-${health.integrations.status}`}>
                  {HEALTH_LABELS[health.integrations.status]}
                </span>
              </div>
              <div className="admin-metric-grid">
                <div>
                  <span className="admin-kpi-label">Swiss Ephemeris</span>
                  <strong>{health.integrations.ephemeris_ready ? 'Ready' : 'Missing'}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Resend Email</span>
                  <strong>{health.integrations.resend_configured ? 'Configured' : 'Off'}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Emails Sent / Fail</span>
                  <strong className="mono">
                    {health.integrations.email_sent_since_boot} /{' '}
                    {health.integrations.email_failed_since_boot}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Transit Alerts Opt-In</span>
                  <strong className="mono">{health.integrations.transit_alerts_enabled}</strong>
                </div>
                <div>
                  <span className="admin-kpi-label">OAuth / Turnstile</span>
                  <strong>
                    {health.integrations.google_oauth_enabled ? 'Google On' : 'Google Off'} ·{' '}
                    {health.integrations.turnstile_enabled ? 'TS On' : 'TS Off'}
                  </strong>
                </div>
                <div>
                  <span className="admin-kpi-label">Photon Fallback</span>
                  <strong className="mono">
                    {health.integrations.photon_calls_since_boot} calls (
                    {health.integrations.photon_errors_since_boot} err)
                  </strong>
                </div>
              </div>
              <div className="admin-service-meta mono">
                <span>Ephemeris: {health.integrations.ephemeris_summary}</span>
                <span>
                  Last transit alert: {shortTimestamp(health.integrations.last_transit_alert_sent_at)}
                </span>
              </div>
            </section>
          </div>

          <section className="admin-panel">
            <h3>Recent Server &amp; Upstream Errors ({health.recent_errors.length})</h3>
            <div className="admin-table-wrap">
              <table className="admin-table">
                <thead>
                  <tr>
                    <th>Time (UTC)</th>
                    <th>Service</th>
                    <th>Code</th>
                    <th>Summary</th>
                  </tr>
                </thead>
                <tbody>
                  {health.recent_errors.length === 0 ? (
                    <tr>
                      <td colSpan={4} className="muted">
                        No server or upstream errors recorded since boot.
                      </td>
                    </tr>
                  ) : (
                    health.recent_errors.map((err, idx) => (
                      <tr key={`${err.timestamp_utc}-${idx}`}>
                        <td className="mono">{shortTimestamp(err.timestamp_utc)}</td>
                        <td className="mono">{err.service}</td>
                        <td className="mono">{err.code}</td>
                        <td className="mono">{err.summary}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>
      )}

      {tab === 'overview' && overview && (
        <div className="admin-section-stack">
          <div className="admin-kpi-grid">
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Total Users</span>
              <strong className="admin-kpi-val mono">{overview.users.total}</strong>
              <span className="admin-kpi-sub">
                {overview.users.verified} verified · +{overview.users.new_7d} (7d)
              </span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Active Pro Accounts</span>
              <strong className="admin-kpi-val mono">{overview.users.pro_tier}</strong>
              <span className="admin-kpi-sub">
                {overview.billing.active_monthly} mo · {overview.billing.active_yearly} yr ·{' '}
                {overview.billing.comp_pro} comp
              </span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Est. MRR</span>
              <strong className="admin-kpi-val mono">
                {fmtUsd(overview.billing.estimated_mrr_usd)}
              </strong>
              <span className="admin-kpi-sub">
                {overview.billing.chart_passes_total} Chart Passes sold
              </span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Est. AI Spend ({overview.period_ym})</span>
              <strong className="admin-kpi-val mono">
                {fmtUsd(overview.ai.estimated_ai_cost_usd, 4)}
              </strong>
              <span className="admin-kpi-sub">
                {overview.ai.free_previews_month} free · {overview.ai.pro_reports_month} pro ·{' '}
                {overview.ai.ask_messages_month} Q&amp;As
              </span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Est. Net Margin</span>
              <strong className="admin-kpi-val mono">
                {fmtUsd(overview.ai.estimated_net_margin_usd)}
              </strong>
              <span className="admin-kpi-sub">MRR minus est. OpenRouter cost</span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Cloud Vault Charts</span>
              <strong className="admin-kpi-val mono">{overview.platform.saved_charts_total}</strong>
              <span className="admin-kpi-sub">
                {overview.ai.cached_readings_total} cached readings
              </span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">Weekly Transit Alerts</span>
              <strong className="admin-kpi-val mono">
                {overview.platform.transit_alerts_enabled}
              </strong>
              <span className="admin-kpi-sub">Enabled subscribers</span>
            </div>
            <div className="admin-kpi-card">
              <span className="admin-kpi-label">New Signups</span>
              <strong className="admin-kpi-val mono">{overview.users.new_today}</strong>
              <span className="admin-kpi-sub">
                Today · {overview.users.new_30d} in last 30d
              </span>
            </div>
          </div>

          <div className="admin-two-col">
            <section className="admin-panel">
              <h3>30-Day Conversion Funnel</h3>
              <div className="admin-funnel-list">
                {funnelItems.map((item) => (
                  <div key={item.label} className="admin-funnel-row">
                    <div className="admin-funnel-meta">
                      <span>{item.label}</span>
                      <strong className="mono">{item.count}</strong>
                    </div>
                    <div className="admin-funnel-track">
                      <div
                        className="admin-funnel-bar"
                        style={{ width: `${Math.round((item.count / maxFunnel) * 100)}%` }}
                      />
                    </div>
                  </div>
                ))}
              </div>
            </section>

            <section className="admin-panel">
              <h3>Charts by Engine (30d)</h3>
              <div className="admin-funnel-list">
                {engineItems.map((item) => (
                  <div key={item.label} className="admin-funnel-row">
                    <div className="admin-funnel-meta">
                      <span>{item.label}</span>
                      <strong className="mono">{item.count}</strong>
                    </div>
                    <div className="admin-funnel-track">
                      <div
                        className="admin-funnel-bar admin-funnel-bar-blue"
                        style={{ width: `${Math.round((item.count / maxEngine) * 100)}%` }}
                      />
                    </div>
                  </div>
                ))}
              </div>
            </section>
          </div>

          <section className="admin-panel">
            <h3>Daily Activity (Last 14 Days)</h3>
            <div className="admin-table-wrap">
              <table className="admin-table">
                <thead>
                  <tr>
                    <th>Day</th>
                    <th>Charts</th>
                    <th>AI Calls</th>
                    <th>Signups / Logins</th>
                    <th>Checkouts Started</th>
                  </tr>
                </thead>
                <tbody>
                  {overview.daily_series_14d.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="muted">
                        No daily analytics recorded yet — events appear here as users interact with
                        the site.
                      </td>
                    </tr>
                  ) : (
                    overview.daily_series_14d.map((d) => (
                      <tr key={d.day}>
                        <td className="mono">{d.day}</td>
                        <td className="mono">{d.charts}</td>
                        <td className="mono">{d.ai_calls}</td>
                        <td className="mono">{d.signups}</td>
                        <td className="mono">{d.checkouts}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>
      )}

      {tab === 'users' && (
        <div className="admin-section-stack">
          <div className="admin-search-row">
            <input
              type="text"
              placeholder="Search email or display name…"
              value={userSearch}
              onChange={(e) => setUserSearch(e.target.value)}
            />
            <span className="muted mono">{users.length} users shown</span>
            <button
              type="button"
              className="btn-chip"
              disabled={users.length === 0}
              onClick={exportUsersCsv}
            >
              Export CSV
            </button>
          </div>

          <div className="admin-table-wrap">
            <table className="admin-table">
              <thead>
                <tr>
                  <th>Account</th>
                  <th>Tier</th>
                  <th>Usage (Mo)</th>
                  <th>Credits</th>
                  <th>Subscription</th>
                  <th>Actions</th>
                </tr>
              </thead>
              <tbody>
                {users.map((u) => {
                  const isBusy = busyUserId === u.id;
                  return (
                    <tr key={u.id}>
                      <td>
                        <div className="admin-user-email">{u.email}</div>
                        <div className="muted admin-user-meta">
                          {u.display_name || '—'} ·{' '}
                          {u.email_verified ? 'verified' : 'unverified'} · {u.vault_count} charts
                        </div>
                      </td>
                      <td>
                        <span
                          className={
                            u.tier === 'pro'
                              ? 'tier-badge tier-badge-pro'
                              : 'tier-badge tier-badge-free'
                          }
                        >
                          {u.tier.toUpperCase()}
                        </span>
                      </td>
                      <td className="mono">
                        {u.free_previews_used}p / {u.pro_reports_used}r / {u.ask_messages_used}q
                      </td>
                      <td className="mono">
                        {u.report_credits}r / {u.ask_credits}q
                      </td>
                      <td className="admin-user-meta">
                        {u.sub_status ? (
                          <>
                            <span className="mono">
                              {u.sub_provider}:{u.sub_status}
                            </span>
                            {u.sub_period_end && (
                              <div className="muted">{u.sub_period_end.slice(0, 10)}</div>
                            )}
                          </>
                        ) : (
                          <span className="muted">None</span>
                        )}
                      </td>
                      <td>
                        <div className="admin-action-group">
                          {u.tier !== 'pro' ? (
                            <button
                              type="button"
                              className="btn-chip"
                              disabled={isBusy}
                              onClick={() => void handleAction(u, 'grant_comp_pro')}
                            >
                              Comp Pro
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="btn-chip"
                              disabled={isBusy}
                              onClick={() => void handleAction(u, 'revoke_pro')}
                            >
                              Revoke Pro
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn-chip"
                            disabled={isBusy}
                            onClick={() => void handleAction(u, 'add_chart_pass')}
                          >
                            +Pass
                          </button>
                          <button
                            type="button"
                            className="btn-chip"
                            disabled={isBusy}
                            onClick={() => void handleAction(u, 'reset_monthly_usage')}
                          >
                            Reset Mo
                          </button>
                          {!u.email_verified && (
                            <button
                              type="button"
                              className="btn-chip"
                              disabled={isBusy}
                              onClick={() => void handleAction(u, 'mark_verified')}
                            >
                              Verify
                            </button>
                          )}
                          {(u.report_credits > 0 || u.ask_credits > 0) && (
                            <button
                              type="button"
                              className="btn-chip"
                              disabled={isBusy}
                              onClick={() => void handleAction(u, 'reset_credits')}
                            >
                              0 Credits
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {tab === 'billing' && billingData && (
        <div className="admin-section-stack">
          <section className="admin-panel">
            <h3>Subscriptions Ledger ({billingData.subscriptions.length})</h3>
            <div className="admin-table-wrap">
              <table className="admin-table">
                <thead>
                  <tr>
                    <th>User</th>
                    <th>Provider</th>
                    <th>Plan</th>
                    <th>Status</th>
                    <th>Period End</th>
                    <th>Updated</th>
                  </tr>
                </thead>
                <tbody>
                  {billingData.subscriptions.length === 0 ? (
                    <tr>
                      <td colSpan={6} className="muted">
                        No subscriptions yet.
                      </td>
                    </tr>
                  ) : (
                    billingData.subscriptions.map((s) => (
                      <tr key={s.id}>
                        <td>{s.user_email}</td>
                        <td className="mono">{s.provider}</td>
                        <td className="mono">{s.plan}</td>
                        <td className="mono">{s.status}</td>
                        <td className="mono">{s.current_period_end?.slice(0, 10) ?? '—'}</td>
                        <td className="mono">{shortTimestamp(s.updated_at)}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>

          <section className="admin-panel">
            <h3>Webhook &amp; Billing Events ({billingData.events.length})</h3>
            <div className="admin-table-wrap">
              <table className="admin-table">
                <thead>
                  <tr>
                    <th>Processed</th>
                    <th>Provider</th>
                    <th>Event</th>
                    <th>User</th>
                    <th>Key</th>
                  </tr>
                </thead>
                <tbody>
                  {billingData.events.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="muted">
                        No billing events recorded yet.
                      </td>
                    </tr>
                  ) : (
                    billingData.events.map((ev) => (
                      <tr key={ev.event_key}>
                        <td className="mono">{shortTimestamp(ev.processed_at)}</td>
                        <td className="mono">{ev.provider}</td>
                        <td className="mono">{ev.event_name}</td>
                        <td>{ev.user_email ?? '—'}</td>
                        <td className="mono admin-user-meta">{ev.event_key}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        </div>
      )}

      {tab === 'system' && overview && (
        <div className="admin-section-stack">
          <section className="admin-panel">
            <h3>Runtime Configuration Status</h3>
            <div className="admin-kpi-grid">
              <div className="admin-kpi-card">
                <span className="admin-kpi-label">Billing Checkout</span>
                <strong className="admin-kpi-val">
                  {overview.config.billing_configured ? 'Active' : 'Paused'}
                </strong>
                <span className="admin-kpi-sub mono">{overview.config.billing_environment}</span>
              </div>
              <div className="admin-kpi-card">
                <span className="admin-kpi-label">Search Indexing</span>
                <strong className="admin-kpi-val">
                  {overview.config.robots_noindex ? 'NOINDEX (Staging)' : 'Indexed (Prod)'}
                </strong>
                <span className="admin-kpi-sub">ROBOTS_NOINDEX={String(overview.config.robots_noindex)}</span>
              </div>
              <div className="admin-kpi-card">
                <span className="admin-kpi-label">Google OAuth</span>
                <strong className="admin-kpi-val">
                  {overview.config.google_oauth_enabled ? 'Enabled' : 'Disabled'}
                </strong>
              </div>
              <div className="admin-kpi-card">
                <span className="admin-kpi-label">Cloudflare Turnstile</span>
                <strong className="admin-kpi-val">
                  {overview.config.turnstile_enabled ? 'Enabled' : 'Disabled'}
                </strong>
              </div>
              <div className="admin-kpi-card">
                <span className="admin-kpi-label">Email (Resend / OTP)</span>
                <strong className="admin-kpi-val">
                  {overview.config.alerts_email_configured ? 'Configured' : 'Off'}
                </strong>
                <span className="admin-kpi-sub">
                  OTP required: {String(overview.config.email_verification_required)}
                </span>
              </div>
            </div>
          </section>

          <section className="admin-panel">
            <h3>
              Recommended Staging Setup (<code>staging.natalischart.com</code>)
            </h3>
            <p className="muted" style={{ fontSize: '0.86rem', lineHeight: 1.6 }}>
              1. Create a <code>staging</code> branch on GitHub and attach a Railway{' '}
              <strong>staging</strong> environment with its own PostgreSQL database.
              <br />
              2. Set <code>ROBOTS_NOINDEX=true</code> and{' '}
              <code>DODO_PAYMENTS_ENVIRONMENT=test_mode</code> on staging so Google never indexes
              your sandbox and test cards stay isolated from real customers.
              <br />
              3. Enable <strong>Cloudflare Web Analytics</strong> ($0, zero cookies) in Cloudflare
              for country, referrer, and Core Web Vitals tracking.
            </p>
          </section>
        </div>
      )}
    </article>
  );
}
