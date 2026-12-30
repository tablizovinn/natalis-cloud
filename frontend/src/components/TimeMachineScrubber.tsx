// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import { nowLocalParts, shiftDateString } from '../utils/dateShift';

export interface TimeMachineScrubberProps {
  mode: 'transits' | 'progressions';
  date: string;
  time: string;
  timezone: string;
  minDate?: string;
  isLoading: boolean;
  onStepDate: (nextDate: string, nextTime: string, nextTz: string) => void;
}

export function TimeMachineScrubber({
  mode,
  date,
  time,
  timezone,
  minDate,
  isLoading,
  onStepDate,
}: TimeMachineScrubberProps) {
  const [isPlaying, setIsPlaying] = useState(false);
  const [anchorDate, setAnchorDate] = useState(date);
  const [sliderOffset, setSliderOffset] = useState(0);

  const debounceRef = useRef<number | null>(null);
  const latestRef = useRef({ date, time, timezone, minDate, onStepDate });
  latestRef.current = { date, time, timezone, minDate, onStepDate };

  // Reset playback and slider anchor when switching mode.
  useEffect(() => {
    setIsPlaying(false);
    setAnchorDate(date);
    setSliderOffset(0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode]);

  // Clean up debounce timer on unmount.
  useEffect(() => {
    return () => {
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
      }
    };
  }, []);

  // Playback timer: advances +1 day (Transits) or +30 days (Progressions) every 500ms.
  useEffect(() => {
    if (!isPlaying) return;
    const stepDays = mode === 'transits' ? 1 : 30;
    const timer = window.setInterval(() => {
      const cur = latestRef.current;
      const next = shiftDateString(cur.date, { days: stepDays }, cur.minDate);
      if (next === cur.date) {
        setIsPlaying(false);
        return;
      }
      setAnchorDate(next);
      setSliderOffset(0);
      cur.onStepDate(next, cur.time, cur.timezone);
    }, 500);
    return () => window.clearInterval(timer);
  }, [isPlaying, mode]);

  const applyStep = useCallback(
    (delta: { years?: number; months?: number; days?: number }) => {
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
        debounceRef.current = null;
      }
      const next = shiftDateString(date, delta, minDate);
      setAnchorDate(next);
      setSliderOffset(0);
      onStepDate(next, time, timezone);
    },
    [date, time, timezone, minDate, onStepDate],
  );

  const handleNow = useCallback(() => {
    setIsPlaying(false);
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    const now = nowLocalParts();
    const clampedDate = minDate && now.date < minDate ? minDate : now.date;
    setAnchorDate(clampedDate);
    setSliderOffset(0);
    onStepDate(clampedDate, now.time, now.tz);
  }, [minDate, onStepDate]);

  const sliderMin = mode === 'transits' ? -180 : -3650;
  const sliderMax = mode === 'transits' ? 180 : 3650;
  const sliderStep = mode === 'transits' ? 1 : 30;
  const rangeLabel = mode === 'transits' ? '±6 mo' : '±10 yrs';

  const handleSliderChange = (rawOffset: number) => {
    setIsPlaying(false);
    setSliderOffset(rawOffset);
    const nextDate = shiftDateString(anchorDate, { days: rawOffset }, minDate);
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
    }
    debounceRef.current = window.setTimeout(() => {
      debounceRef.current = null;
      latestRef.current.onStepDate(
        nextDate,
        latestRef.current.time,
        latestRef.current.timezone,
      );
    }, 110);
  };

  return (
    <div
      className={`time-machine-scrubber no-print ${
        mode === 'transits' ? 'scrubber-transits' : 'scrubber-progressions'
      }`}
      aria-label={`${mode === 'transits' ? 'Transits' : 'Progressions'} Time-Machine Scrubber`}
    >
      <div className="scrubber-head">
        <div className="scrubber-title-row">
          <span
            className={`scrubber-mode-badge ${
              mode === 'transits' ? 'scrubber-badge-cyan' : 'scrubber-badge-violet'
            }`}
          >
            {mode === 'transits' ? 'Transits' : 'Progressions'}
          </span>
          <span className="scrubber-readout mono">
            {date} · {time.slice(0, 5)} · {timezone}
          </span>
          {isLoading && (
            <span className="scrubber-loading-dot" title="Updating sky…" aria-label="Updating sky" />
          )}
        </div>
        <span className="scrubber-range-hint muted">
          {rangeLabel} ({sliderOffset === 0 ? 'anchor' : `${sliderOffset > 0 ? '+' : ''}${sliderOffset}d`})
        </span>
      </div>

      <div className="scrubber-slider-row">
        <input
          type="range"
          className="scrubber-slider"
          aria-label="Time-Machine date offset"
          min={sliderMin}
          max={sliderMax}
          step={sliderStep}
          value={sliderOffset}
          onChange={(e) => handleSliderChange(Number(e.target.value))}
        />
      </div>

      <div className="scrubber-controls">
        <div className="scrubber-step-group">
          <button
            type="button"
            className="btn-chip scrubber-btn"
            onClick={() => applyStep({ years: -1 })}
          >
            -1Y
          </button>
          <button
            type="button"
            className="btn-chip scrubber-btn"
            onClick={() => applyStep({ months: -1 })}
          >
            -1M
          </button>
          <button
            type="button"
            className="btn-chip scrubber-btn"
            onClick={() => applyStep({ days: -1 })}
          >
            -1D
          </button>
        </div>

        <div className="scrubber-play-group">
          <button
            type="button"
            className={`btn-chip scrubber-btn scrubber-play-btn ${isPlaying ? 'btn-chip-active' : ''}`}
            aria-pressed={isPlaying}
            onClick={() => setIsPlaying((p) => !p)}
          >
            {isPlaying ? 'Pause' : 'Play'}
          </button>
          <button type="button" className="btn-chip scrubber-btn" onClick={handleNow}>
            Now
          </button>
        </div>

        <div className="scrubber-step-group">
          <button
            type="button"
            className="btn-chip scrubber-btn"
            onClick={() => applyStep({ days: 1 })}
          >
            +1D
          </button>
          <button
            type="button"
            className="btn-chip scrubber-btn"
            onClick={() => applyStep({ months: 1 })}
          >
            +1M
          </button>
          <button
            type="button"
            className="btn-chip scrubber-btn"
            onClick={() => applyStep({ years: 1 })}
          >
            +1Y
          </button>
        </div>
      </div>
    </div>
  );
}
