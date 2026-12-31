// SPDX-License-Identifier: AGPL-3.0-or-later

//! Founder Admin Console (`/admin`) — server-enforced via `ADMIN_EMAILS`.
//! Displays unit economics (MRR vs AI spend), 30-day funnel & engine analytics,
//! user/subscription support actions, billing webhooks audit log, and staging flags.

import { useCallback, useEffect, useState } from 'react';
import {
  fetchAdminBillingEvents,
  fetchAdminOverview,
  fetchAdminUsers,
  runAdminUserAction,
} from '../api/client';
import type {
  AdminBillingEventsResponse,
  AdminOverviewResponse,
  AdminUserAction,
  AdminUserRow,
} from '../types/chart';

type AdminTab = 'overview' | 'users' | 'billing' | 'system';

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

  useEffect(() => {
    if (tab === 'overview' || tab === 'system') {
      void loadOverview();
    } else if (tab === 'users') {
      void loadUsers(userSearch);
    } else if (tab === 'billing') {
      void loadBilling();
    }
  }, [tab, loadOverview, loadUsers, loadBilling, userSearch]);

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
            if (tab === 'users') void loadUsers(userSearch);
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
