// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import type {
  CompositeChart,
  NatalChart,
  ProgressedChart,
  SolarReturnChart,
  SynastryChart,
  TransitChart,
} from '../types/chart';
import {
  buildChartIdentityKey,
  buildSectionFocus,
  buildStatFocus,
  buildSuggestionChips,
} from './askContext';

function makeBaseChart(unknownTime = false): NatalChart {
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
      julian_day_ut: 2451545.0,
      unknown_time: unknownTime,
      warnings: [],
    },
    placements: [
      {
        point: 'sun',
        name: 'Sun',
        longitude: 280.3689,
        latitude: 0,
        distance_au: 0.983,
        speed_longitude: 1.019,
        is_retrograde: false,
        motion: 'direct',
        zodiac: { longitude: 280.3689, sign: 'capricorn', degree: 10, minute: 22, second: 8.1 },
        formatted_position: '10° Cap 22\' 08"',
        house: unknownTime ? null : 10,
        primary_dignity: 'peregrine',
        dignities: ['peregrine'],
      },
      {
        point: 'moon',
        name: 'Moon',
        longitude: 214.5,
        latitude: 0,
        distance_au: 0.0025,
        speed_longitude: 13.1,
        is_retrograde: false,
        motion: 'direct',
        zodiac: { longitude: 214.5, sign: 'scorpio', degree: 4, minute: 30, second: 0 },
        formatted_position: '04° Sco 30\' 00"',
        house: unknownTime ? null : 7,
        primary_dignity: 'fall',
        dignities: ['fall'],
      },
    ],
    angles: unknownTime
      ? null
      : {
          ascendant: {
            longitude: 24.0146,
            zodiac: { longitude: 24.0146, sign: 'aries', degree: 24, minute: 0, second: 52.5 },
            formatted_position: '24° Ari 00\' 53"',
          },
          midheaven: {
            longitude: 279.4932,
            zodiac: { longitude: 279.4932, sign: 'capricorn', degree: 9, minute: 29, second: 35.6 },
            formatted_position: '09° Cap 29\' 36"',
          },
          descendant: {
            longitude: 204.0146,
            zodiac: { longitude: 204.0146, sign: 'libra', degree: 24, minute: 0, second: 52.5 },
            formatted_position: '24° Lib 00\' 53"',
          },
          imum_coeli: {
            longitude: 99.4932,
            zodiac: { longitude: 99.4932, sign: 'cancer', degree: 9, minute: 29, second: 35.6 },
            formatted_position: '09° Can 29\' 36"',
          },
          armc: 280.32,
          vertex: {
            longitude: 195,
            zodiac: { longitude: 195, sign: 'libra', degree: 15, minute: 0, second: 0 },
            formatted_position: '15° Lib 00\' 00"',
          },
        },
    houses: null,
    part_of_fortune: null,
    chart_ruler: unknownTime
      ? null
      : { ascendant_sign: 'aries', traditional: 'mars', modern: 'mars' },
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
      {
        kind: 'stellium',
        members: ['sun', 'mercury', 'venus', 'mars'],
        sign: 'aquarius',
        span_degrees: 14.2,
      },
    ],
    synthesis: {
      elements: {
        fire_planets: 2,
        earth_planets: 3,
        air_planets: 3,
        water_planets: 2,
        fire_weight: 2,
        earth_weight: 4,
        air_weight: 3,
        water_weight: 3,
      },
      modalities: {
        cardinal_planets: 3,
        fixed_planets: 4,
        mutable_planets: 3,
        cardinal_weight: 4,
        fixed_weight: 5,
        mutable_weight: 3,
      },
      retrograde_planets: ['saturn'],
    },
    warnings: [],
  };
}

describe('askContext dynamic Q&A helpers', () => {
  it('omits ASC, house, and chart ruler chips in Unknown Birth Time mode', () => {
    const unknownChart = makeBaseChart(true);
    expect(buildStatFocus('rising', unknownChart)).toBeNull();
    const moonFocus = buildStatFocus('moon', unknownChart);
    expect(moonFocus?.summary).toContain('±6.5°');

    const chips = buildSuggestionChips('natal', unknownChart);
    expect(chips.length).toBeGreaterThanOrEqual(3);
    expect(chips.every((c) => !/ASC|Chart Ruler|House/i.test(c.label))).toBe(true);
    expect(chips.some((c) => /Sun & Moon/i.test(c.label))).toBe(true);
  });

  it('generates chart-aware suggestion chips for all 6 engines', () => {
    const natal = makeBaseChart(false);
    expect(buildSuggestionChips('natal', natal).some((c) => c.label.includes('Aquarius Stellium'))).toBe(true);
    expect(buildSuggestionChips('natal', natal).some((c) => c.label.includes('Chart Ruler: Mars'))).toBe(true);

    const transit: TransitChart = {
      natal,
      transit_time: natal.time,
      transit_placements: [
        {
          point: 'saturn',
          name: 'Saturn',
          longitude: 10,
          latitude: 0,
          speed_longitude: 0.1,
          is_retrograde: false,
          motion: 'direct',
          zodiac: { longitude: 10, sign: 'aries', degree: 10, minute: 0, second: 0 },
          formatted_position: '10° Ari 00\' 00"',
          natal_house: 1,
        },
      ],
      aspects: [
        {
          transit_body: 'saturn',
          natal_point: 'sun',
          aspect: 'square',
          nature: 'challenging',
          exact_angle: 90,
          separation: 90.4,
          orb: 0.4,
          max_orb: 5,
          motion: 'applying',
          is_peak_intensity: true,
        },
      ],
      peak_aspect_count: 1,
      warnings: [],
    };
    expect(buildSuggestionChips('transits', transit).some((c) => c.label.includes('Peak'))).toBe(true);

    const synastry: SynastryChart = {
      label_a: 'Alice',
      label_b: 'Bob',
      chart_a: natal,
      chart_b: natal,
      b_in_a_houses: [],
      a_in_b_houses: [],
      aspects: [
        {
          point_a: 'venus',
          point_b: 'mars',
          aspect: 'conjunction',
          nature: 'major_neutral',
          exact_angle: 0,
          separation: 0.5,
          orb: 0.5,
          max_orb: 6,
          is_tight: true,
        },
      ],
      double_whammies: [
        {
          body_x: 'venus',
          body_y: 'mars',
          a_x_to_b_y_aspect: 'conjunction',
          a_x_to_b_y_orb: 0.5,
          a_y_to_b_x_aspect: 'trine',
          a_y_to_b_x_orb: 1.1,
        },
      ],
      summary: {
        total_aspects: 1,
        tight_contacts: 1,
        conjunction_count: 1,
        harmonious_count: 0,
        challenging_count: 2,
        adjustment_count: 0,
        double_whammy_count: 1,
      },
      warnings: [],
    };
    expect(buildSuggestionChips('synastry', synastry).some((c) => c.label.includes('Double-Whammy'))).toBe(true);

    const prog: ProgressedChart = {
      natal,
      target_time: natal.time,
      age_years: 26.5,
      progressed_julian_day_ut: 2451571.5,
      progressed_armc: 300,
      progressed_angles: natal.angles,
      progressed_houses: null,
      lunar_phase: { phase: 'gibbous', label: 'Gibbous', elongation_degrees: 145.2 },
      placements: [],
      aspects_to_natal: [],
      progressed_aspects: [],
      exact_peak_count: 0,
      sign_change_count: 0,
      motion_change_count: 0,
      warnings: [],
    };
    expect(buildSuggestionChips('progressions', prog)[0]?.label).toContain('Gibbous');

    const sr: SolarReturnChart = {
      return_year: 2026,
      is_relocated: false,
      sun_convergence_arcsec: 0.00001,
      convergence_iterations: 4,
      natal,
      solar_return: natal,
      sr_asc_in_natal_house: 5,
      sr_mc_in_natal_house: 2,
      sr_in_natal_houses: [],
      aspects_to_natal: [],
      tight_aspect_count: 0,
      warnings: [],
    };
    expect(buildSuggestionChips('solar_return', sr)[0]?.label).toContain('Natal H5');

    const comp: CompositeChart = {
      label_a: 'Alice',
      label_b: 'Bob',
      reference_latitude: 51.5,
      reference_longitude: -0.1,
      inner_planet_hemisphere_adjusted: false,
      chart: natal,
      warnings: [],
    };
    expect(buildSuggestionChips('composite', comp).some((c) => c.label.includes('Comp Sun'))).toBe(true);

    // Distinct identity keys across engines.
    expect(buildChartIdentityKey('natal', natal)).not.toBe(buildChartIdentityKey('composite', comp));
    expect(buildSectionFocus({ index: 2, id: 'planetary_placements', title: 'All Planetary Placements' }, 'Test').label).toContain('Section 02');
  });
});
