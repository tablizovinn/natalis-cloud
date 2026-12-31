// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { ZODIAC_SIGN_SLUGS, matchSignGuideRoute, type SignGuideRole } from './signGuides';

describe('signGuides', () => {
  it('matches all 36 zodiac sign guide routes with unique titles and concise descriptions', () => {
    const roles: SignGuideRole[] = ['sun', 'moon', 'rising'];
    const titles = new Set<string>();

    for (const role of roles) {
      for (const sign of ZODIAC_SIGN_SLUGS) {
        const path = `/${role}-sign/${sign}`;
        const route = matchSignGuideRoute(`${path}/`);
        expect(route).not.toBeNull();
        expect(route?.path).toBe(path);
        expect(route?.role).toBe(role);
        expect(route?.sign).toBe(sign);
        expect(route?.description.length).toBeLessThanOrEqual(125);
        expect(route?.faqs).toHaveLength(3);
        expect(route?.calculatorPath.startsWith('/')).toBe(true);
        if (route) titles.add(route.title);
      }
    }

    expect(titles.size).toBe(36);
    expect(matchSignGuideRoute('/sun-sign/ophiuchus')).toBeNull();
    expect(matchSignGuideRoute('/venus-sign/aries')).toBeNull();
    expect(matchSignGuideRoute('/')).toBeNull();
  });
});
