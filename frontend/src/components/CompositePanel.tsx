// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  NatalisApiError,
  computeCompositeChart,
  searchLocations,
  streamCompositeInterpretation,
} from '../api/client';
import type {
  CompositeChart,
  LocationRecord,
  NatalChartApiRequest,
  SaasErrorBanner,
  SectionDescriptor,
  SseQueuePayload,
  SynastryApiRequest,
} from '../types/chart';
import {
  formatDecimalCoord,
  isPlainDecimal,
  parseCoordinate,
  parseCoordinatePair,
} from '../utils/coordinates';
import { downloadChartPng, downloadChartSvg } from '../utils/export';
import { ChartTables } from './ChartTables';
import { MarkdownProse } from './MarkdownProse';
import { NatalWheel } from './NatalWheel';
import { SaasGateBanner } from './SaasGateBanner';
import type { PartnerBFormState } from '../utils/partnerState';

interface CompositePanelProps {
  natalRequest: NatalChartApiRequest;
  composite: CompositeChart | null;
  onCompositeChange: (chart: CompositeChart | null) => void;
  llmOnline: boolean | null;
  partnerB?: PartnerBFormState;
  onPartnerBChange?: (next: PartnerBFormState) => void;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
  onUsageUpdated?: () => void;
}

interface PartnerPreset {
  id: string;
  label: string;
  partnerName: string;
  date: string;
  time: string;
  cityLabel: string;
  latitude: number;
  longitude: number;
  timezone: string;
}

const PARTNER_PRESETS: PartnerPreset[] = [
  {
    id: 'stellium-1962',
    label: '1962 Aquarius Stellium',
    partnerName: 'New Delhi 1962',
    date: '1962-02-05',
    time: '05:30:00',
    cityLabel: 'New Delhi, IN',
    latitude: 28.6139,
    longitude: 77.209,
    timezone: 'Asia/Kolkata',
  },
  {
    id: 'sydney-1995',
    label: 'Sydney 1995',
    partnerName: 'Sydney 1995',
    date: '1995-07-14',
    time: '19:45:00',
    cityLabel: 'Sydney, AU',
    latitude: -33.8688,
    longitude: 151.2093,
    timezone: 'Australia/Sydney',
  },
  {
    id: 'johannesburg-2026',
    label: 'Johannesburg 2026',
    partnerName: 'Johannesburg 2026',
    date: '2026-03-01',
    time: '08:00:00',
    cityLabel: 'Johannesburg, ZA',
    latitude: -26.2041,
    longitude: 28.0473,
    timezone: 'Africa/Johannesburg',
  },
];

const DEFAULT_COMPOSITE_SECTIONS: SectionDescriptor[] = [
  { index: 1, id: 'composite_core_identity', title: 'Shared Purpose: Composite Sun, Moon & Angles' },
  { index: 2, id: 'composite_placements_houses', title: 'All Composite Planets & House Emphasis' },
  {
    index: 3,
    id: 'composite_aspects_destiny',
    title: 'Composite Aspect Matrix, Patterns & Unfiltered Verdict',
  },
];

export function CompositePanel({
  natalRequest,
  composite,
  onCompositeChange,
  llmOnline,
  partnerB,
  onPartnerBChange,
  onOpenAuth,
  onOpenAccount,
  onUsageUpdated,
}: CompositePanelProps) {
  const [innerLabelA, setInnerLabelA] = useState('Person A');
  const [innerLabelB, setInnerLabelB] = useState('Person B');
  const [innerDateB, setInnerDateB] = useState('1995-07-14');
  const [innerTimeB, setInnerTimeB] = useState('19:45:00');
  const [innerUnknownTimeB, setInnerUnknownTimeB] = useState(false);
  const [innerCityQueryB, setInnerCityQueryB] = useState('Sydney, AU');
  const [innerLatitudeB, setInnerLatitudeB] = useState('-33.8688');
  const [innerLongitudeB, setInnerLongitudeB] = useState('151.2093');
  const [innerTimezoneB, setInnerTimezoneB] = useState('Australia/Sydney');

  const labelA = partnerB?.labelA ?? innerLabelA;
  const labelB = partnerB?.labelB ?? innerLabelB;
  const dateB = partnerB?.date ?? innerDateB;
  const timeB = partnerB?.time ?? innerTimeB;
  const unknownTimeB = partnerB?.unknownTime ?? innerUnknownTimeB;
  const cityQueryB = partnerB?.cityQuery ?? innerCityQueryB;
  const latitudeB = partnerB?.latitude ?? innerLatitudeB;
  const longitudeB = partnerB?.longitude ?? innerLongitudeB;
  const timezoneB = partnerB?.timezone ?? innerTimezoneB;

  const patchPartnerB = (patch: Partial<PartnerBFormState>) => {
    if (partnerB && onPartnerBChange) {
      onPartnerBChange({ ...partnerB, ...patch });
    }
    if (patch.labelA !== undefined) setInnerLabelA(patch.labelA);
    if (patch.labelB !== undefined) setInnerLabelB(patch.labelB);
    if (patch.date !== undefined) setInnerDateB(patch.date);
    if (patch.time !== undefined) setInnerTimeB(patch.time);
    if (patch.unknownTime !== undefined) setInnerUnknownTimeB(patch.unknownTime);
    if (patch.cityQuery !== undefined) setInnerCityQueryB(patch.cityQuery);
    if (patch.latitude !== undefined) setInnerLatitudeB(patch.latitude);
    if (patch.longitude !== undefined) setInnerLongitudeB(patch.longitude);
    if (patch.timezone !== undefined) setInnerTimezoneB(patch.timezone);
  };

  const setLabelA = (v: string) => patchPartnerB({ labelA: v });
  const setLabelB = (v: string) => patchPartnerB({ labelB: v });
  const setDateB = (v: string) => patchPartnerB({ date: v });
  const setTimeB = (v: string) => patchPartnerB({ time: v });
  const setUnknownTimeB = (v: boolean) => patchPartnerB({ unknownTime: v });
  const setCityQueryB = (v: string) => patchPartnerB({ cityQuery: v });
  const setLatitudeB = (v: string) => patchPartnerB({ latitude: v });
  const setLongitudeB = (v: string) => patchPartnerB({ longitude: v });
  const setTimezoneB = (v: string) => patchPartnerB({ timezone: v });
  const [manualOverrideB, setManualOverrideB] = useState(false);

  const [suggestions, setSuggestions] = useState<LocationRecord[]>([]);
  const [showDropdown, setShowDropdown] = useState(false);
  const searchAbortRef = useRef<AbortController | null>(null);

  const [isLoading, setIsLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [exportMsg, setExportMsg] = useState<string | null>(null);

  const [activeReq, setActiveReq] = useState<SynastryApiRequest | null>(null);
  const [sections, setSections] = useState<SectionDescriptor[]>(DEFAULT_COMPOSITE_SECTIONS);
  const [sectionText, setSectionText] = useState<Record<string, string>>({});
  const [isStreaming, setIsStreaming] = useState(false);
  const [queueInfo, setQueueInfo] = useState<SseQueuePayload | null>(null);
  const [streamError, setStreamError] = useState<SaasErrorBanner | null>(null);
  const streamAbortRef = useRef<AbortController | null>(null);

  const natalKey = JSON.stringify(natalRequest);
  useEffect(() => {
    streamAbortRef.current?.abort();
    streamAbortRef.current = null;
    setIsStreaming(false);
    setSectionText({});
    setStreamError(null);
    setActiveReq(null);
  }, [natalKey]);

  const handleCityInput = (val: string) => {
    setCityQueryB(val);
    if (val.trim().length < 2) {
      setSuggestions([]);
      setShowDropdown(false);
      return;
    }
    searchAbortRef.current?.abort();
    const controller = new AbortController();
    searchAbortRef.current = controller;
    window.setTimeout(() => {
      if (controller.signal.aborted) return;
      searchLocations(val.trim(), 8, controller.signal)
        .then((res) => {
          setSuggestions(res.locations);
          setShowDropdown(true);
        })
        .catch(() => {
          if (!controller.signal.aborted) setSuggestions([]);
        });
    }, 180);
  };

  const selectSuggestion = (loc: LocationRecord) => {
    const label = [loc.name, loc.admin1_code, loc.country_code].filter(Boolean).join(', ');
    patchPartnerB({
      cityQuery: label,
      latitude: loc.latitude.toFixed(4),
      longitude: loc.longitude.toFixed(4),
      timezone: loc.timezone,
    });
    setShowDropdown(false);
  };

  const applyPreset = (preset: PartnerPreset) => {
    patchPartnerB({
      labelB: preset.partnerName,
      date: preset.date,
      time: preset.time,
      unknownTime: false,
      cityQuery: preset.cityLabel,
      latitude: preset.latitude.toFixed(4),
      longitude: preset.longitude.toFixed(4),
      timezone: preset.timezone,
    });
    setShowDropdown(false);
    setErrorMsg(null);
  };

  const handleLatitudeBChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      patchPartnerB({
        latitude: formatDecimalCoord(pair.latitude),
        longitude: formatDecimalCoord(pair.longitude),
      });
      setErrorMsg(null);
      return;
    }
    setLatitudeB(val);
  };

  const handleLongitudeBChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      patchPartnerB({
        latitude: formatDecimalCoord(pair.latitude),
        longitude: formatDecimalCoord(pair.longitude),
      });
      setErrorMsg(null);
      return;
    }
    setLongitudeB(val);
  };

  const handleCalculate = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    setErrorMsg(null);
    setSectionText({});
    setStreamError(null);

    const lat = parseCoordinate(latitudeB, 'lat');
    const lon = parseCoordinate(longitudeB, 'lon');
    if (lat === null) {
      setErrorMsg(
        'Partner B latitude must be between -90° and +90° (decimal or DMS, e.g. 13°44\'12.7"N).',
      );
      setIsLoading(false);
      return;
    }
    if (lon === null) {
      setErrorMsg(
        'Partner B longitude must be between -180° and +180° (decimal or DMS, e.g. 124°06\'21.6"E).',
      );
      setIsLoading(false);
      return;
    }
    if (!isPlainDecimal(latitudeB)) {
      setLatitudeB(formatDecimalCoord(lat));
    }
    if (!isPlainDecimal(longitudeB)) {
      setLongitudeB(formatDecimalCoord(lon));
    }

    const req: SynastryApiRequest = {
      label_a: labelA.trim() || 'Person A',
      label_b: labelB.trim() || 'Person B',
      person_a: natalRequest,
      person_b: {
        date: dateB,
        time: unknownTimeB ? null : timeB,
        unknown_time: unknownTimeB,
        timezone: timezoneB.trim() || 'UTC',
        disambiguation: null,
        latitude: lat,
        longitude: lon,
        zodiac_mode: natalRequest.zodiac_mode,
        house_system: natalRequest.house_system,
        polar_fallback: natalRequest.polar_fallback,
        node_mode: natalRequest.node_mode,
        include_minor_aspects: natalRequest.include_minor_aspects,
      },
    };

    try {
      const result = await computeCompositeChart(req);
      onCompositeChange(result);
      setActiveReq(req);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to compute composite chart.');
    } finally {
      setIsLoading(false);
    }
  };

  const handleExplainComposite = useCallback(async () => {
    if (!activeReq) return;
    streamAbortRef.current?.abort();
    const controller = new AbortController();
    streamAbortRef.current = controller;

    setIsStreaming(true);
    setSectionText({});
    setStreamError(null);
    setQueueInfo(null);

    try {
      await streamCompositeInterpretation(
        activeReq,
        {
          onMeta: (secs) => setSections(secs),
          onQueue: (q) => setQueueInfo(q),
          onToken: ({ section, text }) => {
            setSectionText((prev) => ({
              ...prev,
              [section]: (prev[section] ?? '') + text,
            }));
          },
          onDone: () => onUsageUpdated?.(),
          onStreamError: (err) => setStreamError({ code: err.code, message: err.message }),
        },
        controller.signal,
      );
    } catch (err) {
      if ((err as Error).name !== 'AbortError') {
        if (err instanceof NatalisApiError) {
          setStreamError({ status: err.status, code: `${err.status} ${err.code}`, message: err.message });
        } else {
          setStreamError({
            code: 'stream_error',
            message: err instanceof Error ? err.message : 'Composite stream failed.',
          });
        }
      }
    } finally {
      if (streamAbortRef.current === controller) streamAbortRef.current = null;
      setIsStreaming(false);
    }
  }, [activeReq, onUsageUpdated]);

  const hasReading = Object.values(sectionText).some((v) => v.length > 0);

  return (
    <section className="card composite-panel" aria-label="Deterministic composite midpoint chart">
      <div className="form-header">
        <div>
          <h3>Composite Chart — Standalone Relationship Midpoint Entity</h3>
          <p className="muted" style={{ margin: '0.15rem 0 0', fontSize: '0.86rem' }}>
            Computes the shortest-arc midpoint chart of the relationship itself (Robert Hand
            Mercury/Venus hemisphere rule + midpoint ARMC houses at reference latitude).
          </p>
        </div>
        <div className="preset-row">
          {PARTNER_PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              className="btn-chip"
              onClick={() => applyPreset(preset)}
            >
              Composite Partner: {preset.label}
            </button>
          ))}
          {composite && (
            <button
              type="button"
              className="btn-chip"
              onClick={() => {
                streamAbortRef.current?.abort();
                onCompositeChange(null);
                setActiveReq(null);
                setSectionText({});
              }}
            >
              Clear Composite
            </button>
          )}
        </div>
      </div>

      <form onSubmit={handleCalculate}>
        <div className="synastry-form-grid">
          <div className="field">
            <label htmlFor="comp-label-a">Person A Label</label>
            <input
              id="comp-label-a"
              type="text"
              value={labelA}
              onChange={(e) => setLabelA(e.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="comp-label-b">Partner B Label</label>
            <input
              id="comp-label-b"
              type="text"
              value={labelB}
              onChange={(e) => setLabelB(e.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="comp-date-b">Partner B Birth Date</label>
            <input
              id="comp-date-b"
              type="date"
              min="1800-01-01"
              max="2399-12-31"
              value={dateB}
              onChange={(e) => setDateB(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="comp-time-b">Partner B Birth Time</label>
            <input
              id="comp-time-b"
              type="time"
              step="1"
              value={timeB}
              disabled={unknownTimeB}
              onChange={(e) => setTimeB(e.target.value)}
              required={!unknownTimeB}
            />
            <label className="checkbox-inline" style={{ marginTop: '0.35rem' }}>
              <input
                type="checkbox"
                checked={unknownTimeB}
                onChange={(e) => setUnknownTimeB(e.target.checked)}
              />
              Unknown Partner B birth time
            </label>
          </div>
        </div>

        <div className="synastry-location-row">
          <div className="field synastry-autocomplete">
            <label htmlFor="comp-city-b">Partner B Birth Location (Offline GeoNames)</label>
            <input
              id="comp-city-b"
              type="text"
              value={cityQueryB}
              onChange={(e) => handleCityInput(e.target.value)}
              onFocus={() => {
                if (suggestions.length > 0) setShowDropdown(true);
              }}
              placeholder="Search city..."
              autoComplete="off"
            />
            {showDropdown && suggestions.length > 0 && (
              <ul className="autocomplete-list" role="listbox" aria-label="Composite partner cities">
                {suggestions.map((loc) => (
                  <li
                    key={loc.geoname_id}
                    role="option"
                    aria-selected={false}
                    className="autocomplete-item"
                    onMouseDown={(ev) => {
                      ev.preventDefault();
                      selectSuggestion(loc);
                    }}
                  >
                    <strong>{loc.name}</strong>
                    <span className="muted">
                      {[loc.admin1_code, loc.country_code].filter(Boolean).join(', ')} ·{' '}
                      {loc.timezone}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            <div className="coord-summary muted mono">
              {latitudeB}°, {longitudeB}° · {timezoneB}{' '}
              <button
                type="button"
                className="btn-link"
                onClick={() => setManualOverrideB((v) => !v)}
              >
                {manualOverrideB ? 'Hide manual coordinates' : 'Manual override'}
              </button>
            </div>
          </div>

          <div className="field transit-submit-cell">
            <button type="submit" className="btn-gold-outline" disabled={isLoading}>
              {isLoading ? 'Computing Midpoints…' : 'Calculate Composite Chart'}
            </button>
          </div>
        </div>

        {manualOverrideB && (
          <div className="synastry-form-grid" style={{ marginTop: '0.75rem' }}>
            <div className="field">
              <label htmlFor="comp-lat-b">Partner B Latitude</label>
              <input
                id="comp-lat-b"
                type="text"
                inputMode="decimal"
                placeholder={`e.g. 13.7369 or 13°44'12.7"N`}
                value={latitudeB}
                onChange={(e) => handleLatitudeBChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(latitudeB)) {
                    const parsed = parseCoordinate(latitudeB, 'lat');
                    if (parsed !== null) setLatitudeB(formatDecimalCoord(parsed));
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="comp-lon-b">Partner B Longitude</label>
              <input
                id="comp-lon-b"
                type="text"
                inputMode="decimal"
                placeholder={`e.g. 124.106 or 124°06'21.6"E`}
                value={longitudeB}
                onChange={(e) => handleLongitudeBChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(longitudeB)) {
                    const parsed = parseCoordinate(longitudeB, 'lon');
                    if (parsed !== null) setLongitudeB(formatDecimalCoord(parsed));
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="comp-tz-b">Partner B IANA Timezone</label>
              <input
                id="comp-tz-b"
                type="text"
                value={timezoneB}
                onChange={(e) => setTimezoneB(e.target.value)}
              />
            </div>
          </div>
        )}
      </form>

      {errorMsg && (
        <div className="alert alert-danger" role="alert">
          {errorMsg}
        </div>
      )}

      {composite && (
        <div className="composite-results">
          <div className="wheel-panel-header" style={{ marginTop: '1.15rem' }}>
            <div>
              <h4>
                Composite Entity Wheel: {composite.label_a} + {composite.label_b}
              </h4>
              <span className="mono muted">
                Ref Lat {composite.reference_latitude.toFixed(2)}° ·{' '}
                {composite.chart.meta.effective_house_system
                  ? `Midpoint ARMC (${composite.chart.meta.effective_house_system.replace('_', ' ')})`
                  : 'No Houses (Unknown Time)'}
                {composite.inner_planet_hemisphere_adjusted ? ' · Sun-Hemisphere Adjusted' : ''}
              </span>
            </div>
            <div className="export-actions no-print">
              <button
                type="button"
                className="btn-secondary"
                onClick={() => {
                  const ok = downloadChartSvg('natalis-composite-wheel', composite.chart);
                  setExportMsg(ok ? 'Downloaded Composite SVG.' : 'Composite SVG export failed.');
                }}
              >
                Export Composite SVG
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={async () => {
                  const ok = await downloadChartPng('natalis-composite-wheel', composite.chart);
                  setExportMsg(ok ? 'Downloaded Composite PNG.' : 'Composite PNG export failed.');
                }}
              >
                Export Composite PNG
              </button>
            </div>
          </div>
          {exportMsg && (
            <p className="muted export-status no-print" role="status">
              {exportMsg}
            </p>
          )}

          <NatalWheel chart={composite.chart} svgId="natalis-composite-wheel" />

          <div style={{ marginTop: '1rem' }}>
            <ChartTables chart={composite.chart} />
          </div>

          <div className="interp-header" style={{ marginTop: '1.1rem' }}>
            <div>
              <h4>AI Composite Chart Reading (3 Sections · Unfiltered)</h4>
              <p className="muted">
                Streams shared relationship purpose, composite planetary houses, and unfiltered
                relationship verdict from the Natalis AI interpreter.
              </p>
            </div>
            <div className="interp-actions no-print">
              {!isStreaming ? (
                <button
                  type="button"
                  className="btn-gold-outline"
                  onClick={handleExplainComposite}
                >
                  {hasReading ? 'Re-Explain Composite' : 'Explain Composite Chart'}
                </button>
              ) : (
                <button
                  type="button"
                  className="btn-danger"
                  onClick={() => {
                    streamAbortRef.current?.abort();
                    setIsStreaming(false);
                  }}
                >
                  Stop Stream
                </button>
              )}
            </div>
          </div>

          {llmOnline === false && !streamError && !isStreaming && (
            <div className="alert alert-warning" role="status">
              <strong>AI Engine Offline:</strong> The cloud AI interpreter is currently unavailable
              (strict zero-fallback HTTP 503 policy).
            </div>
          )}

          {queueInfo && isStreaming && (
            <div className="alert alert-info" role="status">
              {queueInfo.status === 'queued'
                ? `Queued for AI engine (position ${queueInfo.position})…`
                : 'Streaming Composite Chart reading live…'}
            </div>
          )}

          {streamError && (
            <SaasGateBanner
              error={streamError}
              onOpenAuth={onOpenAuth}
              onOpenAccount={onOpenAccount}
            />
          )}

          {(hasReading || isStreaming) && (
            <div className="sections-stack">
              {sections.map((sec) => {
                const txt = sectionText[sec.id] ?? '';
                return (
                  <article key={sec.id} className="interp-section">
                    <header className="interp-section-header">
                      <h4>
                        {sec.index}. {sec.title}
                      </h4>
                    </header>
                    {txt ? (
                      <MarkdownProse text={txt} />
                    ) : isStreaming ? (
                      <p className="muted">Awaiting tokens…</p>
                    ) : null}
                  </article>
                );
              })}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
