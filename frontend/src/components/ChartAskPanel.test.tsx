// SPDX-License-Identifier: AGPL-3.0-or-later

import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useChartAsk } from '../hooks/useChartAsk';
import type { NatalChart, NatalChartApiRequest } from '../types/chart';
import { buildChartIdentityKey, buildSuggestionChips } from '../utils/askContext';
import { InterpretationPanel } from './InterpretationPanel';

function makeChart(unknownTime = false): NatalChart {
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
}

const SAMPLE_REQ: NatalChartApiRequest = {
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

function FullReaderHarness({
  unknownTime = false,
  llmOnline = true,
}: {
  unknownTime?: boolean;
  llmOnline?: boolean;
}) {
  const chart = makeChart(unknownTime);
  const askController = useChartAsk({
    engine: 'natal',
    chartData: chart,
    chartIdentityKey: buildChartIdentityKey('natal', chart),
  });
  return (
    <InterpretationPanel
      chartRequest={SAMPLE_REQ}
      chart={chart}
      llmOnline={llmOnline}
      variant="full"
      askController={askController}
      askEngine="natal"
      availableEngines={[{ id: 'natal', label: 'Natal Chart' }]}
      suggestionChips={buildSuggestionChips('natal', chart)}
    />
  );
}

describe('InterpretationPanel + ChartAskPanel Q&A flows', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('switches between Full Report + Q&A and Ask Chart Only modes and toggles Focus Pill from stat cards', async () => {
    const user = userEvent.setup();
    render(<FullReaderHarness />);

    expect(screen.getByRole('button', { name: 'Explain Full Chart' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Ask Chart Only' }));
    expect(screen.queryByRole('button', { name: 'Explain Full Chart' })).not.toBeInTheDocument();

    // Clicking Tightest Aspect stat card sets a removable gold Focus Pill.
    await user.click(screen.getByRole('button', { name: /Tightest Aspect/i }));
    expect(screen.getByText(/Focus: Tightest Aspect/i)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Clear focus' }));
    expect(screen.queryByText(/Focus: Tightest Aspect/i)).not.toBeInTheDocument();
  });

  it('omits Rising stat ask button and ASC chips in Unknown Birth Time mode', () => {
    render(<FullReaderHarness unknownTime />);
    expect(screen.queryByRole('button', { name: /Rising/i })).not.toBeInTheDocument();
    expect(screen.getByText(/Solar Noon \(No ASC\)/i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Chart Ruler/i })).not.toBeInTheDocument();
  });

  it('surfaces explicit HTTP 503 offline diagnostic and HTTP 429 retry countdown', async () => {
    const user = userEvent.setup();
    vi.stubGlobal(
      'fetch',
      vi
        .fn()
        .mockResolvedValueOnce(
          new Response(
            JSON.stringify({
              code: 'llm_unavailable',
              message: 'local LLM server is offline',
              details: { fallback_policy: 'zero_fallback' },
            }),
            { status: 503, headers: { 'Content-Type': 'application/json' } },
          ),
        )
        .mockResolvedValueOnce(
          new Response(
            JSON.stringify({
              code: 'rate_limited',
              message: 'Too many requests',
              details: { retry_after_seconds: 5 },
            }),
            {
              status: 429,
              headers: { 'Content-Type': 'application/json', 'Retry-After': '5' },
            },
          ),
        ),
    );

    render(<FullReaderHarness llmOnline={false} />);
    const input = screen.getByLabelText(/Ask a question about this chart/i);
    await user.type(input, 'Explain my Sun');
    await user.click(screen.getByRole('button', { name: 'Ask' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/503 llm_unavailable/i);

    await user.type(input, 'Try again');
    await user.click(screen.getByRole('button', { name: 'Ask' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/429 rate_limited/i);
    expect(screen.getByRole('button', { name: /Retry \(5s\)/i })).toBeDisabled();
  });

  it('aborts an active SSE Q&A stream cleanly when clicking Stop', async () => {
    const user = userEvent.setup();
    let aborted = false;

    vi.stubGlobal(
      'fetch',
      vi.fn().mockImplementation((_url: string, init?: RequestInit) => {
        const signal = init?.signal;
        const stream = new ReadableStream<Uint8Array>({
          start(controller) {
            const encoder = new TextEncoder();
            controller.enqueue(
              encoder.encode('event: queue\ndata: {"status":"started","position":0,"ahead":0,"max_concurrency":1}\n\n'),
            );
            controller.enqueue(
              encoder.encode('event: token\ndata: {"section":"qa","text":"First grounded token"}\n\n'),
            );
            signal?.addEventListener('abort', () => {
              aborted = true;
              controller.error(new DOMException('Aborted', 'AbortError'));
            });
          },
        });
        return Promise.resolve(
          new Response(stream, {
            status: 200,
            headers: { 'Content-Type': 'text/event-stream' },
          }),
        );
      }),
    );

    render(<FullReaderHarness />);
    const input = screen.getByLabelText(/Ask a question about this chart/i);
    await user.type(input, 'What drives my Sun?');
    await user.click(screen.getByRole('button', { name: 'Ask' }));

    expect(await screen.findByText(/First grounded token/i)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Stop' }));

    await waitFor(() => {
      expect(aborted).toBe(true);
    });
    expect(screen.getByText('Stopped')).toBeInTheDocument();
  });

  it('supports Style/Tone toggles, Tabbed/All Sections layout, and Aspect matrix filters', async () => {
    const user = userEvent.setup();
    render(<FullReaderHarness />);

    expect(screen.getByText('Executive Snapshot')).toBeInTheDocument();
    const digestBtn = screen.getByRole('button', { name: 'Visual Digest' });
    const plainBtn = screen.getByRole('button', { name: 'Plain English' });
    await user.click(digestBtn);
    await user.click(plainBtn);
    expect(digestBtn).toHaveAttribute('aria-pressed', 'true');
    expect(plainBtn).toHaveAttribute('aria-pressed', 'true');

    // Switch to All Sections so Section 02 placements & Section 03 aspects are both rendered
    await user.click(screen.getByRole('button', { name: 'All Sections' }));
    expect(screen.getByLabelText('Planetary placement visual cards')).toBeInTheDocument();
    expect(screen.getByLabelText('Interactive aspect matrix')).toBeInTheDocument();

    // Filter aspects to Hard (sample chart only has a harmonious trine)
    await user.click(screen.getByRole('button', { name: 'Hard' }));
    expect(screen.getByText(/No aspects match this filter/i)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Tightest ≤ 1°' }));
    expect(screen.getByText(/Sun Trine Saturn/i)).toBeInTheDocument();
  });
});
