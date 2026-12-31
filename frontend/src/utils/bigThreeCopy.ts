// SPDX-License-Identifier: AGPL-3.0-or-later

//! Plain-English, deterministic archetype summaries for the Sun, Moon, and Rising "Big Three".

import type { NatalChart, ZodiacSign } from '../types/chart';

export interface SignBigThreeCopy {
  label: string;
  glyph: string;
  element: 'Fire' | 'Earth' | 'Air' | 'Water';
  modality: 'Cardinal' | 'Fixed' | 'Mutable';
  archetype: string;
  sun: string;
  moon: string;
  rising: string;
}

export const BIG_THREE_BY_SIGN: Readonly<Record<ZodiacSign, SignBigThreeCopy>> = {
  aries: {
    label: 'Aries',
    glyph: '♈\uFE0E',
    element: 'Fire',
    modality: 'Cardinal',
    archetype: 'The Pioneer',
    sun: 'You lead with directness, courage, and a drive to start things from scratch. Momentum, honesty, and independent challenges bring out your strongest sense of purpose.',
    moon: 'Your emotions move quickly and flare hot, then clear just as fast. Physical movement, autonomy, and tackling tension head-on help you feel emotionally steady.',
    rising: 'People meet you as energetic, decisive, and unafraid to go first. Your instinctive style is candid and action-oriented, setting a brisk pace in new rooms.',
  },
  taurus: {
    label: 'Taurus',
    glyph: '♉\uFE0E',
    element: 'Earth',
    modality: 'Fixed',
    archetype: 'The Builder',
    sun: 'You value reliability, tangible results, and lasting quality over quick thrills. Steady effort, comfort, and loyalty form the backbone of how you define success.',
    moon: 'Emotional security comes from calm routines, sensory comfort, and people who keep their word. You prefer taking your time to process feelings rather than being rushed.',
    rising: 'You come across as grounded, composed, and quietly reassuring. Others notice your steady presence, taste for simplicity, and patience under pressure.',
  },
  gemini: {
    label: 'Gemini',
    glyph: '♊\uFE0E',
    element: 'Air',
    modality: 'Mutable',
    archetype: 'The Connector',
    sun: 'Curiosity, adaptability, and lively conversation fuel your sense of identity. You thrive when learning across multiple interests and translating ideas between people.',
    moon: 'You process feelings by talking, writing, and naming what is happening mentally. Variety, humor, and stimulating exchanges keep your mood light and engaged.',
    rising: 'First impressions highlight your quick wit, alertness, and approachable charm. You tend to enter new situations by asking sharp questions and reading the room fast.',
  },
  cancer: {
    label: 'Cancer',
    glyph: '♋\uFE0E',
    element: 'Water',
    modality: 'Cardinal',
    archetype: 'The Protector',
    sun: 'Deep loyalty, intuition, and care for your inner circle shape who you are. You invest wholeheartedly in building meaningful bonds and places that feel like home.',
    moon: 'Your inner world is sensitive, perceptive, and closely tied to memory and belonging. Quiet recovery time and trusted relationships recharge your emotional battery.',
    rising: 'You project warmth, attentiveness, and a subtle protective instinct. People often sense you are empathetic right away, even while you keep your softest side guarded.',
  },
  leo: {
    label: 'Leo',
    glyph: '♌\uFE0E',
    element: 'Fire',
    modality: 'Fixed',
    archetype: 'The Creator',
    sun: 'Self-expression, generosity, and creative pride sit at the center of your identity. You shine brightest when you can create boldly, inspire others, and lead from the heart.',
    moon: 'You feel most alive when appreciated, encouraged, and free to express affection openly. Warmth, loyalty, and creative play help soothe emotional stress.',
    rising: 'You naturally carry noticeable warmth, poise, and expressive confidence. Even without trying, your presence tends to brighten a space and draw attention.',
  },
  virgo: {
    label: 'Virgo',
    glyph: '♍\uFE0E',
    element: 'Earth',
    modality: 'Mutable',
    archetype: 'The Craftsman',
    sun: 'You find meaning in discernment, competence, and making complex things work better. Practical care, sharp observation, and thoughtful craftsmanship define your path.',
    moon: 'Inner calm arrives when your environment, plans, and thoughts feel organized. Small acts of usefulness and clear problem-solving help you settle anxious energy.',
    rising: 'Others experience you as observant, capable, and refreshingly understated. You notice details most people miss and tend to offer helpful, grounded solutions.',
  },
  libra: {
    label: 'Libra',
    glyph: '♎\uFE0E',
    element: 'Air',
    modality: 'Cardinal',
    archetype: 'The Strategist',
    sun: 'Balance, fairness, and thoughtful partnership guide how you show up in the world. You naturally weigh multiple sides of a story and gravitate toward harmony and elegance.',
    moon: 'Emotional peace depends on mutual respect, kindness, and balanced give-and-take. Tension in close relationships weighs on you, pushing you to restore rapport.',
    rising: 'You make a polished, diplomatic, and easy-going first impression. People are drawn to your social grace, eye for aesthetics, and natural sense of fairness.',
  },
  scorpio: {
    label: 'Scorpio',
    glyph: '♏\uFE0E',
    element: 'Water',
    modality: 'Fixed',
    archetype: 'The Investigator',
    sun: 'Depth, resilience, and a drive for emotional honesty define your core character. You prefer meaningful transformation and real trust over surface-level interactions.',
    moon: 'Your feelings run deep, private, and intensely loyal once trust is earned. Solitude, honesty, and getting to the real root of an issue help you release heavy moods.',
    rising: 'People sense quiet intensity, focus, and sharp perception the moment they meet you. You often keep cards close to your chest while reading unspoken dynamics clearly.',
  },
  sagittarius: {
    label: 'Sagittarius',
    glyph: '♐\uFE0E',
    element: 'Fire',
    modality: 'Mutable',
    archetype: 'The Explorer',
    sun: 'You are driven by freedom, big-picture meaning, and expanding your horizons. Learning through travel, philosophy, and bold experiences keeps your spirit energized.',
    moon: 'Optimism and open space help you bounce back from emotional setbacks. You need room to breathe, laugh, and see a hopeful future ahead.',
    rising: 'Your first impression is candid, upbeat, and adventurous. Others often find you refreshing for your big vision, blunt honesty, and contagious curiosity.',
  },
  capricorn: {
    label: 'Capricorn',
    glyph: '♑\uFE0E',
    element: 'Earth',
    modality: 'Cardinal',
    archetype: 'The Architect',
    sun: 'Long-term ambition, self-mastery, and quiet responsibility anchor your identity. You earn respect by playing the long game and turning tough goals into solid achievements.',
    moon: 'You handle feelings with composure and prefer steady action over dramatic displays. Respect, dependability, and private downtime help you decompress.',
    rising: 'You come across as mature, focused, and quietly authoritative. People quickly trust your judgment and notice your dry humor once you relax.',
  },
  aquarius: {
    label: 'Aquarius',
    glyph: '♒\uFE0E',
    element: 'Air',
    modality: 'Fixed',
    archetype: 'The Innovator',
    sun: 'Originality, independent thinking, and a vision for how things could be better guide you. You value authenticity, friendship, and solving problems unconventionally.',
    moon: 'You often step back to observe your emotions objectively before opening up. Mental freedom, supportive communities, and unique outlets help you feel understood.',
    rising: 'First impressions mark you as original, observant, and comfortably different. People notice your calm curiosity and refusal to follow crowds blindly.',
  },
  pisces: {
    label: 'Pisces',
    glyph: '♓\uFE0E',
    element: 'Water',
    modality: 'Mutable',
    archetype: 'The Visionary',
    sun: 'Imagination, compassion, and subtle intuition sit at the core of who you are. You absorb nuance easily and thrive through creativity, empathy, and quiet meaning.',
    moon: 'Your emotional radar is porous, creative, and deeply sensitive to atmosphere. Music, nature, rest, and gentle boundaries keep your energy clear.',
    rising: 'Others perceive you as gentle, imaginative, and softly approachable. Your presence invites openness, reflecting different facets depending on who is across from you.',
  },
};

export interface BigThreeItem {
  role: 'sun' | 'moon' | 'rising';
  heading: string;
  subtitle: string;
  sign: ZodiacSign;
  formattedPosition: string;
  copy: SignBigThreeCopy;
  summary: string;
}

export interface BigThreeResult {
  sun: BigThreeItem | null;
  moon: BigThreeItem | null;
  rising: BigThreeItem | null;
}

export function extractBigThree(chart: NatalChart): BigThreeResult {
  const sunPlacement = chart.placements.find((p) => p.point === 'sun') ?? null;
  const moonPlacement = chart.placements.find((p) => p.point === 'moon') ?? null;
  const asc = !chart.time.unknown_time && chart.angles ? chart.angles.ascendant : null;

  const sun: BigThreeItem | null = sunPlacement
    ? {
        role: 'sun',
        heading: 'Sun Sign',
        subtitle: 'Core Identity & Drive',
        sign: sunPlacement.zodiac.sign,
        formattedPosition: sunPlacement.formatted_position,
        copy: BIG_THREE_BY_SIGN[sunPlacement.zodiac.sign],
        summary: BIG_THREE_BY_SIGN[sunPlacement.zodiac.sign].sun,
      }
    : null;

  const moon: BigThreeItem | null = moonPlacement
    ? {
        role: 'moon',
        heading: 'Moon Sign',
        subtitle: 'Emotions & Inner Needs',
        sign: moonPlacement.zodiac.sign,
        formattedPosition: moonPlacement.formatted_position,
        copy: BIG_THREE_BY_SIGN[moonPlacement.zodiac.sign],
        summary: BIG_THREE_BY_SIGN[moonPlacement.zodiac.sign].moon,
      }
    : null;

  const rising: BigThreeItem | null = asc
    ? {
        role: 'rising',
        heading: 'Rising Sign',
        subtitle: 'First Impression & Style',
        sign: asc.zodiac.sign,
        formattedPosition: asc.formatted_position,
        copy: BIG_THREE_BY_SIGN[asc.zodiac.sign],
        summary: BIG_THREE_BY_SIGN[asc.zodiac.sign].rising,
      }
    : null;

  return { sun, moon, rising };
}
