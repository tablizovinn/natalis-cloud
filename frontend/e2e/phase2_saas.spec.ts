// SPDX-License-Identifier: AGPL-3.0-or-later

import { createHmac } from 'node:crypto';
import { expect, test, type Page } from '@playwright/test';

const MOCK_STATS_URL = process.env.MOCK_OPENROUTER_STATS_URL ?? 'http://127.0.0.1:18089/stats';
const E2E_WEBHOOK_SECRET =
  process.env.E2E_WEBHOOK_SECRET ?? 'whsec_ZDJlLWRvZG8td2ViaG9vay1zZWNyZXQtMDEyMzQ1Njc4OQ==';

async function selectBenchmarkPreset(page: Page, presetName: string) {
  await page.getByRole('button', { name: /Benchmarks/i }).click();
  await page.getByRole('menuitem', { name: new RegExp(presetName, 'i') }).click();
}

async function fetchMockRequestCount(): Promise<number> {
  const resp = await fetch(MOCK_STATS_URL);
  expect(resp.ok).toBe(true);
  const data = (await resp.json()) as { requests: number };
  return data.requests;
}

test.describe('Natalis Cloud Phase 2 SaaS E2E (Auth, Cloud Vault, Quotas, Cache & Markdown)', () => {
  test('enforces guest auth gate, registers account with cookie persistence, enforces vault & AI quotas, replays cache at $0, renders Markdown tables, and signs out cleanly', async ({
    page,
  }) => {
    test.setTimeout(60_000);
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => pageErrors.push(err.message));

    const uniqueEmail = `e2e-${Date.now()}-${Math.floor(Math.random() * 100000)}@example.com`;
    const displayName = 'E2E Stargazer';
    const password = 'TestPassword123!';

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // 1. Guest mode, Cloud AI copy, and 401 Auth Gate
    await expect(page.locator('.subtitle')).toHaveText('Swiss Ephemeris · Cloud AI');
    await expect(page.locator('.account-pill')).toContainText('Sign In / Free Account');
    const bodyText = await page.locator('body').innerText();
    expect(bodyText).not.toContain('Local GPU');
    expect(bodyText).not.toContain('llama-server.exe');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page.locator('.card-ai-elevated').getByRole('button', { name: 'Explain Full Chart' }).click();
    const authGate = page.locator('.card-ai-elevated .saas-gate-banner');
    await expect(authGate).toContainText('Sign in required');
    await expect(authGate.getByRole('button', { name: 'Create Free Account' })).toBeVisible();

    // 2. Account registration & HttpOnly cookie persistence across reload
    await authGate.getByRole('button', { name: 'Create Free Account' }).click();
    const authDialog = page.getByRole('dialog');
    await expect(authDialog).toBeVisible();
    await authDialog.getByLabel(/Display Name/i).fill(displayName);
    await authDialog.getByLabel(/Email Address/i).fill(uniqueEmail);
    await authDialog.getByLabel(/Password/i).fill(password);
    await authDialog.getByRole('checkbox', { name: /at least 18 years old/i }).click();
    await authDialog.getByRole('button', { name: 'Create Free Account' }).click();

    await expect(authDialog).toHaveCount(0);
    await expect(page.locator('.account-pill')).toContainText('FREE');
    await expect(page.locator('.account-pill')).toContainText(displayName);

    await page.reload();
    await expect(page.locator('.account-pill')).toContainText('FREE');
    await expect(page.locator('.account-pill')).toContainText(displayName);

    // 3. Cloud Vault sync & Free 2-chart limit
    await expect(page.locator('.vault-cloud-tag')).toHaveText('Cloud 0/2');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: '+ Save' }).click();
    await page.getByLabel('Saved chart name').fill('Cloud Chart 1');
    await page.locator('.vault-save-row').getByRole('button', { name: 'Save' }).click();
    await expect(page.locator('.vault-cloud-tag')).toHaveText('Cloud 1/2');

    await selectBenchmarkPreset(page, '1962 Aquarius Stellium');
    await page.getByRole('button', { name: '+ Save' }).click();
    await page.getByLabel('Saved chart name').fill('Cloud Chart 2');
    await page.locator('.vault-save-row').getByRole('button', { name: 'Save' }).click();
    await expect(page.locator('.vault-cloud-tag')).toHaveText('Cloud 2/2');

    await page.reload();
    await expect(page.locator('.vault-chip-load', { hasText: 'Cloud Chart 1' })).toBeVisible();
    await expect(page.locator('.vault-chip-load', { hasText: 'Cloud Chart 2' })).toBeVisible();

    await selectBenchmarkPreset(page, 'Arctic Tromsø');
    await page.getByRole('button', { name: '+ Save' }).click();
    await page.getByLabel('Saved chart name').fill('Cloud Chart 3');
    await page.locator('.vault-save-row').getByRole('button', { name: 'Save' }).click();
    const vaultErr = page.locator('.vault-feedback-err');
    await expect(vaultErr).toContainText(/limit reached/i);
    await expect(vaultErr.getByRole('button', { name: 'Upgrade to Pro' })).toBeVisible();
    await page.locator('.vault-save-row').getByRole('button', { name: 'Cancel' }).click();

    await page.getByRole('button', { name: 'Delete saved chart Cloud Chart 2' }).click();
    await expect(page.locator('.vault-cloud-tag')).toHaveText('Cloud 1/2');

    // Load Cloud Chart 1 (J2000 London) and open AI Reading tab
    await page.locator('.vault-chip-load', { hasText: 'Cloud Chart 1' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();
    await page
      .getByRole('tablist', { name: 'Chart sections' })
      .getByRole('tab', { name: 'AI Reading' })
      .click();

    // 4. Free paywall (403 pro_required) -> Free Digest Preview Sec 1 -> Rich Markdown -> Cache Replay
    await page.locator('.card-ai-full').getByRole('button', { name: 'Explain Full Chart' }).click();
    const proGate = page.locator('.card-ai-full .saas-gate-banner');
    await expect(proGate).toContainText('Natalis Pro Feature');
    await expect(proGate.getByRole('button', { name: /View Pro Plans/i })).toBeVisible();
    await expect(
      proGate.getByRole('button', { name: 'Try Free Digest Preview (Sec 1)' }),
    ).toBeVisible();

    const requestsBeforePreview = await fetchMockRequestCount();
    await proGate.getByRole('button', { name: 'Try Free Digest Preview (Sec 1)' }).click();
    await expect(page.locator('.card-ai-full .alert-success')).toContainText(/Completed 1 section/i);
    const requestsAfterPreview = await fetchMockRequestCount();
    expect(requestsAfterPreview).toBe(requestsBeforePreview + 1);

    // Verify rendered Markdown table, hr, heading, and zero raw tokens
    const prose = page.locator('#reading-section-core_identity .md-prose');
    await expect(prose.locator('h2.md-h1')).toContainText('Core Identity');
    await expect(prose.locator('h4')).toContainText('Synthesis');
    await expect(prose.locator('hr.md-hr')).toHaveCount(1);
    await expect(prose.locator('table.md-table')).toBeVisible();
    await expect(prose.locator('table.md-table th', { hasText: 'Placement' })).toBeVisible();
    await expect(prose.locator('table.md-table td', { hasText: 'Grounded' })).toBeVisible();
    const renderedProse = await prose.innerText();
    expect(renderedProse).not.toContain('###');
    expect(renderedProse).not.toContain('| ---');

    // Confirm usage updated to 1 / 1 in Account modal
    await page.locator('.account-pill').click();
    await expect(page.getByRole('dialog')).toContainText('Free Digest Previews (Sec 1)');
    await expect(page.getByRole('dialog')).toContainText('1 / 1');
    await page.getByRole('button', { name: 'Done' }).click();

    // Re-run exact same Section 1 Digest reading -> hits reading_cache ($0, 0 new upstream calls)
    await page.getByRole('button', { name: /Regenerate Section/i }).click();
    await expect(page.locator('#reading-section-core_identity .pill-state-done')).toHaveText('Complete');
    await expect(prose.locator('table.md-table')).toBeVisible();
    const requestsAfterCacheHit = await fetchMockRequestCount();
    expect(requestsAfterCacheHit).toBe(requestsAfterPreview);

    // Switch to a different chart (1962 Aquarius Stellium) and confirm exhausted preview quota -> 402
    await page.getByRole('button', { name: /Edit ▾/i }).click();
    await page.locator('.birth-summary-editor').getByRole('button', { name: /Benchmarks/i }).click();
    await page.getByRole('menuitem', { name: /1962 Aquarius Stellium/i }).click();
    await page
      .locator('.birth-summary-editor')
      .getByRole('button', { name: 'Calculate Natal Chart' })
      .click();
    await page
      .getByRole('tablist', { name: 'Chart sections' })
      .getByRole('tab', { name: 'AI Reading' })
      .click();
    await page.getByRole('button', { name: 'Visual Digest' }).click();
    await page.getByRole('button', { name: /Regenerate Section/i }).click();
    await expect(page.locator('.card-ai-full .saas-gate-banner')).toContainText(
      /Natalis Pro Feature|Monthly Quota Reached/i,
    );

    // 5. Grounded Q&A quota (2 / 2 -> 402), waiting past per-IP rate-limiter token refill
    const qaPanel = page.locator('.ai-right-qa');
    const qaInput = qaPanel.getByLabel(/Ask a question about this chart/i);
    await page.waitForTimeout(3500);
    await qaInput.fill('What drives my Sun?');
    await qaPanel.getByRole('button', { name: 'Ask' }).click();
    await expect(qaPanel.locator('.qa-msg-assistant').first()).toContainText('Core Identity');

    await page.waitForTimeout(3500);
    await qaInput.fill('What about my Moon?');
    await qaPanel.getByRole('button', { name: 'Ask' }).click();
    await expect(qaPanel.locator('.qa-msg-assistant').nth(1)).toContainText('Core Identity');

    await page.waitForTimeout(3500);
    await qaInput.fill('One more question?');
    await qaPanel.getByRole('button', { name: 'Ask' }).click();
    await expect(qaPanel.locator('.saas-gate-banner')).toContainText('Monthly Quota Reached');

    // 6. Phase 3 Dodo Payments checkout creation + Standard Webhooks upgrade (FREE -> PRO live) + portal link
    await page.locator('.account-pill').click();
    await expect(page.getByRole('button', { name: /Choose Monthly/i })).toBeEnabled();
    await expect(page.getByRole('button', { name: /Choose Yearly/i })).toBeEnabled();
    await expect(page.getByRole('button', { name: /Choose Chart Pass/i })).toBeEnabled();

    const checkoutResult = await page.evaluate(async () => {
      const resp = await fetch('/api/v1/billing/checkout', {
        method: 'POST',
        credentials: 'include',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ plan: 'pro_monthly' }),
      });
      return { ok: resp.ok, body: (await resp.json()) as { checkout_url?: string } };
    });
    expect(checkoutResult.ok).toBe(true);
    expect(checkoutResult.body.checkout_url).toContain('test.checkout.dodopayments.com/session/');

    const baseUrl = new URL(page.url()).origin;
    const webhookId = `msg_e2e_${Date.now()}`;
    const webhookTimestamp = String(Math.floor(Date.now() / 1000));
    const webhookBody = JSON.stringify({
      type: 'subscription.active',
      data: {
        subscription_id: `sub_e2e_${Date.now()}`,
        status: 'active',
        customer: {
          customer_id: `cus_e2e_${Date.now()}`,
          email: uniqueEmail,
        },
        product_id: 'pdt_e2e_pro_monthly',
        next_billing_date: '2027-01-31T00:00:00.000Z',
        metadata: { plan: 'pro_monthly' },
      },
    });
    const secretBytes = Buffer.from(E2E_WEBHOOK_SECRET.replace(/^whsec_/, ''), 'base64');
    const sig = createHmac('sha256', secretBytes)
      .update(`${webhookId}.${webhookTimestamp}.${webhookBody}`)
      .digest('base64');
    const webhookResp = await fetch(`${baseUrl}/api/v1/billing/webhook`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'webhook-id': webhookId,
        'webhook-timestamp': webhookTimestamp,
        'webhook-signature': `v1,${sig}`,
      },
      body: webhookBody,
    });
    expect(webhookResp.ok).toBe(true);

    await page.getByRole('button', { name: 'Refresh Plan Status' }).click();
    await expect(page.locator('.account-pill')).toContainText('PRO');
    await expect(page.getByRole('button', { name: /Manage Billing & Invoices/i })).toBeVisible();

    const portalResult = await page.evaluate(async () => {
      const resp = await fetch('/api/v1/billing/portal', {
        method: 'POST',
        credentials: 'include',
      });
      return { ok: resp.ok, body: (await resp.json()) as { customer_portal_url?: string } };
    });
    expect(portalResult.ok).toBe(true);
    expect(portalResult.body.customer_portal_url).toBe(
      'https://customer.dodopayments.com/portal/mock-e2e-token',
    );

    // 7. Sign Out & Guest Local fallback
    await page.getByRole('button', { name: 'Sign Out' }).click();
    await expect(page.locator('.account-pill')).toContainText('Sign In / Free Account');

    await page
      .getByRole('tablist', { name: 'Chart sections' })
      .getByRole('tab', { name: 'Chart' })
      .click();
    await expect(page.locator('.vault-local-tag')).toHaveText('Local');

    expect(pageErrors).toEqual([]);
  });
});
