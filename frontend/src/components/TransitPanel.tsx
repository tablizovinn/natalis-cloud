// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  NatalisApiError,
  computeTransitChart,
  streamTransitInterpretation,
} from '../api/client';
import type {
  NatalChartApiRequest,
  SaasErrorBanner,
  SectionDescriptor,
  SseQueuePayload,
  TransitChart,
  TransitChartApiRequest,
} from '../types/chart';
import { ASPECT_COLORS, ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import { MarkdownProse } from './MarkdownProse';
import { SaasGateBanner } from './SaasGateBanner';
import { TimezoneSelect } from './TimezoneSelect';

interface TransitPanelProps {
  natalRequest: NatalChartApiRequest;
  transits: TransitChart | null;
  onTransitsChange: (chart: TransitChart | null) => void;
  llmOnline: boolean | null;
  targetDate?: string;
  targetTime?: string;
  targetTimezone?: string;
  onTargetChange?: (date: string, time: string, tz: string) => void;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
  onUsageUpdated?: () => void;
}

const DEFAULT_TRANSIT_SECTIONS: SectionDescriptor[] = [
  { index: 1, id: 'outer_transits', title: 'Major Outer-Planet Transits & Themes' },
  { index: 2, id: 'personal_transits', title: 'Personal & Luminary Triggers' },
  { index: 3, id: 'transit_synthesis', title: 'Peak Intensity Windows & Transit Synthesis' },
];

function nowLocalParts(): { date: string; time: string; tz: string } {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  const date = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  const time = `${pad(now.getHours())}:${pad(now.getMinutes())}:00`;
  const tz = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  return { date, time, tz };
}

function prettyPoint(p: string): string {
  return p
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

function capitalize(s: string): string {
  return s.length > 0 ? s[0]!.toUpperCase() + s.slice(1) : s;
}

export function TransitPanel({
  natalRequest,
  transits,
  onTransitsChange,
  llmOnline,
  targetDate: controlledDate,
  targetTime: controlledTime,
  targetTimezone: controlledTz,
  onTargetChange,
  onOpenAuth,
  onOpenAccount,
  onUsageUpdated,
}: TransitPanelProps) {
  const initial = nowLocalParts();
  const [innerDate, setInnerDate] = useState(initial.date);
  const [innerTime, setInnerTime] = useState(initial.time);
  const [innerTimezone, setInnerTimezone] = useState(initial.tz);
  const transitDate = controlledDate ?? innerDate;
  const transitTime = controlledTime ?? innerTime;
  const transitTimezone = controlledTz ?? innerTimezone;

  const setTransitDate = (next: string) => {
    setInnerDate(next);
    onTargetChange?.(next, transitTime, transitTimezone);
  };
  const setTransitTime = (next: string) => {
    setInnerTime(next);
    onTargetChange?.(transitDate, next, transitTimezone);
  };
  const setTransitTimezone = (next: string) => {
    setInnerTimezone(next);
    onTargetChange?.(transitDate, transitTime, next);
  };
  const [isLoading, setIsLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const [activeTransitRequest, setActiveTransitRequest] =
    useState<TransitChartApiRequest | null>(null);
  const [sections, setSections] = useState<SectionDescriptor[]>(DEFAULT_TRANSIT_SECTIONS);
  const [sectionText, setSectionText] = useState<Record<string, string>>({});
  const [isStreaming, setIsStreaming] = useState(false);
  const [queueInfo, setQueueInfo] = useState<SseQueuePayload | null>(null);
  const [streamError, setStreamError] = useState<SaasErrorBanner | null>(null);
  const abortRef = useRef<AbortController | null>(null);

  // Clear transit reading if natal chart changes.
  const natalKey = JSON.stringify(natalRequest);
  useEffect(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setIsStreaming(false);
    setSectionText({});
    setStreamError(null);
    setActiveTransitRequest(null);
  }, [natalKey]);

  const handleCalculate = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    setErrorMsg(null);
    setSectionText({});
    setStreamError(null);

    const req: TransitChartApiRequest = {
      natal: natalRequest,
      transit_date: transitDate,
      transit_time: transitTime,
      transit_timezone: transitTimezone.trim() || 'UTC',
      transit_disambiguation: null,
    };

    try {
      const result = await computeTransitChart(req);
      onTransitsChange(result);
      setActiveTransitRequest(req);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to compute transits.');
    } finally {
      setIsLoading(false);
    }
  };

  const handleExplainTransits = useCallback(async () => {
    if (!activeTransitRequest) return;
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;

    setIsStreaming(true);
    setSectionText({});
    setStreamError(null);
    setQueueInfo(null);

    try {
      await streamTransitInterpretation(
        activeTransitRequest,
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
            message: err instanceof Error ? err.message : 'Transit stream failed.',
          });
        }
      }
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      setIsStreaming(false);
    }
  }, [activeTransitRequest, onUsageUpdated]);

  const hasReading = Object.values(sectionText).some((v) => v.length > 0);

  return (
    <section className="card transit-panel" aria-label="Deterministic planetary transits">
      <div className="form-header">
        <div>
          <h3>Planetary Transits (Bi-Wheel Overlay)</h3>
          <p className="muted" style={{ margin: '0.15rem 0 0', fontSize: '0.86rem' }}>
            Overlay any target sky (1800–2399) onto this natal chart with tighter transit orbs and
            exact direct/retrograde applying detection.
          </p>
        </div>
        <div className="preset-row">
          <button
            type="button"
            className="btn-chip"
            onClick={() => {
              const p = nowLocalParts();
              setInnerDate(p.date);
              setInnerTime(p.time);
              setInnerTimezone(p.tz);
              onTargetChange?.(p.date, p.time, p.tz);
            }}
          >
            Set to Now
          </button>
          {transits && (
            <button
              type="button"
              className="btn-chip"
              onClick={() => {
                abortRef.current?.abort();
                onTransitsChange(null);
                setActiveTransitRequest(null);
                setSectionText({});
              }}
            >
              Clear Bi-Wheel
            </button>
          )}
        </div>
      </div>

      <form className="transit-form-row" onSubmit={handleCalculate}>
        <div className="field">
          <label htmlFor="transit-date">Transit Date</label>
          <input
            id="transit-date"
            type="date"
            min="1800-01-01"
            max="2399-12-31"
            value={transitDate}
            onChange={(e) => setTransitDate(e.target.value)}
            required
          />
        </div>
        <div className="field">
          <label htmlFor="transit-time">Transit Local Time</label>
          <input
            id="transit-time"
            type="time"
            step="1"
            value={transitTime}
            onChange={(e) => setTransitTime(e.target.value)}
            required
          />
        </div>
        <div className="field">
          <label htmlFor="transit-tz">IANA Timezone</label>
          <TimezoneSelect
            id="transit-tz"
            value={transitTimezone}
            onChange={setTransitTimezone}
            required
          />
        </div>
        <div className="field transit-submit-cell">
          <button type="submit" className="btn-gold-outline" disabled={isLoading}>
            {isLoading ? 'Computing…' : 'Calculate Transits'}
          </button>
        </div>
      </form>

      {errorMsg && (
        <div className="alert alert-danger" role="alert">
          {errorMsg}
        </div>
      )}

      {transits && (
        <div className="transit-results">
          <div className="angles-bar mono" style={{ marginTop: '1rem' }}>
            <span>
              Transit: {transits.transit_time.local_datetime} ({transits.transit_time.timezone})
            </span>
            <span>UTC: {transits.transit_time.utc_timestamp}</span>
            <span>Active Aspects: {transits.aspects.length}</span>
            <span>Peak (≤ 1.0°): {transits.peak_aspect_count}</span>
          </div>

          <div className="transit-tables-grid">
            <div>
              <h4>Transiting Planets ({transits.transit_placements.length})</h4>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th scope="col">Transit Body</th>
                      <th scope="col">Position</th>
                      {!transits.natal.time.unknown_time && <th scope="col">Natal House</th>}
                      <th scope="col">Motion</th>
                    </tr>
                  </thead>
                  <tbody>
                    {transits.transit_placements.map((tp) => (
                      <tr key={tp.point}>
                        <td>
                          <span className="glyph-cell" aria-hidden="true">
                            {POINT_GLYPHS[tp.point]}
                          </span>{' '}
                          {tp.name}
                        </td>
                        <td className="mono">{tp.formatted_position}</td>
                        {!transits.natal.time.unknown_time && (
                          <td className="mono">
                            {tp.natal_house !== null ? `House ${tp.natal_house}` : '—'}
                          </td>
                        )}
                        <td>
                          {tp.is_retrograde ? (
                            <span className="pill pill-danger">Rx</span>
                          ) : (
                            <span className="muted">Direct</span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>

            <div>
              <h4>Transit-to-Natal Aspects ({transits.aspects.length})</h4>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th scope="col">Transit</th>
                      <th scope="col">Aspect</th>
                      <th scope="col">Natal</th>
                      <th scope="col">Orb</th>
                      <th scope="col">Motion</th>
                    </tr>
                  </thead>
                  <tbody>
                    {transits.aspects.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="muted">
                          No transits within configured tight transit orbs for this instant.
                        </td>
                      </tr>
                    ) : (
                      transits.aspects.map((asp, idx) => (
                        <tr key={`${asp.transit_body}-${asp.natal_point}-${asp.aspect}-${idx}`}>
                          <td>
                            {POINT_GLYPHS[asp.transit_body]} {prettyPoint(asp.transit_body)}
                          </td>
                          <td>
                            <span style={{ color: ASPECT_COLORS[asp.nature], fontWeight: 600 }}>
                              {ASPECT_GLYPHS[asp.aspect]} {prettyPoint(asp.aspect)}
                            </span>
                          </td>
                          <td>
                            {POINT_GLYPHS[asp.natal_point]} {prettyPoint(asp.natal_point)}
                          </td>
                          <td className="mono">
                            {asp.orb.toFixed(2)}°{' '}
                            {asp.is_peak_intensity && <span className="pill pill-accent">Peak</span>}
                          </td>
                          <td>{capitalize(asp.motion)}</td>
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
              <h4>AI Transit Reading (3 Sections · Chart-Grounded)</h4>
              <p className="muted">
                Streams outer transits, personal triggers, and peak-window synthesis from the
                Natalis AI interpreter.
              </p>
            </div>
            <div className="interp-actions no-print">
              {!isStreaming ? (
                <button
                  type="button"
                  className="btn-gold-outline"
                  onClick={handleExplainTransits}
                >
                  {hasReading ? 'Re-Explain Transits' : 'Explain Active Transits'}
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
                : 'Streaming transit forecast live…'}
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
