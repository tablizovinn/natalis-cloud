// SPDX-License-Identifier: AGPL-3.0-or-later

import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { NatalWheel } from './NatalWheel';
import { InterpretationPanel } from './InterpretationPanel';
import type { NatalChart, NatalChartApiRequest } from '../types/chart';

function makeSampleChart(unknownTime = false): NatalChart {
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
        latitude: 0.0,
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
        point: 'saturn',
        name: 'Saturn',
        longitude: 40.3957,
        latitude: -2.44,
        distance_au: 8.5,
        speed_longitude: -0.0199,
        is_retrograde: true,
        motion: 'retrograde',
        zodiac: { longitude: 40.3957, sign: 'taurus', degree: 10, minute: 23, second: 44.4 },
        formatted_position: '10° Tau 23\' 44"',
        house: unknownTime ? null : 1,
        primary_dignity: 'peregrine',
        dignities: ['peregrine'],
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
            longitude: 195.0,
            zodiac: { longitude: 195.0, sign: 'libra', degree: 15, minute: 0, second: 0 },
            formatted_position: '15° Lib 00\' 00"',
          },
        },
    houses: unknownTime
      ? null
      : {
          requested_system: 'placidus',
          effective_system: 'placidus',
          zodiac_mode: 'tropical',
          cusps: [24, 61, 82, 99, 119, 147, 204, 241, 262, 279, 299, 327],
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
          vertex: 195.0,
          warnings: [],
        },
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
        separation: 120.0268,
        orb: 0.03,
        max_orb: 7,
        motion: 'applying',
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
      retrograde_planets: ['saturn'],
    },
    warnings: [],
  };
}

describe('NatalWheel interactive SVG component', () => {
  it('renders house cusps/angles and updates accessible inspector on planet click', async () => {
    const user = userEvent.setup();
    render(<NatalWheel chart={makeSampleChart(false)} />);

    expect(screen.getByText('ASC')).toBeInTheDocument();
    const sunNode = screen.getByRole('button', { name: /Sun at 10° Cap 22' 08", House 10/i });
    await user.click(sunNode);

    expect(screen.getByText(/10° Cap 22' 08"/)).toBeInTheDocument();
    expect(screen.getByText(/0\.03° applying/i)).toBeInTheDocument();
  });

  it('omits houses and ASC/MC badges in unknown birth time mode (FR-005)', () => {
    render(<NatalWheel chart={makeSampleChart(true)} />);
    expect(screen.queryByText('ASC')).not.toBeInTheDocument();
    expect(screen.queryByText('MC')).not.toBeInTheDocument();
  });
});

describe('InterpretationPanel zero-fallback 503 diagnostics', () => {
  it('displays explicit HTTP 503 diagnostic error when local LLM is offline', async () => {
    const user = userEvent.setup();
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(
        JSON.stringify({
          code: 'llm_unavailable',
          message: 'local LLM server is offline at http://127.0.0.1:8080/health',
          details: { fallback_policy: 'zero_fallback' },
        }),
        { status: 503, headers: { 'Content-Type': 'application/json' } },
      ),
    );
    vi.stubGlobal('fetch', mockFetch);

    const req: NatalChartApiRequest = {
      date: '2000-01-01',
      time: '12:00:00',
      unknown_time: false,
      timezone: 'Europe/London',
      disambiguation: null,
      latitude: 51.5074,
      longitude: -0.1278,
      zodiac_mode: 'tropical',
      house_system: 'placidus',
      polar_fallback: 'porphyry',
      node_mode: 'true',
      include_minor_aspects: false,
    };

    render(<InterpretationPanel chartRequest={req} llmOnline={false} />);
    await user.click(screen.getByRole('button', { name: /Explain Full Chart/i }));

    expect(await screen.findByRole('alert')).toHaveTextContent(/503 llm_unavailable/i);
    vi.unstubAllGlobals();
  });
});
