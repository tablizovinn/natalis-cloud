// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { SEO_ROUTES, matchSeoRoute } from './seoRoutes';

describe('seoRoutes', () => {
  it('matches all 4 dedicated calculator landing paths and ignores trailing slashes', () => {
    expect(SEO_ROUTES).toHaveLength(4);
    expect(matchSeoRoute('/free-birth-chart')?.engine).toBe('natal');
    expect(matchSeoRoute('/synastry-calculator/')?.engine).toBe('synastry');
    expect(matchSeoRoute('/sidereal-chart')?.zodiacMode).toBe('sidereal_lahiri');
    expect(matchSeoRoute('/solar-return-calculator')?.engine).toBe('solar_return');
    expect(matchSeoRoute('/')).toBeNull();
    expect(matchSeoRoute('/unknown')).toBeNull();
  });
});
