// SPDX-License-Identifier: AGPL-3.0-or-later

//! Programmatic SEO Zodiac Sign Guide routes (36 pages: 12 Sun, 12 Moon, 12 Rising).

import type { ZodiacSign } from '../types/chart';
import { BIG_THREE_BY_SIGN, type SignBigThreeCopy } from './bigThreeCopy';
import { applyDocumentMeta, type SeoRouteFaq } from './seoRoutes';

export type SignGuideRole = 'sun' | 'moon' | 'rising';

export const ZODIAC_SIGN_SLUGS: readonly ZodiacSign[] = [
  'aries',
  'taurus',
  'gemini',
  'cancer',
  'leo',
  'virgo',
  'libra',
  'scorpio',
  'sagittarius',
  'capricorn',
  'aquarius',
  'pisces',
];

export interface SignGuideDetails {
  ruler: string;
  opposite: ZodiacSign;
  keywords: readonly string[];
  strengths: string;
  growthEdge: string;
  compatibilityNote: string;
}

export const SIGN_GUIDE_DETAILS: Readonly<Record<ZodiacSign, SignGuideDetails>> = {
  aries: {
    ruler: 'Mars',
    opposite: 'libra',
    keywords: ['Bold', 'Direct', 'Pioneering', 'Energetic'],
    strengths:
      'Courage under pressure, fast momentum, candor, and the rare willingness to take the first step when everyone else hesitates.',
    growthEdge:
      'Slowing down enough to finish long-arc projects, listen before reacting, and conserve energy for battles that genuinely matter.',
    compatibilityNote:
      'Fire signs (Leo, Sagittarius) match your pace and warmth, while Air signs (Gemini, Aquarius, Libra) spark curiosity and playful friction.',
  },
  taurus: {
    ruler: 'Venus',
    opposite: 'scorpio',
    keywords: ['Grounded', 'Loyal', 'Patient', 'Practical'],
    strengths:
      'Consistency, craftsmanship, emotional steadiness, and an uncanny instinct for building things that last.',
    growthEdge:
      'Staying open when plans shift unexpectedly and recognizing the difference between healthy patience and stubborn inertia.',
    compatibilityNote:
      'Earth signs (Virgo, Capricorn) share your appreciation for reliability, while Water signs (Cancer, Pisces, Scorpio) offer depth and devotion.',
  },
  gemini: {
    ruler: 'Mercury',
    opposite: 'sagittarius',
    keywords: ['Curious', 'Adaptable', 'Witty', 'Social'],
    strengths:
      'Mental agility, clear storytelling, connecting seemingly unrelated ideas, and putting new people at ease quickly.',
    growthEdge:
      'Focusing depth on one priority at a time and sitting with quieter emotions instead of immediately intellectualizing them.',
    compatibilityNote:
      'Air signs (Libra, Aquarius) keep conversation effortless, while Fire signs (Aries, Leo, Sagittarius) fuel adventure and spontaneity.',
  },
  cancer: {
    ruler: 'Moon',
    opposite: 'capricorn',
    keywords: ['Intuitive', 'Protective', 'Loyal', 'Nurturing'],
    strengths:
      'Deep emotional intelligence, steadfast loyalty, sharp memory for what matters, and creating warmth wherever you go.',
    growthEdge:
      'Speaking needs directly rather than hinting, and keeping healthy boundaries so care for others never drains your own reserves.',
    compatibilityNote:
      'Water signs (Scorpio, Pisces) understand your unspoken rhythms, while Earth signs (Taurus, Virgo, Capricorn) bring steadying structure.',
  },
  leo: {
    ruler: 'Sun',
    opposite: 'aquarius',
    keywords: ['Warm', 'Creative', 'Generous', 'Expressive'],
    strengths:
      'Heart-led confidence, natural leadership, fierce loyalty to loved ones, and an energizing talent for uplifting a room.',
    growthEdge:
      'Sharing the spotlight gracefully and validating your worth internally even when applause or praise is quiet.',
    compatibilityNote:
      'Fire signs (Aries, Sagittarius) celebrate your bold spirit, while Air signs (Gemini, Libra, Aquarius) bring fresh perspective and admiration.',
  },
  virgo: {
    ruler: 'Mercury',
    opposite: 'pisces',
    keywords: ['Observant', 'Helpful', 'Precise', 'Thoughtful'],
    strengths:
      'Pattern recognition, quiet dependability, practical problem-solving, and caring deeply through thoughtful follow-through.',
    growthEdge:
      'Softening perfectionism toward yourself and remembering that done well beats endlessly revised.',
    compatibilityNote:
      'Earth signs (Taurus, Capricorn) respect your competence, while Water signs (Cancer, Scorpio, Pisces) soften analysis with empathy.',
  },
  libra: {
    ruler: 'Venus',
    opposite: 'aries',
    keywords: ['Diplomatic', 'Balanced', 'Artistic', 'Fair'],
    strengths:
      'Seeing multiple perspectives, refining aesthetics, smoothing conflict with grace, and building genuinely reciprocal partnerships.',
    growthEdge:
      'Making decisive calls without over-polling everyone, and accepting that healthy honesty sometimes creates brief discomfort.',
    compatibilityNote:
      'Air signs (Gemini, Aquarius) mirror your social ease, while Fire signs (Leo, Sagittarius, Aries) add warmth and decisiveness.',
  },
  scorpio: {
    ruler: 'Mars / Pluto',
    opposite: 'taurus',
    keywords: ['Perceptive', 'Resilient', 'Focused', 'Private'],
    strengths:
      'Emotional fearlessness, unwavering loyalty, strategic focus, and an unmatched knack for uncovering the real story beneath the surface.',
    growthEdge:
      'Allowing trusted people in gradually rather than testing loyalty silently, and releasing old grudges once lessons are learned.',
    compatibilityNote:
      'Water signs (Cancer, Pisces) meet your depth, while Earth signs (Virgo, Capricorn, Taurus) provide grounding and steadfastness.',
  },
  sagittarius: {
    ruler: 'Jupiter',
    opposite: 'gemini',
    keywords: ['Optimistic', 'Candid', 'Curious', 'Free-Spirited'],
    strengths:
      'Big-picture vision, infectious humor, philosophical resilience, and turning unfamiliar experiences into wisdom.',
    growthEdge:
      'Balancing freedom with follow-through on everyday details, and wrapping blunt truths in a touch of tact.',
    compatibilityNote:
      'Fire signs (Aries, Leo) match your enthusiasm, while Air signs (Libra, Aquarius, Gemini) widen your horizons together.',
  },
  capricorn: {
    ruler: 'Saturn',
    opposite: 'cancer',
    keywords: ['Strategic', 'Disciplined', 'Reliable', 'Ambitious'],
    strengths:
      'Long-term planning, calm composure under pressure, quiet integrity, and steadily turning tough goals into tangible results.',
    growthEdge:
      'Celebrating milestones instead of immediately raising the bar, and sharing vulnerable feelings with your inner circle.',
    compatibilityNote:
      'Earth signs (Taurus, Virgo) admire your dedication, while Water signs (Scorpio, Pisces, Cancer) nurture your softer, private side.',
  },
  aquarius: {
    ruler: 'Saturn / Uranus',
    opposite: 'leo',
    keywords: ['Original', 'Independent', 'Inventive', 'Observant'],
    strengths:
      'Independent thinking, systems-level insight, loyal friendship, and championing ideas that move communities forward.',
    growthEdge:
      'Staying present with messy emotional moments instead of zooming out too far, and letting close bonds feel personal.',
    compatibilityNote:
      'Air signs (Gemini, Libra) thrive on your ideas, while Fire signs (Aries, Sagittarius, Leo) bring warmth and spontaneous spark.',
  },
  pisces: {
    ruler: 'Jupiter / Neptune',
    opposite: 'virgo',
    keywords: ['Empathetic', 'Imaginative', 'Intuitive', 'Gentle'],
    strengths:
      'Creative imagination, nuanced compassion, adaptability, and sensing unspoken emotional currents effortlessly.',
    growthEdge:
      'Anchoring big dreams in simple daily routines and keeping clear boundaries around other people’s moods.',
    compatibilityNote:
      'Water signs (Cancer, Scorpio) honor your sensitivity, while Earth signs (Taurus, Capricorn, Virgo) offer calm, grounding anchors.',
  },
};

export interface SignGuideRoute {
  path: string;
  role: SignGuideRole;
  sign: ZodiacSign;
  copy: SignBigThreeCopy;
  details: SignGuideDetails;
  title: string;
  description: string;
  heading: string;
  calculatorPath: string;
  faqs: readonly SeoRouteFaq[];
}

const ROLE_CONFIG: Readonly<
  Record<
    SignGuideRole,
    { slugPrefix: string; label: string; calcPath: string; meaningContext: string }
  >
> = {
  sun: {
    slugPrefix: 'sun-sign',
    label: 'Sun',
    calcPath: '/free-birth-chart',
    meaningContext: 'core identity, vitality, conscious direction, and life purpose',
  },
  moon: {
    slugPrefix: 'moon-sign',
    label: 'Moon',
    calcPath: '/moon-sign-calculator',
    meaningContext: 'emotional instincts, comfort habits, inner needs, and private reactions',
  },
  rising: {
    slugPrefix: 'rising-sign',
    label: 'Rising',
    calcPath: '/rising-sign-calculator',
    meaningContext: 'first impressions, instinctive approach to new situations, and your 1st house',
  },
};

export function buildSignGuideRoute(role: SignGuideRole, sign: ZodiacSign): SignGuideRoute {
  const copy = BIG_THREE_BY_SIGN[sign];
  const details = SIGN_GUIDE_DETAILS[sign];
  const roleMeta = ROLE_CONFIG[role];
  const roleWord = roleMeta.label;
  const heading =
    role === 'rising'
      ? `${copy.label} Rising (Ascendant) Meaning & Traits`
      : `${copy.label} ${roleWord} Sign Meaning & Traits`;
  const title =
    role === 'rising'
      ? `${copy.label} Rising (Ascendant): Traits & Chart — NatalisChart`
      : `${copy.label} ${roleWord} Sign: Traits & Meaning — NatalisChart`;
  const description = `${copy.label} ${roleWord} (${copy.archetype}): ${copy.element} · ${copy.modality} traits, strengths & free chart calculator.`;
  const faqs: SeoRouteFaq[] = [
    {
      q: `What does ${copy.label} ${roleWord} mean in a birth chart?`,
      a: `${copy.label} ${roleWord} shapes your ${roleMeta.meaningContext} through the ${copy.element} ${copy.modality} style of ${copy.label} (${copy.archetype}), guided by ruler ${details.ruler}.`,
    },
    {
      q: `How do I check if I have ${copy.label} ${roleWord}?`,
      a:
        role === 'rising'
          ? `Enter your exact birth date, time, and city in our free Rising Sign Calculator. Because the Ascendant shifts every 2 hours, birth time is essential to confirm ${copy.label} Rising.`
          : `Enter your birth date and location in our free NatalisChart calculator to verify your exact ${copy.label} ${roleWord} degree in both Tropical and Sidereal (Lahiri) zodiacs.`,
    },
    {
      q: `Is ${copy.label} ${roleWord} different in Sidereal astrology?`,
      a: `Possibly. Sidereal (Lahiri) applies a ~24° precession offset compared to Tropical astrology, so roughly 80% of charts shift at least one sign. Toggle Sidereal free in NatalisChart to compare both.`,
    },
  ];

  return {
    path: `/${roleMeta.slugPrefix}/${sign}`,
    role,
    sign,
    copy,
    details,
    title,
    description,
    heading,
    calculatorPath: roleMeta.calcPath,
    faqs,
  };
}

export function matchSignGuideRoute(pathname: string): SignGuideRoute | null {
  const clean = (pathname.replace(/\/+$/, '') || '/').toLowerCase();
  const match = clean.match(/^\/(sun|moon|rising)-sign\/([a-z]+)$/);
  if (!match) return null;
  const role = match[1] as SignGuideRole;
  const signCandidate = match[2] as ZodiacSign;
  if (!ZODIAC_SIGN_SLUGS.includes(signCandidate)) return null;
  return buildSignGuideRoute(role, signCandidate);
}

export function applySignGuideDocumentMeta(route: SignGuideRoute): void {
  applyDocumentMeta(route.title, route.description, route.path);
}
