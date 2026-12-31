// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { SEO_ROUTES, matchSeoRoute } from './seoRoutes';

describe('seoRoutes', () => {
  it('matches all 8 dedicated calculator landing paths and ignores trailing slashes', () => {
    expect(SEO_ROUTES).toHaveLength(8);
    expect(matchSeoRoute('/free-birth-chart')?.engine).toBe('natal');
    expect(matchSeoRoute('/natal-chart-report')?.engine).toBe('natal');
    expect(matchSeoRoute('/synastry-calculator/')?.engine).toBe('synastry');
    expect(matchSeoRoute('/sidereal-chart')?.zodiacMode).toBe('sidereal_lahiri');
    expect(matchSeoRoute('/solar-return-calculator')?.engine).toBe('solar_return');
    expect(matchSeoRoute('/rising-sign-calculator')).toMatchObject({
      engine: 'natal',
      highlightRole: 'rising',
    });
    expect(matchSeoRoute('/moon-sign-calculator/')).toMatchObject({
      engine: 'natal',
      highlightRole: 'moon',
    });
    expect(matchSeoRoute('/big-three-calculator')).toMatchObject({
      engine: 'natal',
      highlightRole: 'big_three',
    });
    expect(matchSeoRoute('/')).toBeNull();
    expect(matchSeoRoute('/unknown')).toBeNull();
    for (const route of SEO_ROUTES) {
      expect(route.description.length).toBeLessThanOrEqual(125);
      expect(route.faqs.length).toBeGreaterThanOrEqual(3);
      for (const faq of route.faqs) {
        expect(faq.q.trim().length).toBeGreaterThan(10);
        expect(faq.a.trim().length).toBeGreaterThan(20);
      }
    }
  });
});
