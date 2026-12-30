// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  NatalisApiError,
  computeSynastry,
  searchLocations,
  streamSynastryInterpretation,
} from '../api/client';
import type {
  DstDisambiguation,
  LocationRecord,
  NatalChartApiRequest,
  SaasErrorBanner,
  SectionDescriptor,
  SseQueuePayload,
  SynastryApiRequest,
  SynastryChart,
} from '../types/chart';
import {
  formatDecimalCoord,
  isPlainDecimal,
  parseCoordinate,
  parseCoordinatePair,
} from '../utils/coordinates';
import { ASPECT_COLORS, ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import { downloadSynastryShareCard } from '../utils/shareCards';
import type { PartnerBFormState } from '../utils/partnerState';
import { MarkdownProse } from './MarkdownProse';
import { SaasGateBanner } from './SaasGateBanner';

interface SynastryPanelProps {
  natalRequest: NatalChartApiRequest;
  synastry: SynastryChart | null;
  onSynastryChange: (chart: SynastryChart | null) => void;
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

const DEFAULT_SYNASTRY_SECTIONS: SectionDescriptor[] = [
  { index: 1, id: 'core_chemistry', title: 'Core Attraction, Emotional Bond & Double-Whammies' },
  { index: 2, id: 'house_overlays', title: 'Mutual House Overlays & Relational Roles' },
  { index: 3, id: 'friction_karmic', title: 'Power Struggles, Friction & Karmic Ties' },
  { index: 4, id: 'synastry_synthesis', title: 'Unfiltered Relationship Verdict & Longevity' },
];

function prettyPoint(p: string): string {
  return p
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

export function SynastryPanel({
  natalRequest,
  synastry,
  onSynastryChange,
  llmOnline,
  partnerB,
  onPartnerBChange,
  onOpenAuth,
  onOpenAccount,
  onUsageUpdated,
}: SynastryPanelProps) {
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
  const [disambiguationB, setDisambiguationB] = useState<DstDisambiguation | null>(null);

  const [suggestions, setSuggestions] = useState<LocationRecord[]>([]);
  const [showDropdown, setShowDropdown] = useState(false);
  const [isSearching, setIsSearching] = useState(false);
  const searchAbortRef = useRef<AbortController | null>(null);

  const [isLoading, setIsLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const [activeSynastryReq, setActiveSynastryReq] = useState<SynastryApiRequest | null>(null);
  const [sections, setSections] = useState<SectionDescriptor[]>(DEFAULT_SYNASTRY_SECTIONS);
  const [sectionText, setSectionText] = useState<Record<string, string>>({});
  const [isStreaming, setIsStreaming] = useState(false);
  const [queueInfo, setQueueInfo] = useState<SseQueuePayload | null>(null);
  const [streamError, setStreamError] = useState<SaasErrorBanner | null>(null);
  const streamAbortRef = useRef<AbortController | null>(null);

  // Reset streaming state if Person A natal chart changes.
  const natalKey = JSON.stringify(natalRequest);
  useEffect(() => {
    streamAbortRef.current?.abort();
    streamAbortRef.current = null;
    setIsStreaming(false);
    setSectionText({});
    setStreamError(null);
    setActiveSynastryReq(null);
  }, [natalKey]);

  const handleCityInput = (val: string) => {
    setCityQueryB(val);
    setDisambiguationB(null);
    if (val.trim().length < 2) {
      setSuggestions([]);
      setShowDropdown(false);
      return;
    }

    searchAbortRef.current?.abort();
    const controller = new AbortController();
    searchAbortRef.current = controller;
    setIsSearching(true);

    window.setTimeout(() => {
      if (controller.signal.aborted) return;
      searchLocations(val.trim(), 8, controller.signal)
        .then((res) => {
          setSuggestions(res.locations);
          setShowDropdown(true);
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setSuggestions([]);
          }
        })
        .finally(() => {
          if (!controller.signal.aborted) {
            setIsSearching(false);
          }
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
    setDisambiguationB(null);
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
    setDisambiguationB(null);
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
        disambiguation: disambiguationB,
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
      const result = await computeSynastry(req);
      onSynastryChange(result);
      setActiveSynastryReq(req);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to compute synastry.');
    } finally {
      setIsLoading(false);
    }
  };

  const handleExplainSynastry = useCallback(async () => {
    if (!activeSynastryReq) return;
    streamAbortRef.current?.abort();
    const controller = new AbortController();
    streamAbortRef.current = controller;

    setIsStreaming(true);
    setSectionText({});
    setStreamError(null);
    setQueueInfo(null);

    try {
      await streamSynastryInterpretation(
        activeSynastryReq,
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
            message: err instanceof Error ? err.message : 'Synastry stream failed.',
          });
        }
      }
    } finally {
      if (streamAbortRef.current === controller) streamAbortRef.current = null;
      setIsStreaming(false);
    }
  }, [activeSynastryReq, onUsageUpdated]);

  const hasReading = Object.values(sectionText).some((v) => v.length > 0);

  return (
    <section className="card synastry-panel" aria-label="Deterministic synastry comparison">
      <div className="form-header">
        <div>
          <h3>Synastry — Relationship Chart Comparison (Bi-Wheel Overlay)</h3>
          <p className="muted" style={{ margin: '0.15rem 0 0', fontSize: '0.86rem' }}>
            Compare Person A (inner wheel) against Partner B (outer rose ring) in the same zodiac
            frame with mutual house overlays, tightened synastry orbs, and double-whammy detection.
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
              Partner: {preset.label}
            </button>
          ))}
          {synastry && (
            <>
              <button
                type="button"
                className="btn-chip"
                onClick={() => {
                  void downloadSynastryShareCard('natalis-chart-wheel', synastry);
                }}
              >
                Share Synastry Card
              </button>
              <button
                type="button"
                className="btn-chip"
                onClick={() => {
                  streamAbortRef.current?.abort();
                  onSynastryChange(null);
                  setActiveSynastryReq(null);
                  setSectionText({});
                }}
              >
                Clear Synastry
              </button>
            </>
          )}
        </div>
      </div>

      <form onSubmit={handleCalculate}>
        <div className="synastry-form-grid">
          <div className="field">
            <label htmlFor="syn-label-a">Person A Label (Inner Wheel)</label>
            <input
              id="syn-label-a"
              type="text"
              value={labelA}
              onChange={(e) => setLabelA(e.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="syn-label-b">Partner B Label (Outer Ring)</label>
            <input
              id="syn-label-b"
              type="text"
              value={labelB}
              onChange={(e) => setLabelB(e.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="syn-date-b">Partner B Birth Date</label>
            <input
              id="syn-date-b"
              type="date"
              min="1800-01-01"
              max="2399-12-31"
              value={dateB}
              onChange={(e) => setDateB(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="syn-time-b">Partner B Birth Time</label>
            <input
              id="syn-time-b"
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
            <label htmlFor="syn-city-b">Partner B Birth Location (Offline GeoNames)</label>
            <input
              id="syn-city-b"
              type="text"
              value={cityQueryB}
              onChange={(e) => handleCityInput(e.target.value)}
              onFocus={() => {
                if (suggestions.length > 0) setShowDropdown(true);
              }}
              placeholder="Search city (e.g., Tokyo, Paris, Sydney)..."
              autoComplete="off"
            />
            {isSearching && <span className="muted" style={{ fontSize: '0.78rem' }}>Searching…</span>}
            {showDropdown && suggestions.length > 0 && (
              <ul className="autocomplete-list" role="listbox" aria-label="Partner B cities">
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
              {isLoading ? 'Comparing Charts…' : 'Calculate Synastry'}
            </button>
          </div>
        </div>

        {manualOverrideB && (
          <div className="synastry-form-grid" style={{ marginTop: '0.75rem' }}>
            <div className="field">
              <label htmlFor="syn-lat-b">Partner B Latitude</label>
              <input
                id="syn-lat-b"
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
              <label htmlFor="syn-lon-b">Partner B Longitude</label>
              <input
                id="syn-lon-b"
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
              <label htmlFor="syn-tz-b">Partner B IANA Timezone</label>
              <input
                id="syn-tz-b"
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

      {synastry && (
        <div className="synastry-results">
          <div className="angles-bar mono" style={{ marginTop: '1rem' }}>
            <span>
              Comparing: {synastry.label_a} ↔ {synastry.label_b}
            </span>
            <span>Cross-Aspects: {synastry.summary.total_aspects}</span>
            <span>Tight (≤ 1.5°): {synastry.summary.tight_contacts}</span>
            <span>Conjunctions: {synastry.summary.conjunction_count}</span>
            <span>Harmonious: {synastry.summary.harmonious_count}</span>
            <span>Challenging: {synastry.summary.challenging_count}</span>
            <span>Double-Whammies: {synastry.summary.double_whammy_count}</span>
          </div>

          {synastry.double_whammies.length > 0 && (
            <div className="patterns-block">
              <h4>Mutual Double-Whammies ({synastry.double_whammies.length})</h4>
              <div className="double-whammy-grid">
                {synastry.double_whammies.map((dw, idx) => (
                  <div key={`${dw.body_x}-${dw.body_y}-${idx}`} className="cusp-cell">
                    <span>
                      <strong>
                        {POINT_GLYPHS[dw.body_x]} {prettyPoint(dw.body_x)} ↔{' '}
                        {POINT_GLYPHS[dw.body_y]} {prettyPoint(dw.body_y)}
                      </strong>
                    </span>
                    <span className="mono muted">
                      {ASPECT_GLYPHS[dw.a_x_to_b_y_aspect]} {dw.a_x_to_b_y_orb.toFixed(2)}° &{' '}
                      {ASPECT_GLYPHS[dw.a_y_to_b_x_aspect]} {dw.a_y_to_b_x_orb.toFixed(2)}°
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}

          <div className="transit-tables-grid">
            <div>
              <h4>
                {synastry.label_b} in {synastry.label_a}&apos;s Houses
              </h4>
              {synastry.b_in_a_houses ? (
                <div className="table-scroll">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th scope="col">{synastry.label_b} Planet</th>
                        <th scope="col">Position</th>
                        <th scope="col">{synastry.label_a} House</th>
                      </tr>
                    </thead>
                    <tbody>
                      {synastry.b_in_a_houses.map((ov) => (
                        <tr key={`b-in-a-${ov.point}`}>
                          <td>
                            <span className="glyph-cell" aria-hidden="true">
                              {POINT_GLYPHS[ov.point]}
                            </span>{' '}
                            {ov.name}
                          </td>
                          <td className="mono">{ov.formatted_position}</td>
                          <td className="mono">House {ov.house}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <p className="muted">
                  Omitted: {synastry.label_a} has Unknown Birth Time (no natal houses).
                </p>
              )}
            </div>

            <div>
              <h4>
                {synastry.label_a} in {synastry.label_b}&apos;s Houses
              </h4>
              {synastry.a_in_b_houses ? (
                <div className="table-scroll">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th scope="col">{synastry.label_a} Planet</th>
                        <th scope="col">Position</th>
                        <th scope="col">{synastry.label_b} House</th>
                      </tr>
                    </thead>
                    <tbody>
                      {synastry.a_in_b_houses.map((ov) => (
                        <tr key={`a-in-b-${ov.point}`}>
                          <td>
                            <span className="glyph-cell" aria-hidden="true">
                              {POINT_GLYPHS[ov.point]}
                            </span>{' '}
                            {ov.name}
                          </td>
                          <td className="mono">{ov.formatted_position}</td>
                          <td className="mono">House {ov.house}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <p className="muted">
                  Omitted: {synastry.label_b} has Unknown Birth Time (no natal houses).
                </p>
              )}
            </div>
          </div>

          <div style={{ marginTop: '1rem' }}>
            <h4>Synastry Cross-Aspect Matrix ({synastry.aspects.length})</h4>
            <div className="table-scroll">
              <table className="data-table">
                <thead>
                  <tr>
                    <th scope="col">{synastry.label_a}</th>
                    <th scope="col">Aspect</th>
                    <th scope="col">{synastry.label_b}</th>
                    <th scope="col">Orb</th>
                    <th scope="col">Nature</th>
                  </tr>
                </thead>
                <tbody>
                  {synastry.aspects.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="muted">
                        No inter-chart aspects within configured synastry orbs.
                      </td>
                    </tr>
                  ) : (
                    synastry.aspects.map((asp, idx) => (
                      <tr key={`${asp.point_a}-${asp.point_b}-${asp.aspect}-${idx}`}>
                        <td>
                          {POINT_GLYPHS[asp.point_a]} {prettyPoint(asp.point_a)}
                        </td>
                        <td>
                          <span style={{ color: ASPECT_COLORS[asp.nature], fontWeight: 600 }}>
                            {ASPECT_GLYPHS[asp.aspect]} {prettyPoint(asp.aspect)}
                          </span>
                        </td>
                        <td>
                          {POINT_GLYPHS[asp.point_b]} {prettyPoint(asp.point_b)}
                        </td>
                        <td className="mono">
                          {asp.orb.toFixed(2)}°{' '}
                          {asp.is_tight && <span className="pill pill-synastry">Tight</span>}
                        </td>
                        <td className="muted">{asp.nature.replace('_', ' ')}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </div>

          <div className="interp-header" style={{ marginTop: '1.1rem' }}>
            <div>
              <h4>AI Synastry Reading (4 Sections · Unfiltered)</h4>
              <p className="muted">
                Streams attraction chemistry, mutual house overlays, power struggles/karmic ties,
                and unfiltered relationship synthesis from the Natalis AI interpreter.
              </p>
            </div>
            <div className="interp-actions no-print">
              {!isStreaming ? (
                <button
                  type="button"
                  className="btn-gold-outline"
                  onClick={handleExplainSynastry}
                >
                  {hasReading ? 'Re-Explain Synastry' : 'Explain Full Synastry'}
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
                : 'Streaming synastry reading live…'}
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
