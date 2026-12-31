// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import type { NatalChart, SynastryChart } from '../types/chart';
import {
  buildBigThreeShareCardData,
  buildNatalShareCardData,
  buildSynastryShareCardData,
} from './shareCards';

function makeNatal(unknownTime = false): NatalChart {
  return {
    meta: {
      zodiac_mode: 'tropical',
      requested_house_system: unknownTime ? null : 'placidus',
      effective_house_system: unknownTime ? null : 'placidus',
      node_mode: 'true',
      include_minor_aspects: false,
      ayanamsa_degrees: null,
      latitude: 51.5074,
      longitude: -0.1278,
    },
    time: {
      local_datetime: '2000-01-01T12:00:00',
      timezone: 'Europe/London',
      utc_timestamp: '2000-01-01T12:00:00Z',
      utc_offset_seconds: 0,
      utc_offset_formatted: '+00:00',
      is_dst: false,
      tz_abbreviation: 'GMT',
      julian_day_ut: 2451545,
      unknown_time: unknownTime,
      warnings: [],
    },
    placements: [
      {
        point: 'sun',
        name: 'Sun',
        longitude: 280.3,
        latitude: 0,
        distance_au: 1,
        speed_longitude: 1,
        is_retrograde: false,
        motion: 'direct',
        zodiac: { longitude: 280.3, sign: 'capricorn', degree: 10, minute: 22, second: 8 },
        formatted_position: '10° Cap 22\' 08"',
        house: unknownTime ? null : 10,
        primary_dignity: 'peregrine',
        dignities: ['peregrine'],
      },
      {
        point: 'moon',
        name: 'Moon',
        longitude: 223.3,
        latitude: 0,
        distance_au: 0.0025,
        speed_longitude: 13,
        is_retrograde: false,
        motion: 'direct',
        zodiac: { longitude: 223.3, sign: 'scorpio', degree: 13, minute: 19, second: 26 },
        formatted_position: '13° Sco 19\' 26"',
        house: unknownTime ? null : 7,
        primary_dignity: 'fall',
        dignities: ['fall'],
      },
    ],
    angles: unknownTime
      ? null
      : {
          ascendant: {
            longitude: 24,
            zodiac: { longitude: 24, sign: 'aries', degree: 24, minute: 0, second: 53 },
            formatted_position: '24° Ari 00\' 53"',
          },
          midheaven: {
            longitude: 279,
            zodiac: { longitude: 279, sign: 'capricorn', degree: 9, minute: 29, second: 36 },
            formatted_position: '09° Cap 29\' 36"',
          },
          descendant: {
            longitude: 204,
            zodiac: { longitude: 204, sign: 'libra', degree: 24, minute: 0, second: 53 },
            formatted_position: '24° Lib 00\' 53"',
          },
          imum_coeli: {
            longitude: 99,
            zodiac: { longitude: 99, sign: 'cancer', degree: 9, minute: 29, second: 36 },
            formatted_position: '09° Can 29\' 36"',
          },
          armc: 280,
          vertex: {
            longitude: 195,
            zodiac: { longitude: 195, sign: 'libra', degree: 15, minute: 0, second: 0 },
            formatted_position: '15° Lib 00\' 00"',
          },
        },
    houses: null,
    part_of_fortune: null,
    chart_ruler: null,
    aspects: [
      {
        body_a: 'sun',
        body_b: 'saturn',
        aspect: 'trine',
        nature: 'harmonious',
        exact_angle: 120,
        separation: 120.03,
        orb: 0.03,
        max_orb: 7,
        motion: 'applying',
      },
    ],
    patterns: [
      { kind: 'stellium', members: ['sun', 'mercury', 'venus'], sign: 'aquarius', span_degrees: 12 },
    ],
    synthesis: {
      elements: {
        fire_planets: 3,
        earth_planets: 3,
        air_planets: 3,
        water_planets: 1,
        fire_weight: 3,
        earth_weight: 3,
        air_weight: 3,
        water_weight: 1,
      },
      modalities: {
        cardinal_planets: 3,
        fixed_planets: 5,
        mutable_planets: 2,
        cardinal_weight: 3,
        fixed_weight: 5,
        mutable_weight: 2,
      },
      retrograde_planets: [],
    },
    warnings: [],
  };
}

describe('shareCards data builders', () => {
  it('builds Natal share card summary for known and unknown birth times', () => {
    const known = buildNatalShareCardData(makeNatal(false));
    expect(known.bigThree[2]?.label).toBe('RISING');
    expect(known.bigThree[2]?.value).toContain('24° Ari');
    expect(known.tightestAspect).toContain('0.03°');
    expect(known.patterns[0]).toContain('Stellium in Aquarius');

    const unknown = buildNatalShareCardData(makeNatal(true));
    expect(unknown.bigThree[1]?.value).toContain('±6.5°');
    expect(unknown.bigThree[2]?.value).toContain('Solar Noon');
  });

  it('builds Synastry share card summary with double-whammies and tight aspects', () => {
    const syn: SynastryChart = {
      label_a: 'Alice',
      label_b: 'Bob',
      chart_a: makeNatal(false),
      chart_b: makeNatal(false),
      b_in_a_houses: null,
      a_in_b_houses: null,
      aspects: [
        {
          point_a: 'mars',
          point_b: 'pluto',
          aspect: 'conjunction',
          nature: 'major_neutral',
          exact_angle: 0,
          separation: 0.3,
          orb: 0.3,
          max_orb: 5,
          is_tight: true,
        },
      ],
      double_whammies: [
        {
          body_x: 'mars',
          body_y: 'pluto',
          a_x_to_b_y_aspect: 'conjunction',
          a_x_to_b_y_orb: 0.3,
          a_y_to_b_x_aspect: 'conjunction',
          a_y_to_b_x_orb: 1.96,
        },
      ],
      summary: {
        total_aspects: 43,
        tight_contacts: 16,
        conjunction_count: 15,
        harmonious_count: 10,
        challenging_count: 18,
        adjustment_count: 0,
        double_whammy_count: 1,
      },
      warnings: [],
    };

    const card = buildSynastryShareCardData(syn);
    expect(card.title).toBe('Alice ↔ Bob');
    expect(card.stats[0]?.value).toBe('43');
    expect(card.doubleWhammies[0]).toContain('Mars');
    expect(card.topAspects[0]).toContain('0.30°');
  });

  it('builds Big Three share card data for known and unknown birth times', () => {
    const known = buildBigThreeShareCardData(makeNatal(false));
    expect(known.cards).toHaveLength(3);
    expect(known.cards[0]?.role).toBe('sun');
    expect(known.cards[0]?.glyph).toBe('♑\uFE0E');
    expect(known.cards[0]?.archetype).toBe('The Architect');
    expect(known.cards[1]?.role).toBe('moon');
    expect(known.cards[1]?.archetype).toBe('The Investigator');
    expect(known.cards[2]?.role).toBe('rising');
    expect(known.cards[2]?.isUnknownTime).toBeUndefined();
    expect(known.signatureTagline).toBe(
      'The Architect Sun · The Investigator Moon · The Pioneer Rising',
    );
    expect(known.topPattern).toContain('Stellium in Aquarius');
    expect(known.watermark).toContain('natalischart.com');
    expect(
      known.cards.every((c) => c.shortSummary.endsWith('.') && c.shortSummary.length <= c.summary.length),
    ).toBe(true);

    const unknown = buildBigThreeShareCardData(makeNatal(true));
    expect(unknown.cards).toHaveLength(3);
    expect(unknown.cards[2]?.role).toBe('rising');
    expect(unknown.cards[2]?.isUnknownTime).toBe(true);
    expect(unknown.signatureTagline).toBe('The Architect Sun · The Investigator Moon');
  });
});
