// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lightweight SEO calculator landing routes served by the SPA fallback.

import type { AskEngine, ZodiacMode } from '../types/chart';

export interface SeoRouteFaq {
  q: string;
  a: string;
}

export interface SeoRouteConfig {
  path: string;
  title: string;
  description: string;
  heading: string;
  lead: string;
  engine: AskEngine;
  zodiacMode?: ZodiacMode;
  highlightRole?: 'rising' | 'moon' | 'big_three';
  shortLabel: string;
  faqs: readonly SeoRouteFaq[];
}

export const SEO_ROUTES: readonly SeoRouteConfig[] = [
  {
    path: '/free-birth-chart',
    title: 'Free Astrology Birth Chart Calculator with Houses — NatalisChart',
    description:
      'Create your birth chart free with 5 house systems, Tropical & Sidereal zodiacs, interactive wheel, and instant analysis.',
    heading: 'Free Astrology Birth Chart Calculator with Houses',
    lead: 'Sub-arcsecond NASA JPL DE441 precision across 5 house systems, Tropical & Sidereal (Lahiri) zodiacs, and instant aspect pattern detection.',
    engine: 'natal',
    shortLabel: 'Free Birth Chart',
    faqs: [
      {
        q: 'How accurate is the NatalisChart birth chart calculator?',
        a: 'Every chart is calculated with the Swiss Ephemeris DE441 planetary engine for sub-arcsecond accuracy across years 1800–2399, paired with offline IANA timezone rules and 237,860+ GeoNames cities plus OpenStreetMap fallback.',
      },
      {
        q: 'Do I need to create an account to calculate my birth chart?',
        a: 'No. Unlimited birth chart calculations across all 6 engines, interactive SVG wheels, and Markdown/PNG exports are completely free without signing up.',
      },
      {
        q: 'Can I calculate a birth chart without knowing my exact birth time?',
        a: 'Yes. Check Unknown birth time to calculate planetary signs and aspects using local solar noon while safely omitting time-sensitive Ascendant, Midheaven, and house cusps.',
      },
    ],
  },
  {
    path: '/natal-chart-report',
    title: 'Free Astrology Birth Chart Report & Analysis — NatalisChart',
    description:
      'Get a free online natal chart report & birth chart analysis with Swiss Ephemeris precision, houses, and printable PDFs.',
    heading: 'Free Astrology Birth Chart Report & Analysis',
    lead: 'Generate an instant online natal chart report with planetary degrees, 5 house systems, aspect patterns, grounded AI analysis, and printable PDF export.',
    engine: 'natal',
    shortLabel: 'Birth Chart Report',
    faqs: [
      {
        q: 'What is included in a free natal chart report?',
        a: 'Every free birth chart report includes all 13 planetary placements, essential dignities, 5 house systems, major and minor aspect tables, geometric patterns, Big Three plain-English summaries, Markdown export, and 1 monthly AI Visual Digest reading.',
      },
      {
        q: 'Can I download a printable PDF birth chart report without a subscription?',
        a: 'Yes. The $4.99 One-Time Chart Pass includes 3 full Deep Dive AI readings and 25 Q&A credits that never expire, plus crisp printable PDF reports with zero recurring subscription.',
      },
      {
        q: 'Are Tropical, Sidereal, and Whole Sign houses included in the report?',
        a: 'Yes. Switch freely between Tropical and Sidereal (Lahiri) zodiacs and choose Placidus, Whole Sign, Equal, Koch, or Porphyry houses at no extra cost.',
      },
    ],
  },
  {
    path: '/synastry-calculator',
    title: 'Birth Chart Compatibility & Synastry Calculator — NatalisChart',
    description:
      'Free birth chart compatibility & synastry Bi-Wheel calculator with house overlays, tight aspects, and double-whammies.',
    heading: 'Free Birth Chart Compatibility & Synastry Calculator',
    lead: 'Compare two charts in one interactive Bi-Wheel with mutual house overlays, tight cross-aspects, and mutual double-whammy detection.',
    engine: 'synastry',
    shortLabel: 'Synastry Calculator',
    faqs: [
      {
        q: 'What is a synastry double-whammy aspect?',
        a: 'A double-whammy happens when two planets form mutual aspects between both people in both directions (for example, Person A Venus aspecting Person B Mars and Person B Venus aspecting Person A Mars). NatalisChart detects them automatically.',
      },
      {
        q: 'Does the synastry calculator show house overlays?',
        a: 'Yes. When both birth times are provided, NatalisChart calculates mutual house overlays showing which house of your partner’s chart each of your planets activates.',
      },
      {
        q: 'Can I export or share my synastry chart?',
        a: 'Yes. You can download a crisp vector SVG, 2x PNG Bi-Wheel, Markdown summary report, or vertical 1080×1920 Synastry Story Card PNG for free.',
      },
    ],
  },
  {
    path: '/sidereal-chart',
    title: 'Free Sidereal (Lahiri) Birth Chart Calculator — NatalisChart',
    description:
      'Generate a free Sidereal (Lahiri) zodiac birth chart with 5 house systems, exact degrees, dignities, and aspect table.',
    heading: 'Free Sidereal (Lahiri) Birth Chart',
    lead: 'Pre-configured to Sidereal (Lahiri ayanamsa) using Swiss Ephemeris DE441 — switch house systems or compare against Tropical anytime.',
    engine: 'natal',
    zodiacMode: 'sidereal_lahiri',
    shortLabel: 'Sidereal Chart',
    faqs: [
      {
        q: 'Why is my Sidereal sign different from my Tropical sign?',
        a: 'The Sidereal zodiac adjusts for the precession of the equinoxes using the Lahiri ayanamsa (~24° offset today), aligning zodiac signs closer to the observable constellations. Roughly 80% of people shift at least one major sign.',
      },
      {
        q: 'Which ayanamsa does NatalisChart use?',
        a: 'NatalisChart uses the standard Lahiri (Chitrapaksha) ayanamsa computed directly by the Swiss Ephemeris DE441 engine for Vedic-ready consistency.',
      },
      {
        q: 'Can I use Whole Sign houses with my Sidereal chart?',
        a: 'Yes. Select Whole Sign in the Houses dropdown at any time — all 5 house systems are completely free on both Tropical and Sidereal charts.',
      },
    ],
  },
  {
    path: '/solar-return-calculator',
    title: 'Free Solar Return Birth Chart Calculator — NatalisChart',
    description:
      'Calculate your exact birthday Solar Return chart to under 0.001 arcseconds with optional relocation city support.',
    heading: 'Free Solar Return Calculator',
    lead: 'Solves your exact Sun Return instant via Newton-Raphson root-finding (< 0.001") with optional birthday relocation anywhere on Earth.',
    engine: 'solar_return',
    shortLabel: 'Solar Return',
    faqs: [
      {
        q: 'What is a Solar Return chart?',
        a: 'A Solar Return is cast for the exact moment the transiting Sun returns to the precise degree, minute, and second of your natal Sun each year, highlighting key themes from one birthday to the next.',
      },
      {
        q: 'Can I relocate my Solar Return chart to a different city?',
        a: 'Yes. Enter any city in the Solar Return panel to cast your birthday return chart for where you plan to celebrate or compare relocation angles.',
      },
      {
        q: 'Why is my Solar Return sometimes a day before or after my birthday?',
        a: 'Because the solar year is roughly 365.2422 days long and leap years reset the calendar, the exact Sun Return moment drifts slightly each year.',
      },
    ],
  },
  {
    path: '/rising-sign-calculator',
    title: 'Free Rising Sign (Ascendant) Calculator — NatalisChart',
    description:
      'Find your exact Rising sign (Ascendant), house cusps & chart ruler free with Swiss Ephemeris DE441 precision.',
    heading: 'Free Rising Sign (Ascendant) Calculator',
    lead: 'Your Rising sign shifts roughly every 2 hours. Enter your exact birth date, time, and city for your true Ascendant degree, chart ruler, and shareable Big Three card.',
    engine: 'natal',
    highlightRole: 'rising',
    shortLabel: 'Rising Sign',
    faqs: [
      {
        q: 'Why do I need my exact birth time for my Rising sign?',
        a: 'Earth rotates one full zodiac degree roughly every 4 minutes, so the Rising sign (Ascendant) changes approximately every 2 hours. Even a 15-minute difference can shift your Rising sign near a cusp.',
      },
      {
        q: 'What is the difference between my Sun, Moon, and Rising sign?',
        a: 'Your Sun sign reflects core identity and goals, your Moon sign describes emotional needs and instincts, and your Rising sign represents first impressions and the starting point of your 1st house.',
      },
      {
        q: 'Does NatalisChart calculate my chart ruler too?',
        a: 'Yes. Alongside your exact Ascendant degree, NatalisChart identifies your chart ruler, essential dignity, house placement, and aspects.',
      },
    ],
  },
  {
    path: '/moon-sign-calculator',
    title: 'Free Moon Sign Calculator (Tropical & Sidereal) — NatalisChart',
    description:
      'Calculate your exact Moon sign, degree, and emotional traits free with Swiss Ephemeris DE441 — even without birth time.',
    heading: 'Free Moon Sign Calculator',
    lead: 'Discover your exact Moon sign, degree, and plain-English emotional archetype using sub-arcsecond Swiss Ephemeris calculations — even without an exact birth time.',
    engine: 'natal',
    highlightRole: 'moon',
    shortLabel: 'Moon Sign',
    faqs: [
      {
        q: 'Can I find my Moon sign if I do not know my birth time?',
        a: 'Often yes. Because the Moon stays in one sign for roughly 2.5 days, most birthdays yield the same Moon sign all day. If the Moon changed signs on your birth date, NatalisChart flags the ±6.5° daily range.',
      },
      {
        q: 'What does my Moon sign represent in astrology?',
        a: 'Your Moon sign describes your instinctive emotional responses, comfort habits, inner needs, and how you process stress and closeness behind the scenes.',
      },
      {
        q: 'Can I download a shareable Moon and Big Three card?',
        a: 'Yes. Click Story Card (9:16) or Square Card (1:1) below your chart to download a clean gold-and-midnight PNG showing your Sun, Moon, Rising, and element balance.',
      },
    ],
  },
  {
    path: '/big-three-calculator',
    title: 'Free Sun, Moon & Rising (Big Three) Calculator — NatalisChart',
    description:
      'Instant Sun, Moon & Rising sign calculator with plain-English traits and free Story (9:16) & Square (1:1) share cards.',
    heading: 'Free Sun, Moon & Rising (Big Three) Calculator',
    lead: 'See your complete Big Three — core Sun identity, inner Moon needs, and Rising first impression — plus downloadable Story (9:16) and Square (1:1) share cards.',
    engine: 'natal',
    highlightRole: 'big_three',
    shortLabel: 'Big Three',
    faqs: [
      {
        q: 'What are the Big Three in astrology?',
        a: 'Your Big Three are your Sun sign (core identity), Moon sign (emotional landscape), and Rising sign / Ascendant (outward style and first impression). Together they form the fastest summary of a birth chart.',
      },
      {
        q: 'Are the Big Three Story and Square share cards free to download?',
        a: 'Yes. Both the 1080×1920 vertical Story Card (Instagram, TikTok, Pinterest) and the 1080×1080 Square Card (X, Facebook, Instagram feed) are free with no account required.',
      },
      {
        q: 'Can I generate a full Big Three reading and PDF report?',
        a: 'Yes. Create a free account for 1 monthly AI Visual Digest reading, grab the $4.99 One-Time Chart Pass with no subscription, or upgrade to Natalis Pro for 60 monthly Deep Dive readings and printable PDFs.',
      },
    ],
  },
];

export const SITE_ORIGIN = 'https://natalischart.com';
export const DEFAULT_SEO_TITLE =
  'Free Natal Birth Chart Calculator & Report — NatalisChart';
export const DEFAULT_SEO_DESCRIPTION =
  'Free online astrology birth chart calculator with houses, Sidereal/Tropical zodiacs, Big Three & AI natal chart reports.';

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
  upsertMeta('meta[name="twitter:title"]', { name: 'twitter:title', content: title });
  upsertMeta('meta[name="twitter:description"]', {
    name: 'twitter:description',
    content: description,
  });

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
