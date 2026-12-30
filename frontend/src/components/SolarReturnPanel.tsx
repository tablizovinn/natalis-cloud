// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  NatalisApiError,
  computeSolarReturn,
  searchLocations,
  streamSolarReturnInterpretation,
} from '../api/client';
import type {
  LocationRecord,
  NatalChartApiRequest,
  SaasErrorBanner,
  SectionDescriptor,
  SolarReturnApiRequest,
  SolarReturnChart,
  SseQueuePayload,
} from '../types/chart';
import {
  formatDecimalCoord,
  isPlainDecimal,
  parseCoordinate,
  parseCoordinatePair,
} from '../utils/coordinates';
import { ASPECT_COLORS, ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import { MarkdownProse } from './MarkdownProse';
import { SaasGateBanner } from './SaasGateBanner';

interface SolarReturnPanelProps {
  natalRequest: NatalChartApiRequest;
  solarReturn: SolarReturnChart | null;
  onSolarReturnChange: (chart: SolarReturnChart | null) => void;
  llmOnline: boolean | null;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
  onUsageUpdated?: () => void;
}

const DEFAULT_SR_SECTIONS: SectionDescriptor[] = [
  { index: 1, id: 'sr_angles_sun', title: 'Annual Theme: SR Ascendant, Sun House, Moon & Ruler' },
  { index: 2, id: 'sr_placements_houses', title: 'Solar Return Planetary Houses & Internal Aspects' },
  { index: 3, id: 'sr_aspects_year_forecast', title: 'SR-to-Natal Triggers & Unfiltered Year Forecast' },
];

function prettyPoint(p: string): string {
  return p
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

export function SolarReturnPanel({
  natalRequest,
  solarReturn,
  onSolarReturnChange,
  llmOnline,
  onOpenAuth,
  onOpenAccount,
  onUsageUpdated,
}: SolarReturnPanelProps) {
  const [returnYear, setReturnYear] = useState(String(new Date().getFullYear()));
  const [relocate, setRelocate] = useState(false);
  const [cityQuery, setCityQuery] = useState('');
  const [relocLat, setRelocLat] = useState(String(natalRequest.latitude));
  const [relocLon, setRelocLon] = useState(String(natalRequest.longitude));
  const [relocTz, setRelocTz] = useState(natalRequest.timezone);

  const [suggestions, setSuggestions] = useState<LocationRecord[]>([]);
  const [showDropdown, setShowDropdown] = useState(false);
  const searchAbortRef = useRef<AbortController | null>(null);

  const [isLoading, setIsLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const [activeReq, setActiveReq] = useState<SolarReturnApiRequest | null>(null);
  const [sections, setSections] = useState<SectionDescriptor[]>(DEFAULT_SR_SECTIONS);
  const [sectionText, setSectionText] = useState<Record<string, string>>({});
  const [isStreaming, setIsStreaming] = useState(false);
  const [queueInfo, setQueueInfo] = useState<SseQueuePayload | null>(null);
  const [streamError, setStreamError] = useState<SaasErrorBanner | null>(null);
  const abortRef = useRef<AbortController | null>(null);

  const natalKey = JSON.stringify(natalRequest);
  useEffect(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setIsStreaming(false);
    setSectionText({});
    setStreamError(null);
    setActiveReq(null);
  }, [natalKey]);

  const handleCityInput = (val: string) => {
    setCityQuery(val);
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

  const selectCity = (loc: LocationRecord) => {
    const label = [loc.name, loc.admin1_code, loc.country_code].filter(Boolean).join(', ');
    setCityQuery(label);
    setRelocLat(loc.latitude.toFixed(4));
    setRelocLon(loc.longitude.toFixed(4));
    setRelocTz(loc.timezone);
    setShowDropdown(false);
  };

  const handleRelocLatChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      setRelocLat(formatDecimalCoord(pair.latitude));
      setRelocLon(formatDecimalCoord(pair.longitude));
      setErrorMsg(null);
      return;
    }
    setRelocLat(val);
  };

  const handleRelocLonChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      setRelocLat(formatDecimalCoord(pair.latitude));
      setRelocLon(formatDecimalCoord(pair.longitude));
      setErrorMsg(null);
      return;
    }
    setRelocLon(val);
  };

  const handleCalculate = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    setErrorMsg(null);
    setSectionText({});
    setStreamError(null);

    const parsedYear = Number.parseInt(returnYear, 10);
    if (!Number.isInteger(parsedYear) || parsedYear < 1800 || parsedYear > 2399) {
      setErrorMsg('Solar Return year must be an integer between 1800 and 2399.');
      setIsLoading(false);
      return;
    }

    let rLat: number | null = null;
    let rLon: number | null = null;
    let rTz: string | null = null;
    if (relocate) {
      rLat = parseCoordinate(relocLat, 'lat');
      rLon = parseCoordinate(relocLon, 'lon');
      rTz = relocTz.trim() || natalRequest.timezone;
      if (rLat === null) {
        setErrorMsg(
          'Relocation latitude must be between -90° and +90° (decimal or DMS, e.g. 13°44\'12.7"N).',
        );
        setIsLoading(false);
        return;
      }
      if (rLon === null) {
        setErrorMsg(
          'Relocation longitude must be between -180° and +180° (decimal or DMS, e.g. 124°06\'21.6"E).',
        );
        setIsLoading(false);
        return;
      }
      if (!isPlainDecimal(relocLat)) {
        setRelocLat(formatDecimalCoord(rLat));
      }
      if (!isPlainDecimal(relocLon)) {
        setRelocLon(formatDecimalCoord(rLon));
      }
    }

    const req: SolarReturnApiRequest = {
      natal: natalRequest,
      return_year: parsedYear,
      return_latitude: rLat,
      return_longitude: rLon,
      return_timezone: rTz,
    };

    try {
      const result = await computeSolarReturn(req);
      onSolarReturnChange(result);
      setActiveReq(req);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to compute Solar Return.');
    } finally {
      setIsLoading(false);
    }
  };

  const handleExplainSolarReturn = useCallback(async () => {
    if (!activeReq) return;
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;

    setIsStreaming(true);
    setSectionText({});
    setStreamError(null);
    setQueueInfo(null);

    try {
      await streamSolarReturnInterpretation(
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
            message: err instanceof Error ? err.message : 'Solar Return stream failed.',
          });
        }
      }
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      setIsStreaming(false);
    }
  }, [activeReq, onUsageUpdated]);

  const hasReading = Object.values(sectionText).some((v) => v.length > 0);
  const natalHouseByPoint = new Map<string, number>();
  if (solarReturn?.sr_in_natal_houses) {
    for (const ov of solarReturn.sr_in_natal_houses) {
      natalHouseByPoint.set(ov.point, ov.natal_house);
    }
  }

  return (
    <section className="card sr-panel" aria-label="Deterministic solar return chart">
      <div className="form-header">
        <div>
          <h3>Solar Return — Annual Sun Return (Sub-Milliarcsecond Bi-Wheel)</h3>
          <p className="muted" style={{ margin: '0.15rem 0 0', fontSize: '0.86rem' }}>
            Solves the exact UTC instant when the apparent Sun returns to its natal longitude via
            Newton-Raphson DE441 root-finding (&lt; 0.001&quot;), with optional birthday relocation.
          </p>
        </div>
        <div className="preset-row">
          <button
            type="button"
            className="btn-chip"
            onClick={() => {
              setRelocate(true);
              setCityQuery('Tokyo, JP');
              setRelocLat('35.6762');
              setRelocLon('139.6503');
              setRelocTz('Asia/Tokyo');
            }}
          >
            Relocate: Tokyo
          </button>
          <button
            type="button"
            className="btn-chip"
            onClick={() => {
              setRelocate(false);
              setCityQuery('');
            }}
          >
            Use Birth Location
          </button>
          {solarReturn && (
            <button
              type="button"
              className="btn-chip"
              onClick={() => {
                abortRef.current?.abort();
                onSolarReturnChange(null);
                setActiveReq(null);
                setSectionText({});
              }}
            >
              Clear Solar Return
            </button>
          )}
        </div>
      </div>

      <form onSubmit={handleCalculate}>
        <div className="transit-form-row">
          <div className="field">
            <label htmlFor="sr-year">Solar Return Year</label>
            <input
              id="sr-year"
              type="number"
              min={1800}
              max={2399}
              value={returnYear}
              onChange={(e) => setReturnYear(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label className="checkbox-inline" style={{ marginTop: '1.35rem' }}>
              <input
                type="checkbox"
                checked={relocate}
                onChange={(e) => setRelocate(e.target.checked)}
              />
              Relocate Solar Return city
            </label>
          </div>
          <div className="field transit-submit-cell">
            <button type="submit" className="btn-gold-outline" disabled={isLoading}>
              {isLoading ? 'Solving Sun Return…' : 'Calculate Solar Return'}
            </button>
          </div>
        </div>

        {relocate && (
          <div className="synastry-form-grid" style={{ marginTop: '0.85rem' }}>
            <div className="field synastry-autocomplete">
              <label htmlFor="sr-reloc-city">Relocation City (Offline GeoNames)</label>
              <input
                id="sr-reloc-city"
                type="text"
                value={cityQuery}
                onChange={(e) => handleCityInput(e.target.value)}
                onFocus={() => {
                  if (suggestions.length > 0) setShowDropdown(true);
                }}
                placeholder="Search birthday city..."
                autoComplete="off"
              />
              {showDropdown && suggestions.length > 0 && (
                <ul className="autocomplete-list" role="listbox" aria-label="Relocation cities">
                  {suggestions.map((loc) => (
                    <li
                      key={loc.geoname_id}
                      role="option"
                      aria-selected={false}
                      className="autocomplete-item"
                      onMouseDown={(ev) => {
                        ev.preventDefault();
                        selectCity(loc);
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
            </div>
            <div className="field">
              <label htmlFor="sr-lat">Latitude</label>
              <input
                id="sr-lat"
                type="text"
                inputMode="decimal"
                placeholder={`e.g. 13.7369 or 13°44'12.7"N`}
                value={relocLat}
                onChange={(e) => handleRelocLatChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(relocLat)) {
                    const parsed = parseCoordinate(relocLat, 'lat');
                    if (parsed !== null) setRelocLat(formatDecimalCoord(parsed));
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="sr-lon">Longitude</label>
              <input
                id="sr-lon"
                type="text"
                inputMode="decimal"
                placeholder={`e.g. 124.106 or 124°06'21.6"E`}
                value={relocLon}
                onChange={(e) => handleRelocLonChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(relocLon)) {
                    const parsed = parseCoordinate(relocLon, 'lon');
                    if (parsed !== null) setRelocLon(formatDecimalCoord(parsed));
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="sr-tz">IANA Timezone</label>
              <input
                id="sr-tz"
                type="text"
                value={relocTz}
                onChange={(e) => setRelocTz(e.target.value)}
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

      {solarReturn && (
        <div className="sr-results">
          <div className="angles-bar mono" style={{ marginTop: '1rem' }}>
            <span>
              Exact Return: {solarReturn.solar_return.time.local_datetime} (
              {solarReturn.solar_return.time.timezone})
            </span>
            <span>UTC: {solarReturn.solar_return.time.utc_timestamp}</span>
            <span>
              Sun Residual: {solarReturn.sun_convergence_arcsec.toFixed(5)}&quot; (
              {solarReturn.convergence_iterations} iters)
            </span>
            {solarReturn.is_relocated && <span className="pill pill-sr">Relocated</span>}
          </div>

          {solarReturn.solar_return.angles && (
            <div className="angles-bar mono">
              <span>
                SR ASC: {solarReturn.solar_return.angles.ascendant.formatted_position}
                {solarReturn.sr_asc_in_natal_house !== null
                  ? ` (Natal H${solarReturn.sr_asc_in_natal_house})`
                  : ''}
              </span>
              <span>
                SR MC: {solarReturn.solar_return.angles.midheaven.formatted_position}
                {solarReturn.sr_mc_in_natal_house !== null
                  ? ` (Natal H${solarReturn.sr_mc_in_natal_house})`
                  : ''}
              </span>
              <span>Tight SR-to-Natal (≤ 1.0°): {solarReturn.tight_aspect_count}</span>
            </div>
          )}

          <div className="transit-tables-grid">
            <div>
              <h4>Solar Return Placements ({solarReturn.solar_return.placements.length})</h4>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th scope="col">SR Body</th>
                      <th scope="col">Position</th>
                      <th scope="col">SR House</th>
                      {!solarReturn.natal.time.unknown_time && <th scope="col">Natal House</th>}
                    </tr>
                  </thead>
                  <tbody>
                    {solarReturn.solar_return.placements.map((p) => (
                      <tr key={p.point}>
                        <td>
                          <span className="glyph-cell" aria-hidden="true">
                            {POINT_GLYPHS[p.point]}
                          </span>{' '}
                          {p.name} {p.is_retrograde && <span className="pill pill-danger">Rx</span>}
                        </td>
                        <td className="mono">{p.formatted_position}</td>
                        <td className="mono">{p.house !== null ? `SR H${p.house}` : '—'}</td>
                        {!solarReturn.natal.time.unknown_time && (
                          <td className="mono">
                            {natalHouseByPoint.get(p.point) !== undefined
                              ? `Natal H${natalHouseByPoint.get(p.point)}`
                              : '—'}
                          </td>
                        )}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>

            <div>
              <h4>SR-to-Natal Cross-Aspects ({solarReturn.aspects_to_natal.length})</h4>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th scope="col">Solar Return</th>
                      <th scope="col">Aspect</th>
                      <th scope="col">Natal</th>
                      <th scope="col">Orb</th>
                    </tr>
                  </thead>
                  <tbody>
                    {solarReturn.aspects_to_natal.length === 0 ? (
                      <tr>
                        <td colSpan={4} className="muted">
                          No SR-to-Natal contacts within configured orb.
                        </td>
                      </tr>
                    ) : (
                      solarReturn.aspects_to_natal.map((asp, idx) => (
                        <tr key={`sr-${asp.sr_point}-${asp.natal_point}-${asp.aspect}-${idx}`}>
                          <td>
                            {POINT_GLYPHS[asp.sr_point]} SR {prettyPoint(asp.sr_point)}
                          </td>
                          <td>
                            <span style={{ color: ASPECT_COLORS[asp.nature], fontWeight: 600 }}>
                              {ASPECT_GLYPHS[asp.aspect]} {prettyPoint(asp.aspect)}
                            </span>
                          </td>
                          <td>
                            {POINT_GLYPHS[asp.natal_point]} N.{prettyPoint(asp.natal_point)}
                          </td>
                          <td className="mono">
                            {asp.orb.toFixed(2)}°{' '}
                            {asp.is_tight && <span className="pill pill-sr">Tight</span>}
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          </div>

          <div className="interp-header" style={{ marginTop: '1.1rem' }}>
            <div>
              <h4>AI Solar Return Reading (3 Sections · Unfiltered)</h4>
              <p className="muted">
                Streams annual theme (SR Ascendant &amp; Sun house), angular placements, and
                unfiltered year-ahead forecast from the Natalis AI interpreter.
              </p>
            </div>
            <div className="interp-actions no-print">
              {!isStreaming ? (
                <button
                  type="button"
                  className="btn-gold-outline"
                  onClick={handleExplainSolarReturn}
                >
                  {hasReading ? 'Re-Explain Solar Return' : 'Explain Solar Return'}
                </button>
              ) : (
                <button
                  type="button"
                  className="btn-danger"
                  onClick={() => {
                    abortRef.current?.abort();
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
                : 'Streaming Solar Return reading live…'}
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
