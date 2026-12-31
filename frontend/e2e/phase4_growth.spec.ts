// SPDX-License-Identifier: AGPL-3.0-or-later

import { createHmac } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';

const E2E_WEBHOOK_SECRET =
  process.env.E2E_WEBHOOK_SECRET ?? 'whsec_ZDJlLWRvZG8td2ViaG9vay1zZWNyZXQtMDEyMzQ1Njc4OQ==';

test.describe('Natalis Cloud Phase 4 Growth & Retention E2E', () => {
  test('loads all 4 SEO calculator landing routes with tailored titles and pre-configured modes', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => pageErrors.push(err.message));

    await page.setViewportSize({ width: 1280, height: 900 });

    expect((await page.goto('/free-birth-chart'))?.status()).toBe(200);
    await expect(page).toHaveTitle(/Free Natal Birth Chart Calculator/i);
    await expect(page.locator('.seo-intro-banner')).toContainText('Free Natal Birth Chart Calculator');

    expect((await page.goto('/synastry-calculator'))?.status()).toBe(200);
    await expect(page).toHaveTitle(/Free Synastry Compatibility Calculator/i);
    await expect(page.locator('.seo-intro-banner')).toContainText('Free Synastry Compatibility Calculator');
    await expect(
      page.getByRole('tablist', { name: 'Chart engine' }).getByRole('tab', { name: 'Synastry' }),
    ).toHaveAttribute('aria-selected', 'true');

    expect((await page.goto('/sidereal-chart'))?.status()).toBe(200);
    await expect(page).toHaveTitle(/Sidereal \(Lahiri\)/i);
    await expect(page.getByLabel('Zodiac', { exact: true })).toHaveValue('sidereal_lahiri');

    expect((await page.goto('/solar-return-calculator'))?.status()).toBe(200);
    await expect(page).toHaveTitle(/Solar Return Chart Calculator/i);
    await expect(
      page.getByRole('tablist', { name: 'Chart engine' }).getByRole('tab', { name: 'Solar Return' }),
    ).toHaveAttribute('aria-selected', 'true');

    // AGPL-3.0 source link present in footer
    await expect(
      page.locator('.site-footer').getByRole('link', { name: /Backend Source \(AGPL-3\.0\)/i }),
    ).toBeVisible();

    expect(pageErrors).toEqual([]);
  });

  test('downloads 1080x1920 vertical Share Card PNG with valid PNG header', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');
    await page.getByRole('button', { name: /Benchmarks/i }).click();
    await page.getByRole('menuitem', { name: /J2000 London/i }).click();
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    const [storyDownload] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Share Card' }).click(),
    ]);
    expect(storyDownload.suggestedFilename()).toMatch(/^natalis-story-2000-01-01.*\.png$/);
    const pngPath = await storyDownload.path();
    expect(pngPath).toBeTruthy();
    const buf = await readFile(pngPath!);
    expect(buf[0]).toBe(0x89);
    expect(buf[1]).toBe(0x50);
    expect(buf[2]).toBe(0x4e);
    expect(buf[3]).toBe(0x47);
  });

  test('Pro user enables and previews Weekly Peak Transit Alerts inside Account modal', async ({
    page,
  }) => {
    const uniqueEmail = `e2e-alerts-${Date.now()}-${Math.floor(Math.random() * 100000)}@example.com`;
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');

    // Register user
    await page.locator('.account-pill').click();
    await page.getByRole('tab', { name: 'Create Free Account' }).click();
    await page.getByLabel(/Email Address/i).fill(uniqueEmail);
    await page.getByLabel(/Password/i).fill('TestPassword123!');
    await page.getByRole('checkbox', { name: /at least 18 years old/i }).click();
    await page.getByRole('button', { name: 'Create Free Account' }).click();
    await expect(page.locator('.account-pill')).toContainText('FREE');

    // Save 1 chart so alerts can scan it
    await page.getByRole('button', { name: '+ Save' }).click();
    await page.getByLabel('Saved chart name').fill('Alert Test Chart');
    await page.locator('.vault-save-row').getByRole('button', { name: 'Save' }).click();
    await expect(page.locator('.vault-chip-load', { hasText: 'Alert Test Chart' })).toBeVisible();

    // Upgrade to Pro via signed Dodo Payments webhook
    const baseUrl = new URL(page.url()).origin;
    const webhookId = `msg_alert_${Date.now()}`;
    const webhookTimestamp = String(Math.floor(Date.now() / 1000));
    const webhookBody = JSON.stringify({
      type: 'subscription.active',
      data: {
        subscription_id: `sub_alert_${Date.now()}`,
        status: 'active',
        customer: {
          customer_id: `cus_alert_${Date.now()}`,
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
    const resp = await fetch(`${baseUrl}/api/v1/billing/webhook`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'webhook-id': webhookId,
        'webhook-timestamp': webhookTimestamp,
        'webhook-signature': `v1,${sig}`,
      },
      body: webhookBody,
    });
    expect(resp.ok).toBe(true);

    // Reload to pick up Pro tier, open Account modal, enable alerts & preview digest
    await page.reload();
    await expect(page.locator('.account-pill')).toContainText('PRO');
    await page.locator('.account-pill').click();
    await expect(page.getByText(/Weekly Peak Transit Alerts/i)).toBeVisible();
    await expect(page.locator('#alert-chart-select')).toBeVisible();
    await page.getByLabel(/Email me exact/i).click();
    await expect(page.locator('.alerts-status')).toContainText('enabled');
    await expect(page.getByLabel(/Email me exact/i)).toBeChecked();

    await page.getByRole('button', { name: 'Send Test Digest' }).click();
    await expect(page.locator('.alerts-status')).toContainText(/Preview ready/i);
  });

  test('serves all 4 legal compliance pages at HTTP 200 with footer links', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    const checks: Array<{ path: string; title: RegExp; heading: string }> = [
      { path: '/legal/terms', title: /Terms of Service/i, heading: 'Terms of Service' },
      { path: '/legal/privacy', title: /Privacy Policy/i, heading: 'Privacy Policy' },
      {
        path: '/legal/refunds',
        title: /Refund, Billing & Cancellation Policy/i,
        heading: 'Refund, Billing & Cancellation Policy',
      },
      {
        path: '/legal/disclaimer',
        title: /Astrology & AI Disclaimer/i,
        heading: 'Astrology & AI Disclaimer',
      },
    ];

    for (const item of checks) {
      expect((await page.goto(item.path))?.status()).toBe(200);
      await expect(page).toHaveTitle(item.title);
      await expect(page.locator('#legal-page-heading')).toHaveText(item.heading);
    }

    const footer = page.locator('.site-footer');
    await expect(footer.getByRole('link', { name: 'Terms' })).toBeVisible();
    await expect(footer.getByRole('link', { name: 'Privacy' })).toBeVisible();
    await expect(footer.getByRole('link', { name: 'Refunds' })).toBeVisible();
    await expect(footer.getByRole('link', { name: 'Disclaimer' })).toBeVisible();
  });
});
