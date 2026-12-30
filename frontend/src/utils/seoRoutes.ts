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
    title: 'Free Natal Birth Chart Calculator (Swiss Ephemeris DE441) — Natalis',
    description:
      'Calculate an exact sub-arcsecond natal birth chart with 5 house systems, Tropical or Sidereal (Lahiri) zodiac, interactive SVG wheel, and grounded AI readings.',
    heading: 'Free Natal Birth Chart Calculator',
    lead: 'Sub-arcsecond NASA JPL DE441 precision across 5 house systems, Tropical & Sidereal (Lahiri) zodiacs, and instant aspect pattern detection.',
    engine: 'natal',
    shortLabel: 'Free Birth Chart',
  },
  {
    path: '/synastry-calculator',
    title: 'Free Synastry Compatibility Calculator & Bi-Wheel — Natalis',
    description:
      'Compare two birth charts with a zero-overlap Bi-Wheel SVG, mutual house overlays, tightened synastry orbs, and double-whammy detection.',
    heading: 'Free Synastry Compatibility Calculator',
    lead: 'Compare two charts in one interactive Bi-Wheel with mutual house overlays, tight cross-aspects, and mutual double-whammy detection.',
    engine: 'synastry',
    shortLabel: 'Synastry Calculator',
  },
  {
    path: '/sidereal-chart',
    title: 'Free Sidereal (Lahiri) Birth Chart Calculator — Natalis',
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
    title: 'Free Solar Return Chart Calculator (Sub-Arcsecond) — Natalis',
    description:
      'Solve your exact birthday-to-birthday Solar Return instant to under 0.001 arcseconds with optional relocation city support.',
    heading: 'Free Solar Return Calculator',
    lead: 'Solves your exact Sun Return instant via Newton-Raphson root-finding (< 0.001") with optional birthday relocation anywhere on Earth.',
    engine: 'solar_return',
    shortLabel: 'Solar Return',
  },
];

export const DEFAULT_SEO_TITLE = 'Natalis — Precision Natal Birth Chart & Cloud AI Interpreter';
export const DEFAULT_SEO_DESCRIPTION =
  'Sub-arcsecond Swiss Ephemeris (DE441) astrology platform with 6 engines, interactive Bi-Wheel SVGs, Cloud Chart Vault, and grounded AI readings.';

export function matchSeoRoute(pathname: string): SeoRouteConfig | null {
  const clean = pathname.replace(/\/+$/, '') || '/';
  return SEO_ROUTES.find((r) => r.path === clean) ?? null;
}

export function applySeoDocumentMeta(route: SeoRouteConfig | null): void {
  if (typeof document === 'undefined') return;
  document.title = route ? route.title : DEFAULT_SEO_TITLE;
  const content = route ? route.description : DEFAULT_SEO_DESCRIPTION;
  let meta = document.querySelector('meta[name="description"]');
  if (!meta) {
    meta = document.createElement('meta');
    meta.setAttribute('name', 'description');
    document.head.appendChild(meta);
  }
  meta.setAttribute('content', content);
}
