// SPDX-License-Identifier: AGPL-3.0-or-later

import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BillingPlansResponse, MeResponse } from '../types/chart';
import { AuthModal } from './AuthModal';

const FREE_ACCOUNT: MeResponse = {
  user: {
    id: 'user-1',
    email: 'stargazer@example.com',
    display_name: 'Stargazer',
    tier: 'free',
    report_credits: 0,
    ask_credits: 0,
    email_verified: true,
  },
  usage: {
    period_ym: '2026-12',
    free_previews_used: 1,
    pro_reports_used: 0,
    ask_messages_used: 1,
  },
  limits: {
    monthly_previews: 1,
    monthly_reports: 0,
    monthly_asks: 2,
    max_vault_charts: 2,
  },
  vault_count: 1,
};

const SAMPLE_PLANS: BillingPlansResponse = {
  configured: true,
  has_billing_portal: false,
  customer_portal_url: null,
  subscription: null,
  plans: [
    {
      id: 'pro_monthly',
      name: 'Natalis Pro Monthly',
      price_label: '$9.99 / mo',
      badge: 'Most Popular',
      description: '60 full AI readings/mo, 200 chart Q&As/mo, unlimited Cloud Vault.',
      available: true,
    },
    {
      id: 'pro_yearly',
      name: 'Natalis Pro Yearly',
      price_label: '$79 / yr',
      badge: 'Save 34%',
      description: 'Everything in Pro Monthly billed annually.',
      available: true,
    },
    {
      id: 'chart_pass',
      name: 'One-Time Chart Pass',
      price_label: '$4.99 once',
      badge: 'No Subscription',
      description: '3 full Deep Dive reports + 25 Q&A credits.',
      available: true,
    },
  ],
};

function mockPlansFetch(
  plans: BillingPlansResponse = SAMPLE_PLANS,
  authConfig: {
    turnstile_enabled: boolean;
    turnstile_site_key: string | null;
    google_oauth_enabled?: boolean;
    email_verification_required?: boolean;
    allow_password_signup?: boolean;
  } = {
    turnstile_enabled: false,
    turnstile_site_key: null,
    google_oauth_enabled: false,
    email_verification_required: false,
    allow_password_signup: true,
  },
) {
  return vi.fn().mockImplementation((url: string, init?: RequestInit) => {
    if (url.includes('/api/v1/auth/config')) {
      return Promise.resolve(
        new Response(
          JSON.stringify({
            google_oauth_enabled: false,
            email_verification_required: false,
            allow_password_signup: true,
            ...authConfig,
          }),
          {
            status: 200,
            headers: { 'Content-Type': 'application/json' },
          },
        ),
      );
    }
    if (url.includes('/api/v1/billing/plans')) {
      return Promise.resolve(
        new Response(JSON.stringify(plans), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }
    if (url.includes('/api/v1/billing/checkout') && init?.method === 'POST') {
      return Promise.resolve(
        new Response(
          JSON.stringify({ checkout_url: 'https://test.checkout.dodopayments.com/session/cks_123' }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
      );
    }
    if (url.includes('/api/v1/billing/portal') && init?.method === 'POST') {
      return Promise.resolve(
        new Response(
          JSON.stringify({ customer_portal_url: 'https://customer.dodopayments.com/portal/tok-xyz' }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
      );
    }
    if (url.includes('/api/v1/auth/verify-email') && init?.method === 'POST') {
      return Promise.resolve(
        new Response(JSON.stringify({ ok: true, email_verified: true }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }
    if (url.includes('/api/v1/auth/resend-verification') && init?.method === 'POST') {
      return Promise.resolve(
        new Response(JSON.stringify({ ok: true, sent: true }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }
    if (url.includes('/api/v1/auth/register') && init?.method === 'POST') {
      return Promise.resolve(
        new Response(
          JSON.stringify({
            user: FREE_ACCOUNT.user,
            token: 'tok-123',
            usage: FREE_ACCOUNT.usage,
            limits: FREE_ACCOUNT.limits,
          }),
          { status: 201, headers: { 'Content-Type': 'application/json' } },
        ),
      );
    }
    if (url.includes('/api/v1/auth/logout') && init?.method === 'POST') {
      return Promise.resolve(
        new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }
    if (url.includes('/api/v1/auth/me') && init?.method === 'DELETE') {
      return Promise.resolve(
        new Response(JSON.stringify({ ok: true, deleted: true }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }
    if (url.includes('/api/v1/alerts/transits')) {
      return Promise.resolve(
        new Response(
          JSON.stringify({
            pref: { enabled: false, saved_chart_id: null, timezone: 'UTC', last_sent_at: null },
            email_configured: false,
            chart_label: null,
            peak_transits: [],
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
      );
    }
    if (url.includes('/api/v1/vault/charts')) {
      return Promise.resolve(
        new Response(JSON.stringify({ charts: [], count: 0, max_charts: null }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      );
    }
    return Promise.reject(new Error(`Unexpected fetch: ${url}`));
  });
}

describe('AuthModal', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('switches between Sign In and Create Free Account and submits registration', async () => {
    const user = userEvent.setup();
    const fetchMock = mockPlansFetch();
    vi.stubGlobal('fetch', fetchMock);

    const onAuthSuccess = vi.fn();
    const onClose = vi.fn();

    render(
      <AuthModal
        open
        initialTab="login"
        account={null}
        onClose={onClose}
        onAuthSuccess={onAuthSuccess}
        onSignedOut={vi.fn()}
      />,
    );

    expect(screen.queryByLabelText(/Display Name/i)).not.toBeInTheDocument();
    await user.click(screen.getByRole('tab', { name: 'Create Free Account' }));

    await user.type(screen.getByLabelText(/Display Name/i), 'Stargazer');
    await user.type(screen.getByLabelText(/Email Address/i), 'stargazer@example.com');
    await user.type(screen.getByLabelText(/Password/i), 'supersecret1');
    await user.click(screen.getByRole('button', { name: 'Create Free Account' }));
    expect(
      await screen.findByText(/Please accept the Terms of Service/i),
    ).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalledWith('/api/v1/auth/register', expect.anything());

    await user.click(screen.getByRole('checkbox', { name: /at least 18 years old/i }));
    await user.click(screen.getByRole('button', { name: 'Create Free Account' }));

    await waitFor(() => {
      expect(onAuthSuccess).toHaveBeenCalledTimes(1);
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    expect(fetchMock).toHaveBeenCalledWith(
      '/api/v1/auth/register',
      expect.objectContaining({
        method: 'POST',
        credentials: 'include',
      }),
    );
  });

  it('shows tier badge, monthly usage meters, Dodo Payments checkout buttons, and signs out cleanly', async () => {
    const user = userEvent.setup();
    const fetchMock = mockPlansFetch();
    vi.stubGlobal('fetch', fetchMock);

    const onSignedOut = vi.fn();
    const onClose = vi.fn();
    const onExternalRedirect = vi.fn();

    render(
      <AuthModal
        open
        initialTab="login"
        account={FREE_ACCOUNT}
        onClose={onClose}
        onAuthSuccess={vi.fn()}
        onSignedOut={onSignedOut}
        onExternalRedirect={onExternalRedirect}
      />,
    );

    expect(screen.getByText('FREE')).toBeInTheDocument();
    expect(screen.getByText('Free Digest Previews (Sec 1)')).toBeInTheDocument();
    expect(screen.getByText('1 / 1')).toBeInTheDocument();
    expect(screen.getByText('Chart Q&A Messages')).toBeInTheDocument();
    expect(screen.getAllByText('1 / 2')).toHaveLength(2);
    expect(screen.getByText('Cloud Vault Charts')).toBeInTheDocument();

    const monthlyBtn = await screen.findByRole('button', { name: /Choose Monthly/i });
    expect(screen.getByRole('button', { name: /Choose Yearly/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Choose Chart Pass/i })).toBeInTheDocument();

    await user.click(monthlyBtn);
    await waitFor(() => {
      expect(onExternalRedirect).toHaveBeenCalledWith('https://test.checkout.dodopayments.com/session/cks_123');
    });
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/v1/billing/checkout',
      expect.objectContaining({
        method: 'POST',
        credentials: 'include',
        body: JSON.stringify({ plan: 'pro_monthly' }),
      }),
    );

    await user.click(screen.getByRole('button', { name: 'Sign Out' }));

    await waitFor(() => {
      expect(onSignedOut).toHaveBeenCalledTimes(1);
      expect(onClose).toHaveBeenCalledTimes(1);
    });
  });

  it('opens dynamic Dodo Payments billing portal for active Pro subscribers', async () => {
    const user = userEvent.setup();
    const fetchMock = mockPlansFetch({
      configured: true,
      has_billing_portal: true,
      customer_portal_url: null,
      subscription: {
        plan: 'pro_monthly',
        status: 'active',
        current_period_end: '2027-01-31T00:00:00Z',
        customer_portal_url: '',
      },
      plans: SAMPLE_PLANS.plans,
    });
    vi.stubGlobal('fetch', fetchMock);
    const onExternalRedirect = vi.fn();

    render(
      <AuthModal
        open
        initialTab="login"
        account={{
          ...FREE_ACCOUNT,
          user: { ...FREE_ACCOUNT.user, tier: 'pro' },
          limits: {
            monthly_previews: 0,
            monthly_reports: 60,
            monthly_asks: 200,
            max_vault_charts: null,
          },
        }}
        onClose={vi.fn()}
        onAuthSuccess={vi.fn()}
        onSignedOut={vi.fn()}
        onExternalRedirect={onExternalRedirect}
      />,
    );

    expect(screen.getAllByText('PRO').length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText(/Weekly Peak Transit Alerts/i)).toBeInTheDocument();
    const portalBtn = await screen.findByRole('button', { name: /Manage Billing/i });
    await user.click(portalBtn);

    await waitFor(() => {
      expect(onExternalRedirect).toHaveBeenCalledWith('https://customer.dodopayments.com/portal/tok-xyz');
    });
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/v1/billing/portal',
      expect.objectContaining({
        method: 'POST',
        credentials: 'include',
      }),
    );
  });

  it('blocks registration when Turnstile is enabled and no verification token is present', async () => {
    const user = userEvent.setup();
    const fetchMock = mockPlansFetch(SAMPLE_PLANS, {
      turnstile_enabled: true,
      turnstile_site_key: '0x4AAAAAA-test-key',
    });
    vi.stubGlobal('fetch', fetchMock);

    render(
      <AuthModal
        open
        initialTab="register"
        account={null}
        onClose={vi.fn()}
        onAuthSuccess={vi.fn()}
        onSignedOut={vi.fn()}
      />,
    );

    expect(await screen.findByLabelText('Human verification')).toBeInTheDocument();

    await user.type(screen.getByLabelText(/Email Address/i), 'bot@example.com');
    await user.type(screen.getByLabelText(/Password/i), 'supersecret1');
    await user.click(screen.getByRole('checkbox', { name: /at least 18 years old/i }));
    await user.click(screen.getByRole('button', { name: 'Create Free Account' }));

    expect(
      await screen.findByText('Please complete the human verification check.'),
    ).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalledWith(
      '/api/v1/auth/register',
      expect.anything(),
    );
  });

  it('supports two-step permanent account deletion via DELETE /api/v1/auth/me', async () => {
    const user = userEvent.setup();
    const fetchMock = mockPlansFetch();
    vi.stubGlobal('fetch', fetchMock);
    const onSignedOut = vi.fn();
    const onClose = vi.fn();

    render(
      <AuthModal
        open
        initialTab="login"
        account={FREE_ACCOUNT}
        onClose={onClose}
        onAuthSuccess={vi.fn()}
        onSignedOut={onSignedOut}
      />,
    );

    await user.click(screen.getByRole('button', { name: 'Delete Account' }));
    expect(screen.getByRole('button', { name: 'Confirm Permanent Delete' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Confirm Permanent Delete' }));

    await waitFor(() => {
      expect(onSignedOut).toHaveBeenCalledTimes(1);
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/v1/auth/me',
      expect.objectContaining({
        method: 'DELETE',
        credentials: 'include',
      }),
    );
  });

  it('shows Continue with Google button when Google OAuth is enabled', async () => {
    const user = userEvent.setup();
    vi.stubGlobal(
      'fetch',
      mockPlansFetch(SAMPLE_PLANS, {
        turnstile_enabled: false,
        turnstile_site_key: null,
        google_oauth_enabled: true,
        email_verification_required: true,
      }),
    );
    const onExternalRedirect = vi.fn();

    render(
      <AuthModal
        open
        initialTab="login"
        account={null}
        onClose={vi.fn()}
        onAuthSuccess={vi.fn()}
        onSignedOut={vi.fn()}
        onExternalRedirect={onExternalRedirect}
      />,
    );

    const googleBtn = await screen.findByRole('button', { name: /Continue with Google/i });
    await user.click(googleBtn);
    expect(onExternalRedirect).toHaveBeenCalledWith('/api/v1/auth/google/start');
  });

  it('renders 6-digit email verification code form for unverified accounts', async () => {
    const user = userEvent.setup();
    const fetchMock = mockPlansFetch();
    vi.stubGlobal('fetch', fetchMock);
    const onRefreshAccount = vi.fn();

    render(
      <AuthModal
        open
        initialTab="login"
        account={{
          ...FREE_ACCOUNT,
          user: { ...FREE_ACCOUNT.user, email_verified: false },
        }}
        onClose={vi.fn()}
        onAuthSuccess={vi.fn()}
        onSignedOut={vi.fn()}
        onRefreshAccount={onRefreshAccount}
      />,
    );

    expect(screen.getByText('Verify Your Email')).toBeInTheDocument();
    await user.type(screen.getByLabelText('Verification code'), '123456');
    await user.click(screen.getByRole('button', { name: 'Verify Code' }));

    await waitFor(() => {
      expect(onRefreshAccount).toHaveBeenCalledTimes(1);
    });
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/v1/auth/verify-email',
      expect.objectContaining({
        method: 'POST',
        credentials: 'include',
        body: JSON.stringify({ code: '123456' }),
      }),
    );
  });

  it('hides email signup form in Google-only mode and allows toggling legacy sign-in', async () => {
    const user = userEvent.setup();
    vi.stubGlobal(
      'fetch',
      mockPlansFetch(SAMPLE_PLANS, {
        turnstile_enabled: false,
        turnstile_site_key: null,
        google_oauth_enabled: true,
        email_verification_required: false,
        allow_password_signup: false,
      }),
    );

    render(
      <AuthModal
        open
        initialTab="register"
        account={null}
        onClose={vi.fn()}
        onAuthSuccess={vi.fn()}
        onSignedOut={vi.fn()}
      />,
    );

    expect(await screen.findByRole('button', { name: /Continue with Google/i })).toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Create Free Account' })).not.toBeInTheDocument();
    expect(screen.queryByLabelText(/Email Address/i)).not.toBeInTheDocument();

    await user.click(
      screen.getByRole('button', { name: /Have an existing email & password account\? Sign in/i }),
    );
    expect(screen.getByLabelText(/Email Address/i)).toBeInTheDocument();
    expect(screen.queryByLabelText(/Display Name/i)).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign In' })).toBeInTheDocument();
  });
});
