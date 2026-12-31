// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useState, type FormEvent } from 'react';
import {
  NatalisApiError,
  createBillingCheckout,
  createBillingPortal,
  deleteAccount,
  fetchAuthConfig,
  fetchBillingPlans,
  fetchTransitAlerts,
  listVaultCharts,
  loginAccount,
  logoutAccount,
  registerAccount,
  resendVerificationCode,
  sendTestTransitDigest,
  updateTransitAlerts,
  verifyEmailCode,
} from '../api/client';
import type {
  AuthConfigResponse,
  BillingPlansResponse,
  MeResponse,
  SavedChartRecord,
  TransitAlertsResponse,
} from '../types/chart';
import { TurnstileWidget } from './TurnstileWidget';

interface AuthModalProps {
  open: boolean;
  initialTab: 'login' | 'register';
  initialError?: string | null;
  account: MeResponse | null;
  onClose: () => void;
  onAuthSuccess: () => Promise<void> | void;
  onSignedOut: () => void;
  onRefreshAccount?: () => Promise<void> | void;
  onExternalRedirect?: (url: string) => void;
}

function UsageMeter({
  label,
  used,
  limit,
}: {
  label: string;
  used: number;
  limit: number | null;
}) {
  const pct = limit && limit > 0 ? Math.min(100, Math.round((used / limit) * 100)) : 0;
  return (
    <div className="usage-meter">
      <div className="usage-meter-head">
        <span>{label}</span>
        <span className="mono">
          {used} {limit !== null ? `/ ${limit}` : '· Unlimited'}
        </span>
      </div>
      {limit !== null && (
        <div className="usage-meter-track" aria-hidden="true">
          <div
            className={pct >= 100 ? 'usage-meter-fill usage-meter-fill-full' : 'usage-meter-fill'}
            style={{ width: `${pct}%` }}
          />
        </div>
      )}
    </div>
  );
}

function formatDateOnly(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const trimmed = iso.trim();
  if (trimmed.length >= 10) return trimmed.slice(0, 10);
  return trimmed;
}

export function AuthModal({
  open,
  initialTab,
  initialError = null,
  account,
  onClose,
  onAuthSuccess,
  onSignedOut,
  onRefreshAccount,
  onExternalRedirect,
}: AuthModalProps) {
  const [tab, setTab] = useState<'login' | 'register'>(initialTab);
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [acceptTerms, setAcceptTerms] = useState(false);
  const [confirmDeleteOpen, setConfirmDeleteOpen] = useState(false);
  const [showPasswordLogin, setShowPasswordLogin] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [checkoutBusyPlan, setCheckoutBusyPlan] = useState<string | null>(null);
  const [portalBusy, setPortalBusy] = useState(false);
  const [verifyCode, setVerifyCode] = useState('');
  const [verifyBusy, setVerifyBusy] = useState(false);
  const [verifyStatusMsg, setVerifyStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [authConfig, setAuthConfig] = useState<AuthConfigResponse | null>(null);
  const [turnstileToken, setTurnstileToken] = useState<string | null>(null);
  const [turnstileResetKey, setTurnstileResetKey] = useState(0);
  const [billing, setBilling] = useState<BillingPlansResponse | null>(null);
  const [alerts, setAlerts] = useState<TransitAlertsResponse | null>(null);
  const [vaultCharts, setVaultCharts] = useState<SavedChartRecord[]>([]);
  const [alertStatusMsg, setAlertStatusMsg] = useState<string | null>(null);
  const [alertBusy, setAlertBusy] = useState(false);

  const accountUserId = account?.user.id ?? null;
  const accountTier = account?.user.tier ?? null;

  useEffect(() => {
    setTab(initialTab);
    setErrorMsg(initialError);
    setAlertStatusMsg(null);
    setVerifyStatusMsg(null);
    setVerifyCode('');
    setAcceptTerms(false);
    setConfirmDeleteOpen(false);
    setShowPasswordLogin(false);
  }, [initialTab, initialError, open]);

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    fetchBillingPlans(controller.signal)
      .then(setBilling)
      .catch(() => {
        if (!controller.signal.aborted) setBilling(null);
      });
    if (!accountUserId) {
      fetchAuthConfig(controller.signal)
        .then(setAuthConfig)
        .catch(() => {
          if (!controller.signal.aborted) setAuthConfig(null);
        });
    }
    if (accountUserId && accountTier === 'pro') {
      fetchTransitAlerts(controller.signal)
        .then(setAlerts)
        .catch(() => {
          if (!controller.signal.aborted) setAlerts(null);
        });
      listVaultCharts(controller.signal)
        .then((res) => {
          if (!controller.signal.aborted) setVaultCharts(res.charts);
        })
        .catch(() => {
          if (!controller.signal.aborted) setVaultCharts([]);
        });
    } else {
      setAlerts(null);
      setVaultCharts([]);
    }
    return () => controller.abort();
  }, [open, accountUserId, accountTier]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  const googleOnlyMode = Boolean(
    authConfig?.google_oauth_enabled && authConfig.allow_password_signup === false,
  );
  const effectiveTab: 'login' | 'register' = googleOnlyMode ? 'login' : tab;

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    const cleanEmail = email.trim();
    if (!cleanEmail || !cleanEmail.includes('@')) {
      setErrorMsg('Enter a valid email address.');
      return;
    }
    if (effectiveTab === 'register' && password.length < 8) {
      setErrorMsg('Password must be at least 8 characters.');
      return;
    }
    if (effectiveTab === 'register' && !acceptTerms) {
      setErrorMsg('Please accept the Terms of Service, Privacy Policy, and Disclaimer to continue.');
      return;
    }
    const turnstileRequired = Boolean(
      effectiveTab === 'register' && authConfig?.turnstile_enabled && authConfig.turnstile_site_key,
    );
    if (turnstileRequired && !turnstileToken) {
      setErrorMsg('Please complete the human verification check.');
      return;
    }

    setSubmitting(true);
    try {
      if (effectiveTab === 'register') {
        const res = await registerAccount({
          email: cleanEmail,
          password,
          display_name: displayName.trim() || undefined,
          turnstile_token: turnstileToken ?? undefined,
          accept_terms: true,
        });
        setPassword('');
        setTurnstileToken(null);
        await onAuthSuccess();
        if (res.user.email_verified === false) {
          setVerifyStatusMsg(
            `We sent a 6-digit verification code to ${res.user.email}. Enter it below to unlock AI readings.`,
          );
          return;
        }
        onClose();
        return;
      }
      await loginAccount({ email: cleanEmail, password });
      setPassword('');
      setTurnstileToken(null);
      await onAuthSuccess();
      onClose();
    } catch (err) {
      if (turnstileRequired) {
        setTurnstileResetKey((k) => k + 1);
      }
      if (err instanceof NatalisApiError) {
        setErrorMsg(err.message);
      } else {
        setErrorMsg(err instanceof Error ? err.message : 'Authentication request failed.');
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleLogout = async () => {
    setSubmitting(true);
    setErrorMsg(null);
    try {
      await logoutAccount();
      onSignedOut();
      onClose();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to sign out.');
    } finally {
      setSubmitting(false);
    }
  };

  const handleDeleteAccount = async () => {
    setSubmitting(true);
    setErrorMsg(null);
    try {
      await deleteAccount();
      setConfirmDeleteOpen(false);
      onSignedOut();
      onClose();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to delete account.');
    } finally {
      setSubmitting(false);
    }
  };

  const handleRefreshStatus = async () => {
    setRefreshing(true);
    try {
      await onRefreshAccount?.();
      const latest = await fetchBillingPlans();
      setBilling(latest);
    } catch {
      // Keep current display intact on transient refresh failure.
    } finally {
      setRefreshing(false);
    }
  };

  const handleSaveAlerts = async (enabled: boolean, chartId: string | null) => {
    setAlertBusy(true);
    setAlertStatusMsg(null);
    try {
      const tz = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
      const updated = await updateTransitAlerts({
        enabled,
        saved_chart_id: chartId,
        timezone: tz,
      });
      setAlerts(updated);
      setAlertStatusMsg(enabled ? 'Weekly Peak Transit alerts enabled.' : 'Alerts paused.');
    } catch (err) {
      setAlertStatusMsg(err instanceof Error ? err.message : 'Unable to save alert settings.');
    } finally {
      setAlertBusy(false);
    }
  };

  const handleSendTestDigest = async () => {
    setAlertBusy(true);
    setAlertStatusMsg(null);
    try {
      const res = await sendTestTransitDigest();
      if (res.sent) {
        setAlertStatusMsg(`Sent weekly digest (${res.hit_count} peak hit${res.hit_count === 1 ? '' : 's'}) to your email!`);
      } else {
        setAlertStatusMsg(
          `Preview ready: "${res.subject}" (${res.hit_count} peak hit${res.hit_count === 1 ? '' : 's'}). Add RESEND_API_KEY in .env to deliver real email.`,
        );
      }
    } catch (err) {
      setAlertStatusMsg(err instanceof Error ? err.message : 'Failed to send test digest.');
    } finally {
      setAlertBusy(false);
    }
  };

  const redirectTo = (url: string) => {
    if (onExternalRedirect) {
      onExternalRedirect(url);
    } else {
      window.location.assign(url);
    }
  };

  const handleGoogleSignIn = () => {
    if (!googleOnlyMode && tab === 'register' && !acceptTerms) {
      setErrorMsg('Please accept the Terms of Service, Privacy Policy, and Disclaimer to continue.');
      return;
    }
    setErrorMsg(null);
    redirectTo('/api/v1/auth/google/start');
  };

  const handleVerifyEmail = async (e: FormEvent) => {
    e.preventDefault();
    const cleaned = verifyCode.trim();
    if (!/^\d{6}$/.test(cleaned)) {
      setErrorMsg('Enter the 6-digit numeric code from your email.');
      return;
    }
    setVerifyBusy(true);
    setErrorMsg(null);
    setVerifyStatusMsg(null);
    try {
      await verifyEmailCode(cleaned);
      setVerifyCode('');
      setVerifyStatusMsg('Email verified! Your free account is now unlocked.');
      await onRefreshAccount?.();
    } catch (err) {
      setErrorMsg(
        err instanceof NatalisApiError
          ? err.message
          : err instanceof Error
            ? err.message
            : 'Unable to verify code.',
      );
    } finally {
      setVerifyBusy(false);
    }
  };

  const handleResendCode = async () => {
    setVerifyBusy(true);
    setErrorMsg(null);
    setVerifyStatusMsg(null);
    try {
      const res = await resendVerificationCode();
      if (res.already_verified) {
        setVerifyStatusMsg('Your email is already verified.');
        await onRefreshAccount?.();
      } else if (res.sent) {
        setVerifyStatusMsg('A fresh 6-digit code has been sent to your email.');
      } else {
        setVerifyStatusMsg(
          'Email sender is not configured on this server (set RESEND_API_KEY).',
        );
      }
    } catch (err) {
      setErrorMsg(
        err instanceof NatalisApiError
          ? err.message
          : err instanceof Error
            ? err.message
            : 'Unable to resend code right now.',
      );
    } finally {
      setVerifyBusy(false);
    }
  };

  const handleStartCheckout = async (planId: string) => {
    if (planId !== 'pro_monthly' && planId !== 'pro_yearly' && planId !== 'chart_pass') {
      return;
    }
    setCheckoutBusyPlan(planId);
    setErrorMsg(null);
    try {
      const res = await createBillingCheckout(planId);
      redirectTo(res.checkout_url);
    } catch (err) {
      setErrorMsg(
        err instanceof Error ? err.message : 'Unable to start checkout right now.',
      );
    } finally {
      setCheckoutBusyPlan(null);
    }
  };

  const handleOpenPortal = async () => {
    if (!billing?.has_billing_portal && portalUrl) {
      redirectTo(portalUrl);
      return;
    }
    setPortalBusy(true);
    setErrorMsg(null);
    try {
      const res = await createBillingPortal();
      redirectTo(res.customer_portal_url);
    } catch (err) {
      if (portalUrl) {
        redirectTo(portalUrl);
      } else {
        setErrorMsg(
          err instanceof Error ? err.message : 'Unable to open billing portal right now.',
        );
      }
    } finally {
      setPortalBusy(false);
    }
  };

  const isPro = account?.user.tier === 'pro';
  const activeSub = billing?.subscription ?? account?.subscription ?? null;
  const portalUrl = billing?.customer_portal_url ?? (activeSub?.customer_portal_url || null);
  const hasPortal = Boolean(billing?.has_billing_portal || portalUrl);
  const periodEndDate = formatDateOnly(activeSub?.current_period_end);

  return (
    <div className="auth-modal-backdrop no-print" onClick={onClose}>
      <div
        className="auth-modal card"
        role="dialog"
        aria-modal="true"
        aria-label={
          account ? 'Account and usage' : tab === 'login' ? 'Sign in' : 'Create free account'
        }
        onClick={(e) => e.stopPropagation()}
      >
        <div className="auth-modal-head">
          <div className="auth-modal-title">
            <span className="ai-spark" aria-hidden="true">
              ✦
            </span>
            <h3>{account ? 'Account & Billing' : 'Natalis Account'}</h3>
          </div>
          <button type="button" className="btn-chip" aria-label="Close modal" onClick={onClose}>
            ×
          </button>
        </div>

        {account ? (
          <div className="auth-account-body">
            <div className="auth-profile-card">
              <div className="auth-profile-copy">
                <strong>{account.user.display_name || account.user.email}</strong>
                <span className="muted mono">{account.user.email}</span>
              </div>
              <span className={isPro ? 'tier-badge tier-badge-pro' : 'tier-badge tier-badge-free'}>
                {isPro ? 'PRO' : 'FREE'}
              </span>
            </div>

            {account.user.email_verified === false && (
              <form
                className="verify-email-box"
                onSubmit={(e) => void handleVerifyEmail(e)}
                noValidate
              >
                <div className="verify-email-head">
                  <strong>Verify Your Email</strong>
                  <span className="tier-badge tier-badge-free">ACTION REQUIRED</span>
                </div>
                <p className="muted">
                  Enter the 6-digit code sent to <strong>{account.user.email}</strong> to unlock AI
                  readings and Q&amp;A.
                </p>
                <div className="verify-email-row">
                  <input
                    type="text"
                    inputMode="numeric"
                    autoComplete="one-time-code"
                    maxLength={6}
                    aria-label="Verification code"
                    placeholder="123456"
                    value={verifyCode}
                    onChange={(e) =>
                      setVerifyCode(e.target.value.replace(/\D/g, '').slice(0, 6))
                    }
                  />
                  <button
                    type="submit"
                    className="btn-gold-solid"
                    disabled={verifyBusy || verifyCode.length !== 6}
                  >
                    {verifyBusy ? 'Checking…' : 'Verify Code'}
                  </button>
                  <button
                    type="button"
                    className="btn-chip"
                    disabled={verifyBusy}
                    onClick={() => void handleResendCode()}
                  >
                    Resend Code
                  </button>
                </div>
                {verifyStatusMsg && (
                  <p className="muted verify-email-status" role="status">
                    {verifyStatusMsg}
                  </p>
                )}
              </form>
            )}

            <div className="auth-usage-section">
              <div className="auth-section-label">
                <span>Monthly Usage</span>
                <span className="mono muted">{account.usage.period_ym}</span>
              </div>
              {isPro ? (
                <>
                  <UsageMeter
                    label="Full AI Reports"
                    used={account.usage.pro_reports_used}
                    limit={account.limits.monthly_reports}
                  />
                  <UsageMeter
                    label="Chart Q&A Messages"
                    used={account.usage.ask_messages_used}
                    limit={account.limits.monthly_asks}
                  />
                  <UsageMeter label="Cloud Vault Charts" used={account.vault_count} limit={null} />
                </>
              ) : (
                <>
                  <UsageMeter
                    label="Free Digest Previews (Sec 1)"
                    used={account.usage.free_previews_used}
                    limit={account.limits.monthly_previews}
                  />
                  <UsageMeter
                    label="Chart Q&A Messages"
                    used={account.usage.ask_messages_used}
                    limit={account.limits.monthly_asks}
                  />
                  <UsageMeter
                    label="Cloud Vault Charts"
                    used={account.vault_count}
                    limit={account.limits.max_vault_charts}
                  />
                </>
              )}

              {(account.user.report_credits > 0 || account.user.ask_credits > 0) && (
                <div className="auth-credits-row mono">
                  <span>Report Credits: {account.user.report_credits}</span>
                  <span>Q&amp;A Credits: {account.user.ask_credits}</span>
                </div>
              )}
            </div>

            {isPro ? (
              <>
                <div className="billing-sub-box">
                  <div className="billing-sub-head">
                    <strong>Natalis Pro Active</strong>
                    {activeSub && (
                      <span className="mono muted">
                        {activeSub.status}
                        {periodEndDate ? ` · until ${periodEndDate}` : ''}
                      </span>
                    )}
                  </div>
                  <div className="billing-sub-actions">
                    {hasPortal && (
                      <button
                        type="button"
                        className="btn-gold-outline billing-plan-cta"
                        disabled={portalBusy}
                        onClick={() => void handleOpenPortal()}
                      >
                        {portalBusy ? 'Opening Portal…' : 'Manage Billing & Invoices ↗'}
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn-chip"
                      disabled={refreshing}
                      onClick={() => void handleRefreshStatus()}
                    >
                      {refreshing ? 'Refreshing…' : 'Refresh Plan Status'}
                    </button>
                  </div>
                </div>

                <div className="alerts-box">
                  <div className="alerts-head">
                    <strong>Weekly Peak Transit Alerts (&le; 1.0&deg;)</strong>
                    <span className="tier-badge tier-badge-pro">PRO</span>
                  </div>
                  <label className="checkbox-inline alerts-toggle">
                    <input
                      type="checkbox"
                      disabled={alertBusy}
                      checked={Boolean(alerts?.pref.enabled)}
                      onChange={(e) => {
                        const chosenChart =
                          alerts?.pref.saved_chart_id ?? vaultCharts[0]?.id ?? null;
                        void handleSaveAlerts(e.target.checked, chosenChart);
                      }}
                    />
                    Email me exact (&le; 1.0&deg;) transits every week
                  </label>

                  {vaultCharts.length > 0 ? (
                    <div className="field">
                      <label htmlFor="alert-chart-select">Chart to Monitor</label>
                      <select
                        id="alert-chart-select"
                        disabled={alertBusy}
                        value={alerts?.pref.saved_chart_id ?? vaultCharts[0]?.id ?? ''}
                        onChange={(e) =>
                          void handleSaveAlerts(
                            Boolean(alerts?.pref.enabled),
                            e.target.value || null,
                          )
                        }
                      >
                        {vaultCharts.map((c) => (
                          <option key={c.id} value={c.id}>
                            {c.label}
                          </option>
                        ))}
                      </select>
                    </div>
                  ) : (
                    <p className="muted alerts-hint">
                      Save a chart in your Cloud Vault to scan weekly peak transits.
                    </p>
                  )}

                  {alerts && alerts.peak_transits.length > 0 && (
                    <ul className="alerts-hit-list">
                      {alerts.peak_transits.slice(0, 5).map((hit, idx) => (
                        <li key={`${hit.date}-${hit.transit_body}-${hit.natal_point}-${idx}`}>
                          <span className="mono muted">{hit.date}</span>{' '}
                          <strong>
                            {hit.transit_body} {hit.aspect} {hit.natal_point}
                          </strong>{' '}
                          <span className="mono">({hit.orb.toFixed(2)}°)</span>
                        </li>
                      ))}
                    </ul>
                  )}

                  <div className="billing-sub-actions">
                    <button
                      type="button"
                      className="btn-chip"
                      disabled={alertBusy || vaultCharts.length === 0}
                      onClick={() => void handleSendTestDigest()}
                    >
                      {alertBusy ? 'Working…' : 'Send Test Digest'}
                    </button>
                  </div>
                  {alertStatusMsg && (
                    <p className="alerts-status muted" role="status">
                      {alertStatusMsg}
                    </p>
                  )}
                </div>
              </>
            ) : (
              <div className="auth-upgrade-card">
                <div className="billing-upgrade-head">
                  <div className="auth-upgrade-title">Upgrade to Natalis Pro</div>
                  <button
                    type="button"
                    className="btn-chip"
                    disabled={refreshing}
                    onClick={() => void handleRefreshStatus()}
                  >
                    {refreshing ? 'Refreshing…' : 'Refresh Plan Status'}
                  </button>
                </div>

                <div className="billing-plan-list">
                  {(billing?.plans ?? [
                    {
                      id: 'pro_monthly',
                      name: 'Natalis Pro Monthly',
                      price_label: '$9.99 / mo',
                      badge: 'Most Popular',
                      description:
                        '60 full AI readings/mo, 200 chart Q&As/mo, all 6 engines, unlimited Cloud Vault.',
                      available: false,
                    },
                    {
                      id: 'pro_yearly',
                      name: 'Natalis Pro Yearly',
                      price_label: '$79 / yr',
                      badge: 'Save 34%',
                      description: 'Everything in Pro Monthly billed annually ($6.58/mo effective).',
                      available: false,
                    },
                    {
                      id: 'chart_pass',
                      name: 'One-Time Chart Pass',
                      price_label: '$4.99 once',
                      badge: 'No Subscription',
                      description:
                        '3 full Deep Dive reports + 25 grounded Q&A credits that never expire.',
                      available: false,
                    },
                  ]).map((plan) => (
                    <div key={plan.id} className="billing-plan-card">
                      <div className="billing-plan-head">
                        <span className="billing-plan-name">{plan.name}</span>
                        <span className="billing-plan-badge">{plan.badge}</span>
                      </div>
                      <div className="billing-plan-price mono">{plan.price_label}</div>
                      <p className="billing-plan-desc">{plan.description}</p>
                      {plan.available ? (
                        <button
                          type="button"
                          disabled={checkoutBusyPlan !== null}
                          onClick={() => void handleStartCheckout(plan.id)}
                          className={
                            plan.id === 'pro_monthly'
                              ? 'btn-gold-solid billing-plan-cta'
                              : 'btn-gold-outline billing-plan-cta'
                          }
                        >
                          {checkoutBusyPlan === plan.id
                            ? 'Opening Checkout…'
                            : `Choose ${plan.id === 'chart_pass' ? 'Chart Pass' : plan.id === 'pro_yearly' ? 'Yearly' : 'Monthly'} ↗`}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn-gold-outline billing-plan-cta"
                          disabled
                        >
                          Checkout Not Configured Yet
                        </button>
                      )}
                    </div>
                  ))}
                </div>
                <p className="billing-mor-note muted">
                  Pro also unlocks Weekly Peak Transit (&le; 1.0&deg;) email alerts. Payments &amp;
                  taxes handled by Dodo Payments.
                </p>
              </div>
            )}

            <div className="delete-account-box">
              {!confirmDeleteOpen ? (
                <div className="delete-account-row">
                  <span className="muted">Permanently erase your account &amp; Cloud Vault</span>
                  <button
                    type="button"
                    className="btn-chip delete-account-trigger"
                    disabled={submitting}
                    onClick={() => setConfirmDeleteOpen(true)}
                  >
                    Delete Account
                  </button>
                </div>
              ) : (
                <div className="delete-account-confirm">
                  <p className="muted">
                    This permanently deletes your profile, saved Cloud Vault charts, and transit
                    alert settings.{' '}
                    {isPro && (
                      <strong>
                        Cancel your active Dodo Payments subscription first via Manage Billing.
                      </strong>
                    )}
                  </p>
                  <div className="delete-account-actions">
                    <button
                      type="button"
                      className="btn-danger"
                      disabled={submitting}
                      onClick={() => void handleDeleteAccount()}
                    >
                      {submitting ? 'Deleting…' : 'Confirm Permanent Delete'}
                    </button>
                    <button
                      type="button"
                      className="btn-chip"
                      disabled={submitting}
                      onClick={() => setConfirmDeleteOpen(false)}
                    >
                      Cancel
                    </button>
                  </div>
                </div>
              )}
            </div>

            {errorMsg && (
              <div className="alert alert-danger" role="alert">
                {errorMsg}
              </div>
            )}

            <div className="auth-modal-footer">
              <button
                type="button"
                className="btn-secondary"
                disabled={submitting}
                onClick={() => void handleLogout()}
              >
                {submitting ? 'Signing Out…' : 'Sign Out'}
              </button>
              <button type="button" className="btn-chip" onClick={onClose}>
                Done
              </button>
            </div>
          </div>
        ) : (
          <>
            {!googleOnlyMode && (
              <div className="segmented-toggle auth-tabs" role="tablist" aria-label="Authentication mode">
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab === 'login'}
                  className={tab === 'login' ? 'segmented-btn segmented-btn-active' : 'segmented-btn'}
                  onClick={() => {
                    setTab('login');
                    setErrorMsg(null);
                  }}
                >
                  Sign In
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab === 'register'}
                  className={
                    tab === 'register' ? 'segmented-btn segmented-btn-active' : 'segmented-btn'
                  }
                  onClick={() => {
                    setTab('register');
                    setErrorMsg(null);
                  }}
                >
                  Create Free Account
                </button>
              </div>
            )}

            <form className="auth-form" onSubmit={(e) => void handleSubmit(e)} noValidate>
              {authConfig?.google_oauth_enabled && (
                <>
                  <button
                    type="button"
                    className="btn-google-oauth"
                    disabled={submitting}
                    onClick={handleGoogleSignIn}
                  >
                    <svg
                      width="18"
                      height="18"
                      viewBox="0 0 24 24"
                      aria-hidden="true"
                      focusable="false"
                    >
                      <path
                        fill="#4285F4"
                        d="M23.52 12.27c0-.85-.08-1.68-.22-2.48H12v4.69h6.46a5.52 5.52 0 0 1-2.39 3.62v3h3.87c2.26-2.08 3.58-5.15 3.58-8.83z"
                      />
                      <path
                        fill="#34A853"
                        d="M12 24c3.24 0 5.96-1.07 7.95-2.9l-3.87-3c-1.07.72-2.44 1.15-4.08 1.15-3.14 0-5.8-2.12-6.75-4.97H1.25v3.1A12 12 0 0 0 12 24z"
                      />
                      <path
                        fill="#FBBC05"
                        d="M5.25 14.28a7.2 7.2 0 0 1 0-4.56v-3.1H1.25a12 12 0 0 0 0 10.76l4-3.1z"
                      />
                      <path
                        fill="#EA4335"
                        d="M12 4.75c1.76 0 3.34.6 4.58 1.79l3.44-3.44C17.95 1.19 15.23 0 12 0A12 12 0 0 0 1.25 6.62l4 3.1C6.2 6.87 8.86 4.75 12 4.75z"
                      />
                    </svg>
                    <span>Continue with Google</span>
                  </button>
                  {(googleOnlyMode || effectiveTab === 'login') && (
                    <p className="auth-google-caption muted">
                      {googleOnlyMode
                        ? 'Sign in or create a verified free account with Google. By continuing, you confirm you are 18+ and accept our '
                        : 'New Google sign-ins confirm you are 18+ and accept our '}
                      <a href="/legal/terms" target="_blank" rel="noreferrer">
                        Terms
                      </a>{' '}
                      &amp;{' '}
                      <a href="/legal/privacy" target="_blank" rel="noreferrer">
                        Privacy Policy
                      </a>
                      .
                    </p>
                  )}
                  {!googleOnlyMode && (
                    <div className="auth-divider" aria-hidden="true">
                      <span>or continue with email</span>
                    </div>
                  )}
                </>
              )}

              {googleOnlyMode && !showPasswordLogin && (
                <>
                  {errorMsg && (
                    <div className="alert alert-danger" role="alert">
                      {errorMsg}
                    </div>
                  )}
                  <button
                    type="button"
                    className="auth-legacy-login-toggle"
                    onClick={() => {
                      setShowPasswordLogin(true);
                      setErrorMsg(null);
                    }}
                  >
                    Have an existing email &amp; password account? Sign in
                  </button>
                </>
              )}

              {(!googleOnlyMode || showPasswordLogin) && (
                <>
                  {googleOnlyMode && (
                    <div className="auth-divider" aria-hidden="true">
                      <span>existing account sign in</span>
                    </div>
                  )}

                  {effectiveTab === 'register' && (
                    <div className="field">
                      <label htmlFor="auth-display-name">Display Name (Optional)</label>
                      <input
                        id="auth-display-name"
                        type="text"
                        autoComplete="name"
                        placeholder="e.g. Hannah"
                        value={displayName}
                        onChange={(e) => setDisplayName(e.target.value)}
                      />
                    </div>
                  )}

                  <div className="field">
                    <label htmlFor="auth-email">Email Address</label>
                    <input
                      id="auth-email"
                      type="email"
                      autoComplete="email"
                      placeholder="you@example.com"
                      value={email}
                      onChange={(e) => setEmail(e.target.value)}
                      required
                    />
                  </div>

                  <div className="field">
                    <label htmlFor="auth-password">
                      Password{' '}
                      {effectiveTab === 'register' && (
                        <span className="muted">(min. 8 characters)</span>
                      )}
                    </label>
                    <input
                      id="auth-password"
                      type="password"
                      autoComplete={
                        effectiveTab === 'register' ? 'new-password' : 'current-password'
                      }
                      placeholder="••••••••"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      required
                    />
                  </div>

                  {effectiveTab === 'register' && (
                    <label className="auth-clickwrap">
                      <input
                        type="checkbox"
                        checked={acceptTerms}
                        onChange={(e) => setAcceptTerms(e.target.checked)}
                      />
                      <span>
                        I confirm I am at least 18 years old and agree to the{' '}
                        <a href="/legal/terms" target="_blank" rel="noreferrer">
                          Terms of Service
                        </a>
                        ,{' '}
                        <a href="/legal/privacy" target="_blank" rel="noreferrer">
                          Privacy Policy
                        </a>
                        , and{' '}
                        <a href="/legal/disclaimer" target="_blank" rel="noreferrer">
                          Disclaimer
                        </a>
                        .
                      </span>
                    </label>
                  )}

                  {effectiveTab === 'register' &&
                    authConfig?.turnstile_enabled &&
                    authConfig.turnstile_site_key && (
                      <TurnstileWidget
                        siteKey={authConfig.turnstile_site_key}
                        resetKey={turnstileResetKey}
                        onToken={setTurnstileToken}
                      />
                    )}

                  {errorMsg && (
                    <div className="alert alert-danger" role="alert">
                      {errorMsg}
                    </div>
                  )}

                  <button
                    type="submit"
                    className="btn-gold-solid auth-full-btn"
                    disabled={submitting}
                  >
                    {submitting
                      ? effectiveTab === 'register'
                        ? 'Creating Account…'
                        : 'Signing In…'
                      : effectiveTab === 'register'
                        ? 'Create Free Account'
                        : 'Sign In'}
                  </button>
                </>
              )}
            </form>

            <p className="auth-free-note muted">
              Free account includes 1 monthly Visual Digest preview, 2 chart Q&amp;As/month, and 2
              Cloud Vault charts.
            </p>
          </>
        )}
      </div>
    </div>
  );
}
