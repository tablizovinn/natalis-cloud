// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import type { NatalChart, ZodiacSign } from '../types/chart';
import { BIG_THREE_BY_SIGN, extractBigThree } from './bigThreeCopy';

const ALL_SIGNS: ZodiacSign[] = [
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

function makeChartStub(unknownTime: boolean): NatalChart {
  return {
    time: { unknown_time: unknownTime },
    placements: [
      {
        point: 'sun',
        zodiac: { longitude: 279.6, sign: 'capricorn', degree: 9, minute: 36, second: 30 },
        formatted_position: "09° Cap 36' 30\"",
      },
      {
        point: 'moon',
        zodiac: { longitude: 195.7, sign: 'libra', degree: 15, minute: 41, second: 58 },
        formatted_position: "15° Lib 41' 58\"",
      },
    ],
    angles: unknownTime
      ? null
      : {
          ascendant: {
            zodiac: { longitude: 66.9, sign: 'gemini', degree: 6, minute: 55, second: 50 },
            formatted_position: "06° Gem 55' 50\"",
          },
        },
  } as unknown as NatalChart;
}

describe('bigThreeCopy', () => {
  it('defines plain-English Sun, Moon, and Rising copy for all 12 signs', () => {
    for (const sign of ALL_SIGNS) {
      const entry = BIG_THREE_BY_SIGN[sign];
      expect(entry.label.length).toBeGreaterThan(2);
      expect(entry.glyph.length).toBeGreaterThan(0);
      expect(entry.archetype.length).toBeGreaterThan(3);
      expect(entry.sun.length).toBeGreaterThan(20);
      expect(entry.moon.length).toBeGreaterThan(20);
      expect(entry.rising.length).toBeGreaterThan(20);
    }
  });

  it('extracts Sun, Moon, and Rising for timed charts', () => {
    const res = extractBigThree(makeChartStub(false));
    expect(res.sun?.sign).toBe('capricorn');
    expect(res.moon?.sign).toBe('libra');
    expect(res.rising?.sign).toBe('gemini');
    expect(res.rising?.copy.archetype).toBe('The Connector');
  });

  it('omits Rising when birth time is unknown', () => {
    const res = extractBigThree(makeChartStub(true));
    expect(res.sun?.sign).toBe('capricorn');
    expect(res.moon?.sign).toBe('libra');
    expect(res.rising).toBeNull();
  });
});
