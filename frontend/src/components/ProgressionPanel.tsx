// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  NatalisApiError,
  computeSecondaryProgressions,
  streamProgressionInterpretation,
} from '../api/client';
import type {
  NatalChartApiRequest,
  ProgressedChart,
  ProgressionApiRequest,
  SaasErrorBanner,
  SectionDescriptor,
  SseQueuePayload,
} from '../types/chart';
import { ASPECT_COLORS, ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import { MarkdownProse } from './MarkdownProse';
import { SaasGateBanner } from './SaasGateBanner';
import { TimezoneSelect } from './TimezoneSelect';

interface ProgressionPanelProps {
  natalRequest: NatalChartApiRequest;
  progressions: ProgressedChart | null;
  onProgressionsChange: (chart: ProgressedChart | null) => void;
  llmOnline: boolean | null;
  targetDate?: string;
  targetTime?: string;
  targetTimezone?: string;
  onTargetChange?: (date: string, time: string, tz: string) => void;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
  onUsageUpdated?: () => void;
}

const DEFAULT_PROGRESSION_SECTIONS: SectionDescriptor[] = [
  { index: 1, id: 'progressed_luminary_angles', title: 'Progressed Lunation Phase, Sun, Moon & Angles' },
  { index: 2, id: 'progressed_planets_shifts', title: 'Sign Ingreses, Station Reversals & House Evolution' },
  { index: 3, id: 'progressed_aspects_forecast', title: 'Progressed Aspects & Unfiltered Life-Chapter Synthesis' },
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

export function ProgressionPanel({
  natalRequest,
  progressions,
  onProgressionsChange,
  llmOnline,
  targetDate: controlledDate,
  targetTime: controlledTime,
  targetTimezone: controlledTz,
  onTargetChange,
  onOpenAuth,
  onOpenAccount,
  onUsageUpdated,
}: ProgressionPanelProps) {
  const initial = nowLocalParts();
  const [innerDate, setInnerDate] = useState(initial.date);
  const [innerTime, setInnerTime] = useState(initial.time);
  const [innerTimezone, setInnerTimezone] = useState(initial.tz);
  const targetDate = controlledDate ?? innerDate;
  const targetTime = controlledTime ?? innerTime;
  const targetTimezone = controlledTz ?? innerTimezone;

  const setTargetDate = (next: string) => {
    setInnerDate(next);
    onTargetChange?.(next, targetTime, targetTimezone);
  };
  const setTargetTime = (next: string) => {
    setInnerTime(next);
    onTargetChange?.(targetDate, next, targetTimezone);
  };
  const setTargetTimezone = (next: string) => {
    setInnerTimezone(next);
    onTargetChange?.(targetDate, targetTime, next);
  };
  const [isLoading, setIsLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const [activeReq, setActiveReq] = useState<ProgressionApiRequest | null>(null);
  const [sections, setSections] = useState<SectionDescriptor[]>(DEFAULT_PROGRESSION_SECTIONS);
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

  const handleCalculate = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    setErrorMsg(null);
    setSectionText({});
    setStreamError(null);

    const req: ProgressionApiRequest = {
      natal: natalRequest,
      target_date: targetDate,
      target_time: targetTime,
      target_timezone: targetTimezone.trim() || 'UTC',
      target_disambiguation: null,
    };

    try {
      const result = await computeSecondaryProgressions(req);
      onProgressionsChange(result);
      setActiveReq(req);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to compute secondary progressions.');
    } finally {
      setIsLoading(false);
    }
  };

  const handleExplainProgressions = useCallback(async () => {
    if (!activeReq) return;
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;

    setIsStreaming(true);
    setSectionText({});
    setStreamError(null);
    setQueueInfo(null);

    try {
      await streamProgressionInterpretation(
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
            message: err instanceof Error ? err.message : 'Progressions stream failed.',
          });
        }
      }
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      setIsStreaming(false);
    }
  }, [activeReq, onUsageUpdated]);

  const hasReading = Object.values(sectionText).some((v) => v.length > 0);

  return (
    <section className="card progression-panel" aria-label="Deterministic secondary progressions">
      <div className="form-header">
        <div>
          <h3>Secondary Progressions — Day-for-a-Year (Naibod-in-RA Bi-Wheel)</h3>
          <p className="muted" style={{ margin: '0.15rem 0 0', fontSize: '0.86rem' }}>
            Exact tropical-year progression (1 ephemeris day = 365.2422 days) with smooth
            Naibod-in-RA Progressed ASC/MC, Progressed Lunation Phase, sign/station shifts, and
            tight progressed aspects.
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
          {progressions && (
            <button
              type="button"
              className="btn-chip"
              onClick={() => {
                abortRef.current?.abort();
                onProgressionsChange(null);
                setActiveReq(null);
                setSectionText({});
              }}
            >
              Clear Progressions
            </button>
          )}
        </div>
      </div>

      <form className="transit-form-row" onSubmit={handleCalculate}>
        <div className="field">
          <label htmlFor="prog-date">Target Date</label>
          <input
            id="prog-date"
            type="date"
            min="1800-01-01"
            max="2399-12-31"
            value={targetDate}
            onChange={(e) => setTargetDate(e.target.value)}
            required
          />
        </div>
        <div className="field">
          <label htmlFor="prog-time">Target Local Time</label>
          <input
            id="prog-time"
            type="time"
            step="1"
            value={targetTime}
            onChange={(e) => setTargetTime(e.target.value)}
            required
          />
        </div>
        <div className="field">
          <label htmlFor="prog-tz">IANA Timezone</label>
          <TimezoneSelect
            id="prog-tz"
            value={targetTimezone}
            onChange={setTargetTimezone}
            required
          />
        </div>
        <div className="field transit-submit-cell">
          <button type="submit" className="btn-gold-outline" disabled={isLoading}>
            {isLoading ? 'Progressing…' : 'Calculate Progressions'}
          </button>
        </div>
      </form>

      {errorMsg && (
        <div className="alert alert-danger" role="alert">
          {errorMsg}
        </div>
      )}

      {progressions && (
        <div className="progression-results">
          <div className="angles-bar mono" style={{ marginTop: '1rem' }}>
            <span>Age: {progressions.age_years.toFixed(2)} yrs</span>
            <span>
              Lunation: {progressions.lunar_phase.label} (
              {progressions.lunar_phase.elongation_degrees.toFixed(1)}°)
            </span>
            <span>Sign Shifts: {progressions.sign_change_count}</span>
            <span>Station Reversals: {progressions.motion_change_count}</span>
            <span>Exact Peak (≤ 0.5°): {progressions.exact_peak_count}</span>
          </div>

          {progressions.progressed_angles && (
            <div className="angles-bar mono">
              <span>Prog ASC: {progressions.progressed_angles.ascendant.formatted_position}</span>
              <span>Prog MC: {progressions.progressed_angles.midheaven.formatted_position}</span>
              <span>Prog DSC: {progressions.progressed_angles.descendant.formatted_position}</span>
              <span>Prog IC: {progressions.progressed_angles.imum_coeli.formatted_position}</span>
            </div>
          )}

          <div className="transit-tables-grid">
            <div>
              <h4>Progressed Planets ({progressions.placements.length})</h4>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th scope="col">Progressed Body</th>
                      <th scope="col">Position</th>
                      {!progressions.natal.time.unknown_time && <th scope="col">Houses (N / P)</th>}
                      <th scope="col">Shifts</th>
                    </tr>
                  </thead>
                  <tbody>
                    {progressions.placements.map((pp) => (
                      <tr key={pp.point}>
                        <td>
                          <span className="glyph-cell" aria-hidden="true">
                            {POINT_GLYPHS[pp.point]}
                          </span>{' '}
                          {pp.name}
                        </td>
                        <td className="mono">{pp.formatted_position}</td>
                        {!progressions.natal.time.unknown_time && (
                          <td className="mono">
                            {pp.natal_house !== null ? `H${pp.natal_house}` : '—'} /{' '}
                            {pp.progressed_house !== null ? `H${pp.progressed_house}` : '—'}
                          </td>
                        )}
                        <td>
                          {pp.sign_changed && <span className="pill pill-accent">Sign Shift</span>}{' '}
                          {pp.motion_changed && (
                            <span className="pill pill-warning">Reversal</span>
                          )}{' '}
                          {pp.is_retrograde ? (
                            <span className="pill pill-danger">Rx</span>
                          ) : (
                            !pp.sign_changed &&
                            !pp.motion_changed && <span className="muted">Direct</span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>

            <div>
              <h4>Progressed-to-Natal Aspects ({progressions.aspects_to_natal.length})</h4>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th scope="col">Progressed</th>
                      <th scope="col">Aspect</th>
                      <th scope="col">Natal</th>
                      <th scope="col">Orb</th>
                      <th scope="col">Motion</th>
                    </tr>
                  </thead>
                  <tbody>
                    {progressions.aspects_to_natal.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="muted">
                          No progressed-to-natal aspects within tight progression orbs.
                        </td>
                      </tr>
                    ) : (
                      progressions.aspects_to_natal.map((asp, idx) => (
                        <tr key={`pn-${asp.progressed_point}-${asp.natal_point}-${asp.aspect}-${idx}`}>
                          <td>
                            {POINT_GLYPHS[asp.progressed_point]} P.{prettyPoint(asp.progressed_point)}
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
                            {asp.is_exact_peak && <span className="pill pill-progressed">Peak</span>}
                          </td>
                          <td>{capitalize(asp.motion)}</td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>

              {progressions.progressed_aspects.length > 0 && (
                <div style={{ marginTop: '1rem' }}>
                  <h4>
                    Progressed-to-Progressed Aspects ({progressions.progressed_aspects.length})
                  </h4>
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th scope="col">Prog A</th>
                          <th scope="col">Aspect</th>
                          <th scope="col">Prog B</th>
                          <th scope="col">Orb</th>
                        </tr>
                      </thead>
                      <tbody>
                        {progressions.progressed_aspects.map((asp, idx) => (
                          <tr key={`pp-${asp.body_a}-${asp.body_b}-${asp.aspect}-${idx}`}>
                            <td>
                              {POINT_GLYPHS[asp.body_a]} {prettyPoint(asp.body_a)}
                            </td>
                            <td>
                              <span style={{ color: ASPECT_COLORS[asp.nature], fontWeight: 600 }}>
                                {ASPECT_GLYPHS[asp.aspect]} {prettyPoint(asp.aspect)}
                              </span>
                            </td>
                            <td>
                              {POINT_GLYPHS[asp.body_b]} {prettyPoint(asp.body_b)}
                            </td>
                            <td className="mono">
                              {asp.orb.toFixed(2)}°{' '}
                              {asp.is_exact_peak && (
                                <span className="pill pill-progressed">Peak</span>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}
            </div>
          </div>

          <div className="interp-header" style={{ marginTop: '1.1rem' }}>
            <div>
              <h4>AI Secondary Progressions Reading (3 Sections · Unfiltered)</h4>
              <p className="muted">
                Streams Progressed Lunation Phase, sign/station shifts, and life-chapter synthesis
                from the Natalis AI interpreter.
              </p>
            </div>
            <div className="interp-actions no-print">
              {!isStreaming ? (
                <button
                  type="button"
                  className="btn-gold-outline"
                  onClick={handleExplainProgressions}
                >
                  {hasReading ? 'Re-Explain Progressions' : 'Explain Secondary Progressions'}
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
                : 'Streaming Secondary Progressions reading live…'}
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
