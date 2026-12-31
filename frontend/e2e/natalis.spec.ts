// SPDX-License-Identifier: AGPL-3.0-or-later

import { expect, test, type Page } from '@playwright/test';
import { readFile } from 'node:fs/promises';

async function selectBenchmarkPreset(page: Page, presetName: string) {
  await page.getByRole('button', { name: /Benchmarks/i }).click();
  await page.getByRole('menuitem', { name: new RegExp(presetName, 'i') }).click();
}

test.describe('Natalis End-to-End (Native Production Bundle + Rust API + PostgreSQL 17)', () => {
  test('loads cleanly, searches offline GeoNames atlas (Zürich), and verifies zero console errors', async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on('pageerror', (err) => errors.push(err.message));

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.getByRole('heading', { name: 'Natalis' })).toBeVisible();
    await expect(page.locator('.engine-status')).toContainText('Engine Ready');

    // Quick section tabs present in the cleaner top bar
    const topNav = page.getByRole('tablist', { name: 'Chart sections' });
    await expect(topNav.getByRole('tab', { name: 'Chart' })).toBeVisible();
    await expect(topNav.getByRole('tab', { name: 'Placements' })).toBeVisible();
    await expect(topNav.getByRole('tab', { name: 'Patterns' })).toBeVisible();
    await expect(topNav.getByRole('tab', { name: 'Aspects' })).toBeVisible();
    await expect(topNav.getByRole('tab', { name: 'AI Reading' })).toBeVisible();

    // Progressive disclosure: Advanced Settings collapsed by default, expands on click
    await expect(page.getByLabel('Lunar Node')).toHaveCount(0);
    await page.getByRole('button', { name: /Advanced Settings/i }).click();
    await expect(page.getByLabel('Lunar Node')).toBeVisible();
    await expect(page.getByLabel(/Arctic Fallback/i)).toBeVisible();
    await expect(page.getByLabel(/Include minor aspects/i)).toBeVisible();

    const cityInput = page.getByLabel(/Birth Location/i);
    await cityInput.fill('Zürich');
    const option = page.getByRole('option', { name: /Zürich.*CH/i }).first();
    await expect(option).toBeVisible({ timeout: 5000 });
    await option.click();

    await expect(page.locator('.coord-summary')).toContainText('Europe/Zurich');
    expect(errors).toEqual([]);
  });

  test('renders 1962 Aquarius 7-planet stellium with zero SVG glyph overlap and supports keyboard navigation', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, '1962 Aquarius Stellium');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();

    const svg = page.locator('#natalis-chart-wheel');
    await expect(svg).toBeVisible();
    await expect(page.getByText(/Stellium in Aquarius/i)).toBeVisible();
    await expect(page.locator('.ai-summary-preview')).toContainText("15° Aqu 42' 23\"");

    // Verify 3-column Bento geometry on desktop (Left Sidebar < Center Wheel < Right Bento Column)
    const [leftBox, centerBox, rightBox] = await Promise.all([
      page.locator('.bento-sidebar').boundingBox(),
      page.locator('.bento-center').boundingBox(),
      page.locator('.bento-right').boundingBox(),
    ]);
    expect(leftBox && centerBox && rightBox).toBeTruthy();
    expect(leftBox!.x).toBeLessThan(centerBox!.x);
    expect(centerBox!.x).toBeLessThan(rightBox!.x);

    // Single solid gold CTA reserved strictly for Calculate Natal Chart; AI CTA is outlined gold
    await expect(page.locator('.btn-gold-solid')).toHaveCount(1);
    await expect(page.locator('.card-ai-elevated .btn-gold-outline')).toBeVisible();

    // Measure actual rendered bounding boxes of every planet glyph circle in Chromium
    // and assert ZERO overlapping circles across all 13 placed bodies!
    const circles = await svg.locator('.wheel-planet-node circle').evaluateAll((els) =>
      els.map((el) => {
        const rect = el.getBoundingClientRect();
        return {
          cx: rect.left + rect.width / 2,
          cy: rect.top + rect.height / 2,
          r: rect.width / 2,
        };
      }),
    );

    expect(circles.length).toBe(13);
    for (let i = 0; i < circles.length; i += 1) {
      for (let j = i + 1; j < circles.length; j += 1) {
        const a = circles[i]!;
        const b = circles[j]!;
        const dist = Math.hypot(a.cx - b.cx, a.cy - b.cy);
        const minNonOverlap = a.r + b.r - 1.5;
        expect(
          dist,
          `Glyph ${i} and ${j} overlapped in stellium wheel (dist=${dist.toFixed(1)}px, min=${minNonOverlap.toFixed(1)}px)`,
        ).toBeGreaterThanOrEqual(minNonOverlap);
      }
    }

    // Keyboard navigation: focus Sun node & press Enter to pin inspector card.
    const sunNode = svg.getByRole('button', { name: /Sun at 15° Aqu 42' 23"/i });
    await sunNode.focus();
    await page.keyboard.press('Enter');
    await expect(page.locator('.inspector-card')).toContainText("15° Aqu 42' 23\"");
    await expect(page.locator('.inspector-card')).toContainText(/moon/i);
  });

  test('prompts explicitly on DST fall-back fold and resolves Earlier occurrence', async ({
    page,
  }) => {
    await page.goto('/');
    await selectBenchmarkPreset(page, 'NYC DST Fold');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();

    await expect(page.getByText(/Ambiguous Local Time \(DST Fall-Back Fold\)/i)).toBeVisible();
    await page.getByRole('button', { name: /Earlier \(-04:00/i }).click();

    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();
    await expect(page.getByText(/2021-11-07T05:30:00Z/)).toBeVisible();
  });

  test('omits houses and angles in Unknown Birth Time mode (FR-005)', async ({ page }) => {
    await page.goto('/');
    await page.getByLabel(/Unknown birth time \(no houses\/ASC\)/i).check();
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();

    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();
    await expect(page.getByText(/Unknown Birth Time Mode:/i)).toBeVisible();
    await expect(page.locator('.alert-info', { hasText: /±6\.5°/ })).toBeVisible();
    await expect(page.locator('#natalis-chart-wheel').getByText('ASC')).toHaveCount(0);
  });

  test('exports standalone SVG wheel and Markdown report preserving exact degrees (FR-009)', async ({
    page,
  }) => {
    await page.goto('/');
    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    const [svgDownload] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Export SVG' }).click(),
    ]);
    expect(svgDownload.suggestedFilename()).toMatch(/^natalis-wheel-2000-01-01.*\.svg$/);
    const svgPath = await svgDownload.path();
    expect(svgPath).toBeTruthy();
    const svgContent = await readFile(svgPath!, 'utf8');
    expect(svgContent).toContain('<svg');
    // XMLSerializer escapes double-quotes inside XML attributes as `&quot;`.
    expect(svgContent).toContain("10° Cap 22' 08&quot;");

    const [pngDownload] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Export PNG' }).click(),
    ]);
    expect(pngDownload.suggestedFilename()).toMatch(/^natalis-wheel-2000-01-01.*\.png$/);
    const pngPath = await pngDownload.path();
    const pngBuf = await readFile(pngPath!);
    // PNG magic header bytes: 89 50 4E 47
    expect(pngBuf[0]).toBe(0x89);
    expect(pngBuf[1]).toBe(0x50);
    expect(pngBuf[2]).toBe(0x4e);
    expect(pngBuf[3]).toBe(0x47);

    const [mdDownload] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Export Report (.md)' }).click(),
    ]);
    expect(mdDownload.suggestedFilename()).toMatch(/^natalis-report-2000-01-01.*\.md$/);
    const mdPath = await mdDownload.path();
    const mdContent = await readFile(mdPath!, 'utf8');
    expect(mdContent).toContain("10° Cap 22' 08\"");
    expect(mdContent).toContain('24° Ari 00\' 53"');
  });

  test('renders cleanly at 320px mobile viewport without horizontal overflow (Live Sky + Scrubber)', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 640 });
    await page.goto('/');
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();
    await expect(page.locator('.live-sky-badge')).toContainText('LIVE SKY · NOW');

    const overflowInitial = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflowInitial).toBeLessThanOrEqual(2);

    await page
      .getByRole('tablist', { name: 'Chart engine' })
      .getByRole('tab', { name: 'Transits' })
      .click();
    await expect(page.locator('.time-machine-scrubber')).toBeVisible();

    const overflowScrubber = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflowScrubber).toBeLessThanOrEqual(2);
  });

  test('computes deterministic transits and renders zero-overlap Bi-Wheel SVG overlay', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart engine' })
      .getByRole('tab', { name: 'Transits' })
      .click();
    await expect(page.locator('.time-machine-scrubber')).toBeVisible();
    await page.getByLabel('Transit Date').fill('2026-03-01');
    await page.getByLabel('Transit Local Time').fill('08:00:00');
    await page.locator('#transit-tz').selectOption('Africa/Johannesburg');
    await page.getByRole('button', { name: 'Calculate Transits' }).click();

    await expect(page.getByText(/Outer Ring: Transits/i)).toBeVisible();
    await expect(page.getByRole('heading', { name: /Transiting Planets \(12\)/i })).toBeVisible();

    // Verify all 12 outer transit glyph circles in the Bi-Wheel have zero bounding-box overlap.
    const transitCircles = await page
      .locator('#natalis-chart-wheel .wheel-transit-node circle')
      .evaluateAll((els) =>
        els.map((el) => {
          const rect = el.getBoundingClientRect();
          return {
            cx: rect.left + rect.width / 2,
            cy: rect.top + rect.height / 2,
            r: rect.width / 2,
          };
        }),
      );
    expect(transitCircles.length).toBe(12);
    for (let i = 0; i < transitCircles.length; i += 1) {
      for (let j = i + 1; j < transitCircles.length; j += 1) {
        const a = transitCircles[i]!;
        const b = transitCircles[j]!;
        const dist = Math.hypot(a.cx - b.cx, a.cy - b.cy);
        expect(dist).toBeGreaterThanOrEqual(a.r + b.r - 1.5);
      }
    }

    // Clicking a transit planet shows the Transit inspector card.
    await page.locator('#natalis-chart-wheel .wheel-transit-node').first().click();
    await expect(page.locator('.inspector-transit')).toBeVisible();
  });

  test('computes deterministic synastry (J2000 vs 1962 Aquarius Stellium) with zero outer Bi-Wheel overlap', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart engine' })
      .getByRole('tab', { name: 'Synastry' })
      .click();
    await expect(page.locator('.sidebar-partner-drawer')).toBeVisible();
    await page.getByRole('button', { name: 'Partner: 1962 Aquarius Stellium' }).click();
    await page
      .locator('.sidebar-partner-drawer')
      .getByRole('button', { name: 'Calculate Synastry' })
      .click();

    await expect(page.getByText(/Outer Ring: New Delhi 1962/i)).toBeVisible();
    await expect(
      page.getByRole('heading', { name: /New Delhi 1962 in Person A's Houses/i }),
    ).toBeVisible();
    await expect(
      page.getByRole('heading', { name: /Person A in New Delhi 1962's Houses/i }),
    ).toBeVisible();
    await expect(
      page.getByRole('heading', { name: /Synastry Cross-Aspect Matrix/i }),
    ).toBeVisible();

    // Verify all 13 outer synastry glyph circles (including the 7-planet 1962 Aquarius stellium)
    // have ZERO bounding-box overlap in Chromium.
    const synastryCircles = await page
      .locator('#natalis-chart-wheel .wheel-synastry-node circle')
      .evaluateAll((els) =>
        els.map((el) => {
          const rect = el.getBoundingClientRect();
          return {
            cx: rect.left + rect.width / 2,
            cy: rect.top + rect.height / 2,
            r: rect.width / 2,
          };
        }),
      );
    expect(synastryCircles.length).toBe(13);
    for (let i = 0; i < synastryCircles.length; i += 1) {
      for (let j = i + 1; j < synastryCircles.length; j += 1) {
        const a = synastryCircles[i]!;
        const b = synastryCircles[j]!;
        const dist = Math.hypot(a.cx - b.cx, a.cy - b.cy);
        expect(
          dist,
          `Outer synastry glyph ${i} and ${j} overlapped (dist=${dist.toFixed(1)}px, min=${(a.r + b.r - 1.5).toFixed(1)}px)`,
        ).toBeGreaterThanOrEqual(a.r + b.r - 1.5);
      }
    }

    // Clicking a partner planet shows the rose Synastry inspector card.
    await page.locator('#natalis-chart-wheel .wheel-synastry-node').first().click();
    await expect(page.locator('.inspector-synastry')).toBeVisible();
  });

  test('computes deterministic secondary progressions (26.5 yrs Naibod) with zero outer Bi-Wheel overlap', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart engine' })
      .getByRole('tab', { name: 'Progressions' })
      .click();
    await expect(page.locator('.time-machine-scrubber')).toBeVisible();
    await page.getByLabel('Target Date').fill('2026-07-02');
    await page.getByLabel('Target Local Time').fill('12:00:00');
    await page.locator('#prog-tz').selectOption('UTC');
    await page.getByRole('button', { name: 'Calculate Progressions' }).click();

    await expect(page.getByText(/Outer Ring: Secondary Progressions \(Age 26\.5 yrs\)/i)).toBeVisible();
    await expect(page.getByRole('heading', { name: /Progressed Planets \(12\)/i })).toBeVisible();
    await expect(page.getByText(/Prog ASC:/i)).toBeVisible();

    // Verify all 12 outer progressed glyph circles have zero bounding-box overlap in Chromium.
    const progCircles = await page
      .locator('#natalis-chart-wheel .wheel-progressed-node circle')
      .evaluateAll((els) =>
        els.map((el) => {
          const rect = el.getBoundingClientRect();
          return {
            cx: rect.left + rect.width / 2,
            cy: rect.top + rect.height / 2,
            r: rect.width / 2,
          };
        }),
      );
    expect(progCircles.length).toBe(12);
    for (let i = 0; i < progCircles.length; i += 1) {
      for (let j = i + 1; j < progCircles.length; j += 1) {
        const a = progCircles[i]!;
        const b = progCircles[j]!;
        const dist = Math.hypot(a.cx - b.cx, a.cy - b.cy);
        expect(dist).toBeGreaterThanOrEqual(a.r + b.r - 1.5);
      }
    }

    // Clicking a progressed planet opens the violet Secondary Progressions inspector card.
    await page.locator('#natalis-chart-wheel .wheel-progressed-node').first().click();
    await expect(page.locator('.inspector-progressed')).toBeVisible();
  });

  test('computes deterministic 2026 Solar Return (sub-milliarcsecond) with zero outer Bi-Wheel overlap', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart engine' })
      .getByRole('tab', { name: 'Solar Return' })
      .click();
    await page.getByLabel('Solar Return Year').fill('2026');
    await page.getByRole('button', { name: 'Calculate Solar Return' }).click();

    await expect(page.getByText(/Outer Ring: Solar Return 2026/i)).toBeVisible();
    await expect(
      page.getByRole('heading', { name: /Solar Return Placements \(13\)/i }),
    ).toBeVisible();
    await expect(page.getByText(/Sun Residual: 0\.000/i)).toBeVisible();

    // Verify all 13 outer Solar Return glyph circles have zero bounding-box overlap in Chromium.
    const srCircles = await page
      .locator('#natalis-chart-wheel .wheel-sr-node circle')
      .evaluateAll((els) =>
        els.map((el) => {
          const rect = el.getBoundingClientRect();
          return {
            cx: rect.left + rect.width / 2,
            cy: rect.top + rect.height / 2,
            r: rect.width / 2,
          };
        }),
      );
    expect(srCircles.length).toBe(13);
    for (let i = 0; i < srCircles.length; i += 1) {
      for (let j = i + 1; j < srCircles.length; j += 1) {
        const a = srCircles[i]!;
        const b = srCircles[j]!;
        const dist = Math.hypot(a.cx - b.cx, a.cy - b.cy);
        expect(dist).toBeGreaterThanOrEqual(a.r + b.r - 1.5);
      }
    }

    // Clicking a Solar Return planet opens the golden Solar Return inspector card.
    await page.locator('#natalis-chart-wheel .wheel-sr-node').first().click();
    await expect(page.locator('.inspector-sr')).toBeVisible();
  });

  test('computes deterministic Composite (Midpoint) Chart with standalone zero-overlap wheel', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart engine' })
      .getByRole('tab', { name: 'Composite' })
      .click();
    await expect(page.locator('.sidebar-partner-drawer')).toBeVisible();
    await page.getByRole('button', { name: 'Composite Partner: 1962 Aquarius Stellium' }).click();
    await page
      .locator('.sidebar-partner-drawer')
      .getByRole('button', { name: 'Calculate Composite Chart' })
      .click();

    const compSvg = page.locator('#natalis-composite-wheel');
    await expect(compSvg).toBeVisible();
    await expect(
      page.getByRole('heading', { name: /Composite Entity Wheel: Person A \+ New Delhi 1962/i }),
    ).toBeVisible();

    // Verify all 13 composite glyph circles on the standalone Composite wheel have zero overlap.
    const compCircles = await compSvg.locator('.wheel-planet-node circle').evaluateAll((els) =>
      els.map((el) => {
        const rect = el.getBoundingClientRect();
        return {
          cx: rect.left + rect.width / 2,
          cy: rect.top + rect.height / 2,
          r: rect.width / 2,
        };
      }),
    );
    expect(compCircles.length).toBe(13);
    for (let i = 0; i < compCircles.length; i += 1) {
      for (let j = i + 1; j < compCircles.length; j += 1) {
        const a = compCircles[i]!;
        const b = compCircles[j]!;
        const dist = Math.hypot(a.cx - b.cx, a.cy - b.cy);
        expect(dist).toBeGreaterThanOrEqual(a.r + b.r - 1.5);
      }
    }
  });

  test('renders Live Sky default state immediately with balanced right-hand Bento stack', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();
    await expect(page.locator('.live-sky-badge')).toContainText('LIVE SKY · NOW');
    await expect(page.getByText('Precision Ephemeris Ready')).toHaveCount(0);
    await expect(page.locator('.ai-summary-preview')).toBeVisible();
    await expect(page.locator('.engine-switcher-strip').getByRole('tab')).toHaveCount(6);
  });

  test('switches engines with Time-Machine Scrubber and left-sidebar Person B drawer', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    const engineStrip = page.getByRole('tablist', { name: 'Chart engine' });
    await engineStrip.getByRole('tab', { name: 'Transits' }).click();
    const scrubber = page.locator('.time-machine-scrubber');
    await expect(scrubber).toBeVisible();
    for (const label of ['-1Y', '-1M', '-1D', 'Play', 'Now', '+1D', '+1M', '+1Y']) {
      await expect(scrubber.getByRole('button', { name: label })).toBeVisible();
    }
    await expect(scrubber.getByRole('slider')).toBeVisible();

    await engineStrip.getByRole('tab', { name: 'Synastry' }).click();
    await expect(page.locator('.sidebar-partner-drawer')).toBeVisible();
    await expect(page.locator('.sidebar-partner-drawer')).toContainText('Person B');
    await expect(scrubber).toHaveCount(0);
  });

  test('persists client-side Chart Vault entries in IndexedDB across reload and deletes cleanly', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await selectBenchmarkPreset(page, '1962 Aquarius Stellium');
    await page.getByRole('button', { name: '+ Save' }).click();
    await page.getByLabel('Saved chart name').fill('E2E Vault Chart');
    await page.locator('.vault-save-row').getByRole('button', { name: 'Save' }).click();
    await expect(page.locator('.vault-chip-load', { hasText: 'E2E Vault Chart' })).toBeVisible();

    // Reload page and confirm IndexedDB persistence
    await page.reload();
    await expect(page.locator('.live-sky-badge')).toContainText('LIVE SKY · NOW');
    const savedChip = page.locator('.vault-chip-load', { hasText: 'E2E Vault Chart' });
    await expect(savedChip).toBeVisible();

    // Quick-load saved chart (replaces Live Sky)
    await savedChip.click();
    await expect(page.locator('.ai-summary-preview')).toContainText("15° Aqu 42' 23\"");
    await expect(page.locator('.live-sky-badge')).toHaveCount(0);

    // Delete cleanly
    await page.getByRole('button', { name: 'Delete saved chart E2E Vault Chart' }).click();
    await expect(savedChip).toHaveCount(0);
  });

  test('renders 3-column sticky AI Reading split-pane with Mini-Wheel sync, filters, and Q&A collapse', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    await selectBenchmarkPreset(page, 'J2000 London');
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart sections' })
      .getByRole('tab', { name: 'AI Reading' })
      .click();

    // 3-column geometry verified on desktop >= 1280px
    const [leftBox, centerBox, rightBox] = await Promise.all([
      page.locator('.ai-left-companion').boundingBox(),
      page.locator('.ai-center-canvas').boundingBox(),
      page.locator('.ai-right-qa').boundingBox(),
    ]);
    expect(leftBox && centerBox && rightBox).toBeTruthy();
    expect(leftBox!.x).toBeLessThan(centerBox!.x);
    expect(centerBox!.x).toBeLessThan(rightBox!.x);

    // Collapsible Birth Summary card expands inline on Edit ▾
    await page.getByRole('button', { name: /Edit ▾/i }).click();
    await expect(page.locator('.birth-summary-editor')).toBeVisible();
    await page.getByRole('button', { name: /Close ▴/i }).click();

    // Executive Snapshot + Style/Tone toggles + Tabbed default
    await expect(page.getByText('Executive Snapshot')).toBeVisible();
    await page.getByRole('button', { name: 'Visual Digest' }).click();
    await expect(page.getByRole('button', { name: 'Visual Digest' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    await page.getByRole('button', { name: 'Plain English' }).click();
    await expect(page.getByRole('button', { name: 'Plain English' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );

    // Section 02 Placement Visual Card hover pulses Mini-Wheel
    await page.locator('.ai-section-nav').getByRole('button', { name: /All Planetary Placements/i }).click();
    const sunCard = page.locator('.placement-card').first();
    await sunCard.hover();
    await expect(page.locator('#natalis-mini-wheel .wheel-node-pulsing')).toHaveCount(1);

    // Section 03 Aspect filters visible
    await page.locator('.ai-section-nav').getByRole('button', { name: /Complete Aspect Matrix/i }).click();
    await expect(page.getByRole('button', { name: 'Tightest ≤ 1°' })).toBeVisible();

    // Clicking a Mini-Wheel glyph scopes the docked Q&A Focus Pill
    await page.locator('#natalis-mini-wheel .wheel-planet-node').first().click();
    await expect(page.locator('.ai-right-qa .qa-focus-pill')).toBeVisible();

    // Right Q&A pane collapse & expand toggle
    await page.getByRole('button', { name: 'Collapse Q&A panel' }).click();
    await expect(page.locator('.ai-right-qa .qa-panel-docked')).toHaveCount(0);
    await page.getByRole('button', { name: 'Expand Q&A panel' }).click();
    await expect(page.locator('.ai-right-qa .qa-panel-docked')).toBeVisible();
  });

  test('renders AI Reading tab cleanly on 320px mobile with slide-over Q&A drawer and zero overflow', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 640 });
    await page.goto('/');
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart sections' })
      .getByRole('tab', { name: 'AI Reading' })
      .click();
    await expect(page.getByText('Executive Snapshot')).toBeVisible();

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBeLessThanOrEqual(2);

    await page.locator('.mobile-ask-fab').click();
    await expect(page.getByRole('dialog', { name: 'Ask about this chart' })).toBeVisible();
    await page.getByRole('button', { name: 'Close Q&A drawer' }).click();
    await expect(page.getByRole('dialog', { name: 'Ask about this chart' })).toHaveCount(0);
  });

  test('hides Rising and House badges in AI Reading Unknown Birth Time mode', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await page.getByLabel(/Unknown birth time \(no houses\/ASC\)/i).check();
    await page.getByRole('button', { name: 'Calculate Natal Chart' }).click();
    await expect(page.locator('#natalis-chart-wheel')).toBeVisible();

    await page
      .getByRole('tablist', { name: 'Chart sections' })
      .getByRole('tab', { name: 'AI Reading' })
      .click();

    await expect(page.getByText('Solar Noon (No ASC)')).toBeVisible();
    await expect(page.locator('.executive-snapshot')).toContainText('±6.5°');
    await page.locator('.ai-section-nav').getByRole('button', { name: /All Planetary Placements/i }).click();
    await expect(page.locator('.placement-card .pill', { hasText: /^H\d+$/ })).toHaveCount(0);
    await expect(page.locator('#natalis-mini-wheel').getByText('ASC')).toHaveCount(0);
  });
});
