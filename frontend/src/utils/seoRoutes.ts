// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lightweight SEO calculator landing routes served by the SPA fallback.

import type { AskEngine, ZodiacMode } from '../types/chart';

export interface SeoRouteConfig {
  path: string;
  title: string;
  description: string;
  heading: string;
  lead: string;
  engine: AskEngine;
  zodiacMode?: ZodiacMode;
  shortLabel: string;
}

export const SEO_ROUTES: readonly SeoRouteConfig[] = [
  {
    path: '/free-birth-chart',
    title: 'Free Natal Birth Chart Calculator (Swiss Ephemeris DE441) — NatalisChart',
    description:
      'Calculate an exact sub-arcsecond natal birth chart with 5 house systems, Tropical or Sidereal (Lahiri) zodiac, interactive SVG wheel, and grounded AI readings.',
    heading: 'Free Natal Birth Chart Calculator',
    lead: 'Sub-arcsecond NASA JPL DE441 precision across 5 house systems, Tropical & Sidereal (Lahiri) zodiacs, and instant aspect pattern detection.',
    engine: 'natal',
    shortLabel: 'Free Birth Chart',
  },
  {
    path: '/synastry-calculator',
    title: 'Free Synastry Compatibility Calculator & Bi-Wheel — NatalisChart',
    description:
      'Compare two birth charts with a zero-overlap Bi-Wheel SVG, mutual house overlays, tightened synastry orbs, and double-whammy detection.',
    heading: 'Free Synastry Compatibility Calculator',
    lead: 'Compare two charts in one interactive Bi-Wheel with mutual house overlays, tight cross-aspects, and mutual double-whammy detection.',
    engine: 'synastry',
    shortLabel: 'Synastry Calculator',
  },
  {
    path: '/sidereal-chart',
    title: 'Free Sidereal (Lahiri) Birth Chart Calculator — NatalisChart',
    description:
      'Generate a true Sidereal (Lahiri ayanamsa) Vedic-ready birth chart with exact degrees, house cusps, dignities, and aspect matrix.',
    heading: 'Free Sidereal (Lahiri) Birth Chart',
    lead: 'Pre-configured to Sidereal (Lahiri ayanamsa) using Swiss Ephemeris DE441 — switch house systems or compare against Tropical anytime.',
    engine: 'natal',
    zodiacMode: 'sidereal_lahiri',
    shortLabel: 'Sidereal Chart',
  },
  {
    path: '/solar-return-calculator',
    title: 'Free Solar Return Chart Calculator (Sub-Arcsecond) — NatalisChart',
    description:
      'Solve your exact birthday-to-birthday Solar Return instant to under 0.001 arcseconds with optional relocation city support.',
    heading: 'Free Solar Return Calculator',
    lead: 'Solves your exact Sun Return instant via Newton-Raphson root-finding (< 0.001") with optional birthday relocation anywhere on Earth.',
    engine: 'solar_return',
    shortLabel: 'Solar Return',
  },
];

export const SITE_ORIGIN = 'https://natalischart.com';
export const DEFAULT_SEO_TITLE =
  'NatalisChart (Natalis) — Free Swiss Ephemeris Birth Chart & AI Astrology';
export const DEFAULT_SEO_DESCRIPTION =
  'NatalisChart (natalischart.com) — Free sub-arcsecond Swiss Ephemeris (DE441) birth chart calculator and AI astrology interpreter across Natal, Transits, Synastry, Progressions, Solar Return, and Composite charts.';

export function matchSeoRoute(pathname: string): SeoRouteConfig | null {
  const clean = pathname.replace(/\/+$/, '') || '/';
  return SEO_ROUTES.find((r) => r.path === clean) ?? null;
}

function upsertMeta(selector: string, attrs: Record<string, string>): void {
  let el = document.querySelector(selector);
  if (!el) {
    el = document.createElement('meta');
    for (const [k, v] of Object.entries(attrs)) {
      el.setAttribute(k, v);
    }
    document.head.appendChild(el);
    return;
  }
  if ('content' in attrs) {
    el.setAttribute('content', attrs.content);
  }
}

export function applyDocumentMeta(title: string, description: string, path: string): void {
  if (typeof document === 'undefined') return;
  const cleanPath = path === '/' ? '/' : path.replace(/\/+$/, '');
  const canonicalUrl = `${SITE_ORIGIN}${cleanPath}`;
  document.title = title;

  upsertMeta('meta[name="description"]', { name: 'description', content: description });
  upsertMeta('meta[property="og:title"]', { property: 'og:title', content: title });
  upsertMeta('meta[property="og:description"]', {
    property: 'og:description',
    content: description,
  });
  upsertMeta('meta[property="og:url"]', { property: 'og:url', content: canonicalUrl });

  let canonical = document.querySelector('link[rel="canonical"]');
  if (!canonical) {
    canonical = document.createElement('link');
    canonical.setAttribute('rel', 'canonical');
    document.head.appendChild(canonical);
  }
  canonical.setAttribute('href', canonicalUrl);
}

export function applySeoDocumentMeta(route: SeoRouteConfig | null): void {
  if (route) {
    applyDocumentMeta(route.title, route.description, route.path);
  } else {
    applyDocumentMeta(DEFAULT_SEO_TITLE, DEFAULT_SEO_DESCRIPTION, '/');
  }
}
