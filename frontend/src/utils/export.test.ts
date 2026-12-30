// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { buildMarkdownReport } from './export';
import type { NatalChart } from '../types/chart';

describe('Markdown report export (FR-009)', () => {
  it('preserves exact degrees, angles, aspects, and AI reading sections', () => {
    const chart: NatalChart = {
      meta: {
        zodiac_mode: 'tropical',
        requested_house_system: 'placidus',
        effective_house_system: 'placidus',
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
        unknown_time: false,
        warnings: [],
      },
      placements: [
        {
          point: 'sun',
          name: 'Sun',
          longitude: 280.3689,
          latitude: 0,
          distance_au: 0.983,
          speed_longitude: 1.0194,
          is_retrograde: false,
          motion: 'direct',
          zodiac: { longitude: 280.3689, sign: 'capricorn', degree: 10, minute: 22, second: 8.1 },
          formatted_position: '10° Cap 22\' 08"',
          house: 10,
          primary_dignity: 'peregrine',
          dignities: ['peregrine'],
        },
      ],
      angles: {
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
      houses: {
        requested_system: 'placidus',
        effective_system: 'placidus',
        zodiac_mode: 'tropical',
        cusps: Array.from({ length: 12 }, (_, i) => i * 30),
        cusps_zodiac: Array.from({ length: 12 }, (_, i) => ({
          longitude: i * 30,
          sign: 'aries' as const,
          degree: 0,
          minute: 0,
          second: 0,
        })),
        ascendant: 24.0146,
        midheaven: 279.4932,
        descendant: 204.0146,
        imum_coeli: 99.4932,
        armc: 280.32,
        vertex: 195,
        warnings: [],
      },
      part_of_fortune: null,
      chart_ruler: null,
      aspects: [
        {
          body_a: 'sun',
          body_b: 'midheaven',
          aspect: 'conjunction',
          nature: 'major_neutral',
          exact_angle: 0,
          separation: 0.88,
          orb: 0.88,
          max_orb: 8,
          motion: 'separating',
        },
      ],
      patterns: [],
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
        retrograde_planets: [],
      },
      warnings: [],
    };

    const md = buildMarkdownReport(chart, [
      { title: '1. Core Identity & Angles', text: 'Sun sits culminant on the Midheaven.' },
    ]);
    expect(md).toContain("10° Cap 22' 08\"");
    expect(md).toContain("24° Ari 00' 53\"");
    expect(md).toContain('0.88°');
    expect(md).toContain('Sun sits culminant on the Midheaven.');
    expect(md).toContain('GeoNames (CC-BY 4.0)');

    // Verify optional Phase 6 overlay modules are included cleanly when present.
    const mdWithOverlays = buildMarkdownReport(chart, [], {
      solarReturn: {
        return_year: 2026,
        is_relocated: false,
        sun_convergence_arcsec: 0.000009,
        convergence_iterations: 4,
        natal: chart,
        solar_return: chart,
        sr_asc_in_natal_house: 1,
        sr_mc_in_natal_house: 10,
        sr_in_natal_houses: null,
        aspects_to_natal: [],
        tight_aspect_count: 0,
        warnings: [],
      },
      composite: {
        label_a: 'London',
        label_b: 'New Delhi',
        reference_latitude: 40.06,
        reference_longitude: 38.54,
        inner_planet_hemisphere_adjusted: false,
        chart,
        warnings: [],
      },
    });
    expect(mdWithOverlays).toContain('## Solar Return 2026');
    expect(mdWithOverlays).toContain('0.00001"');
    expect(mdWithOverlays).toContain('## Composite (Midpoint) Chart (London + New Delhi)');
    expect(mdWithOverlays).not.toContain('## Chart Q&A Transcript');

    // Verify Q&A transcript is appended cleanly when present while preserving exact degrees.
    const mdWithQa = buildMarkdownReport(chart, [], {
      qaMessages: [
        {
          role: 'user',
          content: 'What does my Sun–Midheaven conjunction mean?',
          focusLabel: 'Tightest Aspect · ☉ ☌ MC (0.88°)',
          engine: 'natal',
        },
        {
          role: 'assistant',
          content: "Sun at 10° Cap 22' 08\" tightly activates your Midheaven (0.88°).",
          engine: 'natal',
        },
      ],
    });
    expect(mdWithQa).toContain('## Chart Q&A Transcript');
    expect(mdWithQa).toContain('### Q1: What does my Sun–Midheaven conjunction mean?');
    expect(mdWithQa).toContain("10° Cap 22' 08\"");
  });
});
