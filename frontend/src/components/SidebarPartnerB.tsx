// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useId, useRef, useState } from 'react';
import { searchLocations } from '../api/client';
import type { LocationRecord } from '../types/chart';
import {
  formatDecimalCoord,
  isPlainDecimal,
  parseCoordinate,
  parseCoordinatePair,
} from '../utils/coordinates';
import { formatLocationLabel } from '../utils/locationFormat';
import type { PartnerBFormState } from '../utils/partnerState';
import { TimezoneSelect } from './TimezoneSelect';

interface PartnerPreset {
  chip: string;
  labelB: string;
  cityQuery: string;
  date: string;
  time: string;
  timezone: string;
  latitude: string;
  longitude: string;
}

const SIDEBAR_PARTNER_PRESETS: readonly PartnerPreset[] = [
  {
    chip: '1962 Stellium',
    labelB: 'New Delhi 1962',
    cityQuery: 'New Delhi, India',
    date: '1962-02-05',
    time: '05:30:00',
    timezone: 'Asia/Kolkata',
    latitude: '28.6139',
    longitude: '77.2090',
  },
  {
    chip: 'Sydney',
    labelB: 'Sydney 1995',
    cityQuery: 'Sydney, New South Wales, Australia',
    date: '1995-12-25',
    time: '18:00:00',
    timezone: 'Australia/Sydney',
    latitude: '-33.8688',
    longitude: '151.2093',
  },
  {
    chip: 'J2000',
    labelB: 'London J2000',
    cityQuery: 'London, England, United Kingdom',
    date: '2000-01-01',
    time: '12:00:00',
    timezone: 'Europe/London',
    latitude: '51.5074',
    longitude: '-0.1278',
  },
];

interface SidebarPartnerBProps {
  mode: 'synastry' | 'composite';
  partnerB: PartnerBFormState;
  onChange: (next: PartnerBFormState) => void;
  onSubmit: () => void;
  isLoading: boolean;
  errorMsg: string | null;
}

export function SidebarPartnerB({
  mode,
  partnerB,
  onChange,
  onSubmit,
  isLoading,
  errorMsg,
}: SidebarPartnerBProps) {
  const [manualOpen, setManualOpen] = useState(false);
  const [suggestions, setSuggestions] = useState<LocationRecord[]>([]);
  const [showDropdown, setShowDropdown] = useState(false);
  const [activeSuggestion, setActiveSuggestion] = useState(-1);
  const [isSearching, setIsSearching] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);
  const searchAbortRef = useRef<AbortController | null>(null);
  const searchTimerRef = useRef<number | null>(null);
  const autocompleteWrapRef = useRef<HTMLDivElement | null>(null);
  const cityInputRef = useRef<HTMLInputElement | null>(null);
  const listboxId = useId();

  useEffect(() => {
    if (!showDropdown) return;
    const handleOutside = (ev: MouseEvent) => {
      if (autocompleteWrapRef.current && !autocompleteWrapRef.current.contains(ev.target as Node)) {
        setShowDropdown(false);
      }
    };
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, [showDropdown]);

  useEffect(() => {
    return () => {
      if (searchTimerRef.current !== null) {
        window.clearTimeout(searchTimerRef.current);
      }
      searchAbortRef.current?.abort();
    };
  }, []);

  const cancelPendingSearch = () => {
    if (searchTimerRef.current !== null) {
      window.clearTimeout(searchTimerRef.current);
      searchTimerRef.current = null;
    }
    searchAbortRef.current?.abort();
    searchAbortRef.current = null;
    setIsSearching(false);
  };

  const selectSuggestion = (loc: LocationRecord) => {
    cancelPendingSearch();
    onChange({
      ...partnerB,
      cityQuery: formatLocationLabel(loc),
      latitude: loc.latitude.toFixed(4),
      longitude: loc.longitude.toFixed(4),
      timezone: loc.timezone,
    });
    setSuggestions([]);
    setShowDropdown(false);
    setActiveSuggestion(-1);
    setLocalError(null);
  };

  const applyPreset = (p: PartnerPreset) => {
    cancelPendingSearch();
    onChange({
      ...partnerB,
      labelB: p.labelB,
      cityQuery: p.cityQuery,
      date: p.date,
      time: p.time,
      unknownTime: false,
      timezone: p.timezone,
      latitude: p.latitude,
      longitude: p.longitude,
    });
    setSuggestions([]);
    setShowDropdown(false);
    setLocalError(null);
  };

  const handleCityInput = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      cancelPendingSearch();
      onChange({
        ...partnerB,
        cityQuery: val,
        latitude: formatDecimalCoord(pair.latitude),
        longitude: formatDecimalCoord(pair.longitude),
      });
      setManualOpen(true);
      setSuggestions([]);
      setShowDropdown(false);
      setLocalError(null);
      return;
    }

    onChange({ ...partnerB, cityQuery: val });
    cancelPendingSearch();
    const q = val.trim();
    if (q.length < 2) {
      setSuggestions([]);
      setShowDropdown(false);
      return;
    }

    const controller = new AbortController();
    searchAbortRef.current = controller;
    searchTimerRef.current = window.setTimeout(() => {
      searchTimerRef.current = null;
      if (controller.signal.aborted) return;
      setIsSearching(true);
      searchLocations(q, 8, controller.signal)
        .then((res) => {
          setSuggestions(res.locations);
          setShowDropdown(true);
          setActiveSuggestion(res.locations.length > 0 ? 0 : -1);
        })
        .catch(() => {
          if (!controller.signal.aborted) setSuggestions([]);
        })
        .finally(() => {
          if (!controller.signal.aborted) setIsSearching(false);
        });
    }, 180);
  };

  const handleLatChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      onChange({
        ...partnerB,
        latitude: formatDecimalCoord(pair.latitude),
        longitude: formatDecimalCoord(pair.longitude),
      });
      setLocalError(null);
      return;
    }
    onChange({ ...partnerB, latitude: val });
  };

  const handleLonChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      onChange({
        ...partnerB,
        latitude: formatDecimalCoord(pair.latitude),
        longitude: formatDecimalCoord(pair.longitude),
      });
      setLocalError(null);
      return;
    }
    onChange({ ...partnerB, longitude: val });
  };

  const handleFormSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const lat = parseCoordinate(partnerB.latitude, 'lat');
    const lon = parseCoordinate(partnerB.longitude, 'lon');
    if (lat === null) {
      setLocalError('Latitude must be -90°..+90° (decimal or DMS).');
      return;
    }
    if (lon === null) {
      setLocalError('Longitude must be -180°..+180° (decimal or DMS).');
      return;
    }
    if (!isPlainDecimal(partnerB.latitude) || !isPlainDecimal(partnerB.longitude)) {
      onChange({
        ...partnerB,
        latitude: formatDecimalCoord(lat),
        longitude: formatDecimalCoord(lon),
      });
    }
    setLocalError(null);
    onSubmit();
  };

  const parsedLat = parseCoordinate(partnerB.latitude, 'lat');
  const parsedLon = parseCoordinate(partnerB.longitude, 'lon');

  return (
    <form
      className="card sidebar-form sidebar-partner-drawer"
      aria-label={`Person B birth data for ${mode}`}
      onSubmit={handleFormSubmit}
      noValidate
    >
      <div className="sidebar-form-head">
        <h2>Person B</h2>
        <span className={`pill ${mode === 'synastry' ? 'pill-rose' : 'pill-accent'}`}>
          {mode === 'synastry' ? 'Synastry' : 'Composite'}
        </span>
      </div>

      <div className="sidebar-presets" aria-label="Partner B quick presets">
        {SIDEBAR_PARTNER_PRESETS.map((p) => (
          <button
            key={p.chip}
            type="button"
            className="btn-chip"
            onClick={() => applyPreset(p)}
          >
            {p.chip}
          </button>
        ))}
      </div>

      <div className="sidebar-fields">
        <div className="field">
          <label htmlFor="side-partner-label">Partner Name</label>
          <input
            id="side-partner-label"
            type="text"
            value={partnerB.labelB}
            onChange={(e) => onChange({ ...partnerB, labelB: e.target.value })}
            placeholder="Partner B"
          />
        </div>

        <div className="field">
          <label htmlFor="side-partner-date">Birth Date</label>
          <input
            id="side-partner-date"
            type="date"
            min="1800-01-01"
            max="2399-12-31"
            value={partnerB.date}
            onChange={(e) => onChange({ ...partnerB, date: e.target.value })}
            required
          />
        </div>

        <div className="field">
          <label htmlFor="side-partner-time">Local Birth Time</label>
          <input
            id="side-partner-time"
            type="time"
            step="1"
            value={partnerB.time}
            disabled={partnerB.unknownTime}
            onChange={(e) => onChange({ ...partnerB, time: e.target.value })}
            required={!partnerB.unknownTime}
          />
          <label className="checkbox-inline" htmlFor="side-partner-unknown-time">
            <input
              id="side-partner-unknown-time"
              type="checkbox"
              checked={partnerB.unknownTime}
              onChange={(e) => onChange({ ...partnerB, unknownTime: e.target.checked })}
            />
            Unknown birth time (no houses/ASC)
          </label>
        </div>

        <div className="field autocomplete-wrap" ref={autocompleteWrapRef}>
          <label htmlFor="side-partner-city">Birth Location</label>
          <div className="location-input-box">
            <svg
              className="location-input-pin"
              width="15"
              height="15"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M21 10c0 7-9 13-9 13s-9-6-9-13a9 9 0 0 1 18 0z" />
              <circle cx="12" cy="10" r="3" />
            </svg>
            <input
              id="side-partner-city"
              ref={cityInputRef}
              type="text"
              role="combobox"
              aria-expanded={showDropdown && suggestions.length > 0}
              aria-controls={listboxId}
              aria-autocomplete="list"
              placeholder="City, town, or barangay..."
              value={partnerB.cityQuery}
              onChange={(e) => handleCityInput(e.target.value)}
              onKeyDown={(e) => {
                if (!showDropdown || suggestions.length === 0) return;
                if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  setActiveSuggestion((prev) => (prev + 1) % suggestions.length);
                } else if (e.key === 'ArrowUp') {
                  e.preventDefault();
                  setActiveSuggestion((prev) => (prev <= 0 ? suggestions.length - 1 : prev - 1));
                } else if (e.key === 'Enter' && activeSuggestion >= 0) {
                  const chosen = suggestions[activeSuggestion];
                  if (chosen) {
                    e.preventDefault();
                    selectSuggestion(chosen);
                  }
                } else if (e.key === 'Escape') {
                  setShowDropdown(false);
                }
              }}
            />
            {isSearching ? (
              <span className="location-input-spinner" aria-hidden="true" />
            ) : partnerB.cityQuery.trim().length > 0 ? (
              <button
                type="button"
                className="location-input-clear"
                aria-label="Clear Partner B birth location"
                onClick={() => {
                  cancelPendingSearch();
                  onChange({ ...partnerB, cityQuery: '' });
                  setSuggestions([]);
                  setShowDropdown(false);
                  setActiveSuggestion(-1);
                  cityInputRef.current?.focus();
                }}
              >
                ×
              </button>
            ) : null}

            {showDropdown && suggestions.length > 0 && (
              <ul id={listboxId} className="autocomplete-list" role="listbox">
                {suggestions.map((loc, idx) => (
                  <li
                    key={loc.geoname_id}
                    role="option"
                    aria-selected={idx === activeSuggestion}
                    className={idx === activeSuggestion ? 'active' : undefined}
                    onMouseDown={(ev) => {
                      ev.preventDefault();
                      selectSuggestion(loc);
                    }}
                  >
                    <span className="loc-primary">{formatLocationLabel(loc)}</span>
                    <span className="loc-meta mono">
                      {loc.timezone} · {loc.latitude.toFixed(2)}°, {loc.longitude.toFixed(2)}°
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>
          {isSearching && <span className="field-hint">Searching locations…</span>}

          <div className="coord-summary">
            <span className="mono">
              {partnerB.timezone} ({parsedLat !== null ? parsedLat.toFixed(2) : partnerB.latitude}°,{' '}
              {parsedLon !== null ? parsedLon.toFixed(2) : partnerB.longitude}°)
            </span>
            <button
              type="button"
              className="btn-link"
              onClick={() => setManualOpen((v) => !v)}
            >
              {manualOpen ? 'Hide coords' : 'Manual coords'}
            </button>
          </div>
        </div>

        {manualOpen && (
          <div className="manual-box sidebar-manual-box">
            <div className="field">
              <label htmlFor="side-partner-lat">Latitude</label>
              <input
                id="side-partner-lat"
                type="text"
                inputMode="decimal"
                placeholder={`13.7369 or 13°44'12.7"N`}
                value={partnerB.latitude}
                onChange={(e) => handleLatChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(partnerB.latitude)) {
                    const parsed = parseCoordinate(partnerB.latitude, 'lat');
                    if (parsed !== null) {
                      onChange({ ...partnerB, latitude: formatDecimalCoord(parsed) });
                    }
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="side-partner-lon">Longitude</label>
              <input
                id="side-partner-lon"
                type="text"
                inputMode="decimal"
                placeholder={`124.106 or 124°06'21.6"E`}
                value={partnerB.longitude}
                onChange={(e) => handleLonChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(partnerB.longitude)) {
                    const parsed = parseCoordinate(partnerB.longitude, 'lon');
                    if (parsed !== null) {
                      onChange({ ...partnerB, longitude: formatDecimalCoord(parsed) });
                    }
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="side-partner-tz">IANA Timezone</label>
              <TimezoneSelect
                id="side-partner-tz"
                value={partnerB.timezone}
                onChange={(tz) => onChange({ ...partnerB, timezone: tz })}
              />
            </div>
          </div>
        )}
      </div>

      <button type="submit" className="btn-gold-outline sidebar-submit-btn" disabled={isLoading}>
        {isLoading
          ? 'Calculating…'
          : mode === 'synastry'
            ? 'Calculate Synastry'
            : 'Calculate Composite Chart'}
      </button>

      {(localError || errorMsg) && (
        <div className="alert alert-danger" role="alert">
          {localError ?? errorMsg}
        </div>
      )}
    </form>
  );
}
