// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useId, useRef, useState } from 'react';
import {
  NatalisApiError,
  createVaultChart,
  deleteVaultChart as deleteCloudVaultChart,
  listVaultCharts,
  searchLocations,
} from '../api/client';
import {
  type SavedChartEntry,
  deleteSavedChart,
  exportSavedChartsJson,
  importSavedChartsJson,
  listSavedCharts,
  saveChartEntry,
} from '../utils/chartVault';
import {
  formatDecimalCoord,
  isPlainDecimal,
  parseCoordinate,
  parseCoordinatePair,
} from '../utils/coordinates';
import { formatLocationLabel } from '../utils/locationFormat';
import { TimezoneSelect } from './TimezoneSelect';
import type {
  AmbiguousTimeDetails,
  DstDisambiguation,
  LocationRecord,
  MeResponse,
  NatalChartApiRequest,
  NatalHouseSystem,
  NodeMode,
  NonExistentTimeDetails,
  PolarHouseFallback,
  SavedChartRecord,
  ZodiacMode,
} from '../types/chart';

interface BirthFormProps {
  onSubmit: (request: NatalChartApiRequest) => void;
  isLoading: boolean;
  apiError: NatalisApiError | null;
  account?: MeResponse | null;
  onVaultChanged?: () => void;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
  initialZodiacMode?: ZodiacMode;
}

function recordToSavedChartEntry(rec: SavedChartRecord): SavedChartEntry {
  const b = rec.birth_input ?? {};
  const str = (keys: string[], fallback: string) => {
    for (const k of keys) {
      const v = b[k];
      if (typeof v === 'string' && v.trim()) return v.trim();
    }
    return fallback;
  };
  const num = (keys: string[], fallback: number) => {
    for (const k of keys) {
      const v = b[k];
      if (typeof v === 'number' && Number.isFinite(v)) return v;
      if (typeof v === 'string') {
        const parsed = Number(v);
        if (Number.isFinite(parsed)) return parsed;
      }
    }
    return fallback;
  };
  const bool = (keys: string[], fallback: boolean) => {
    for (const k of keys) {
      if (typeof b[k] === 'boolean') return b[k] as boolean;
    }
    return fallback;
  };

  const tz = str(['timezone'], 'UTC');
  const parsedTime = Date.parse(rec.updated_at || rec.created_at);
  return {
    id: rec.id,
    name: rec.label,
    cityLabel: str(['cityLabel', 'city_label'], tz),
    date: str(['date'], '2000-01-01'),
    time: str(['time'], '12:00:00'),
    unknownTime: bool(['unknownTime', 'unknown_time'], false),
    timezone: tz,
    latitude: num(['latitude'], 0),
    longitude: num(['longitude'], 0),
    zodiacMode: str(['zodiacMode', 'zodiac_mode'], 'tropical') as ZodiacMode,
    houseSystem: str(['houseSystem', 'house_system'], 'placidus') as NatalHouseSystem,
    polarFallback: str(['polarFallback', 'polar_fallback'], 'porphyry') as PolarHouseFallback,
    nodeMode: str(['nodeMode', 'node_mode'], 'true') as NodeMode,
    includeMinor: bool(['includeMinor', 'include_minor_aspects'], false),
    savedAt: Number.isFinite(parsedTime) ? parsedTime : Date.now(),
  };
}

interface Preset {
  label: string;
  cityLabel: string;
  date: string;
  time: string;
  timezone: string;
  latitude: number;
  longitude: number;
}

const PRESETS: readonly Preset[] = [
  {
    label: 'J2000 London',
    cityLabel: 'London, England, United Kingdom',
    date: '2000-01-01',
    time: '12:00:00',
    timezone: 'Europe/London',
    latitude: 51.5074,
    longitude: -0.1278,
  },
  {
    label: '1962 Aquarius Stellium',
    cityLabel: 'New Delhi, India',
    date: '1962-02-05',
    time: '05:30:00',
    timezone: 'Asia/Kolkata',
    latitude: 28.6139,
    longitude: 77.209,
  },
  {
    label: 'Arctic Tromsø',
    cityLabel: 'Tromsø, Norway',
    date: '1975-12-10',
    time: '08:00:00',
    timezone: 'Europe/Oslo',
    latitude: 69.6492,
    longitude: 18.9553,
  },
  {
    label: 'NYC DST Fold',
    cityLabel: 'New York, New York, United States',
    date: '2021-11-07',
    time: '01:30:00',
    timezone: 'America/New_York',
    latitude: 40.7128,
    longitude: -74.006,
  },
];

function isAmbiguousDetails(d: unknown): d is AmbiguousTimeDetails {
  return (
    typeof d === 'object' &&
    d !== null &&
    'earlier_offset_formatted' in d &&
    'later_offset_formatted' in d
  );
}

function isGapDetails(d: unknown): d is NonExistentTimeDetails {
  return typeof d === 'object' && d !== null && 'next_valid_local' in d;
}

export function BirthForm({
  onSubmit,
  isLoading,
  apiError,
  account = null,
  onVaultChanged,
  onOpenAuth,
  onOpenAccount,
  initialZodiacMode = 'tropical',
}: BirthFormProps) {
  const [date, setDate] = useState('2000-01-01');
  const [time, setTime] = useState('12:00:00');
  const [unknownTime, setUnknownTime] = useState(false);

  const [cityQuery, setCityQuery] = useState('London, England, United Kingdom');
  const [suggestions, setSuggestions] = useState<LocationRecord[]>([]);
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [activeSuggestion, setActiveSuggestion] = useState(-1);
  const [searchingCities, setSearchingCities] = useState(false);
  const [citySearchNote, setCitySearchNote] = useState<string | null>(null);
  const autocompleteWrapRef = useRef<HTMLDivElement | null>(null);
  const cityInputRef = useRef<HTMLInputElement | null>(null);

  const [manualOverride, setManualOverride] = useState(false);
  const [latitude, setLatitude] = useState('51.5074');
  const [longitude, setLongitude] = useState('-0.1278');
  const [timezone, setTimezone] = useState('Europe/London');

  const [zodiacMode, setZodiacMode] = useState<ZodiacMode>(initialZodiacMode);
  useEffect(() => {
    setZodiacMode(initialZodiacMode);
  }, [initialZodiacMode]);
  const [houseSystem, setHouseSystem] = useState<NatalHouseSystem>('placidus');
  const [polarFallback, setPolarFallback] = useState<PolarHouseFallback>('porphyry');
  const [nodeMode, setNodeMode] = useState<NodeMode>('true');
  const [includeMinor, setIncludeMinor] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);

  const [validationError, setValidationError] = useState<string | null>(null);
  const suppressNextSearch = useRef(true);
  const listboxId = useId();
  const advancedDrawerId = useId();

  // Benchmarks dropdown menu state
  const [benchmarksOpen, setBenchmarksOpen] = useState(false);
  const benchmarksRef = useRef<HTMLDivElement | null>(null);

  // Chart Vault state (Cloud Vault when signed in; IndexedDB local fallback when signed out)
  const [savedCharts, setSavedCharts] = useState<SavedChartEntry[]>([]);
  const [cloudMaxCharts, setCloudMaxCharts] = useState<number | null>(null);
  const [saveBarOpen, setSaveBarOpen] = useState(false);
  const [saveName, setSaveName] = useState('');
  const [isSavingVault, setIsSavingVault] = useState(false);
  const [vaultMessage, setVaultMessage] = useState<string | null>(null);
  const [vaultError, setVaultError] = useState<string | null>(null);
  const [vaultUpgradePrompt, setVaultUpgradePrompt] = useState(false);
  const importInputRef = useRef<HTMLInputElement | null>(null);

  const accountUserId = account?.user.id ?? null;

  useEffect(() => {
    let active = true;
    setVaultUpgradePrompt(false);
    if (accountUserId) {
      void listVaultCharts()
        .then((res) => {
          if (!active) return;
          setSavedCharts(res.charts.map(recordToSavedChartEntry));
          setCloudMaxCharts(res.max_charts);
        })
        .catch(() => {
          if (!active) return;
          setSavedCharts([]);
          setVaultError('Unable to load Cloud Vault right now.');
        });
    } else {
      setCloudMaxCharts(null);
      void listSavedCharts().then((entries) => {
        if (active) setSavedCharts(entries);
      });
    }
    return () => {
      active = false;
    };
  }, [accountUserId]);

  useEffect(() => {
    if (!dropdownOpen) return;
    const handleOutside = (ev: MouseEvent) => {
      if (autocompleteWrapRef.current && !autocompleteWrapRef.current.contains(ev.target as Node)) {
        setDropdownOpen(false);
      }
    };
    document.addEventListener('mousedown', handleOutside);
    return () => document.removeEventListener('mousedown', handleOutside);
  }, [dropdownOpen]);

  useEffect(() => {
    if (!benchmarksOpen) return;
    const handleOutside = (ev: MouseEvent) => {
      if (benchmarksRef.current && !benchmarksRef.current.contains(ev.target as Node)) {
        setBenchmarksOpen(false);
      }
    };
    const handleKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') setBenchmarksOpen(false);
    };
    document.addEventListener('mousedown', handleOutside);
    document.addEventListener('keydown', handleKey);
    return () => {
      document.removeEventListener('mousedown', handleOutside);
      document.removeEventListener('keydown', handleKey);
    };
  }, [benchmarksOpen]);

  useEffect(() => {
    if (suppressNextSearch.current) {
      suppressNextSearch.current = false;
      return;
    }

    const q = cityQuery.trim();
    if (parseCoordinatePair(q)) {
      return;
    }
    if (q.length < 2) {
      setSuggestions([]);
      setDropdownOpen(false);
      setCitySearchNote(null);
      return;
    }

    const controller = new AbortController();
    const timer = window.setTimeout(async () => {
      setSearchingCities(true);
      setCitySearchNote(null);
      try {
        const res = await searchLocations(q, 10, controller.signal);
        setSuggestions(res.locations);
        setDropdownOpen(true);
        setActiveSuggestion(res.locations.length > 0 ? 0 : -1);
        if (res.locations.length === 0) {
          setCitySearchNote(
            'No matching place found. Try adding province/country or use Manual coords below.',
          );
        }
      } catch (err) {
        if ((err as Error).name !== 'AbortError') {
          setCitySearchNote('Location search unavailable — enter manual coordinates.');
        }
      } finally {
        setSearchingCities(false);
      }
    }, 180);

    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [cityQuery]);

  const selectCity = (loc: LocationRecord) => {
    suppressNextSearch.current = true;
    setCityQuery(formatLocationLabel(loc));
    setLatitude(loc.latitude.toFixed(4));
    setLongitude(loc.longitude.toFixed(4));
    setTimezone(loc.timezone);
    setSuggestions([]);
    setDropdownOpen(false);
    setCitySearchNote(null);
  };

  const applyPreset = (p: Preset) => {
    suppressNextSearch.current = true;
    setDate(p.date);
    setTime(p.time);
    setUnknownTime(false);
    setCityQuery(p.cityLabel);
    setLatitude(String(p.latitude));
    setLongitude(String(p.longitude));
    setTimezone(p.timezone);
    setSuggestions([]);
    setDropdownOpen(false);
    setValidationError(null);
    setBenchmarksOpen(false);
  };

  const handleOpenSaveBar = () => {
    setSaveName(cityQuery.trim() || timezone.trim() || 'My Chart');
    setVaultError(null);
    setVaultMessage(null);
    setSaveBarOpen(true);
  };

  const handleSaveCurrentChart = async () => {
    if (isSavingVault) return;
    const cleanName = saveName.trim();
    if (!cleanName) {
      setVaultError('Enter a name for this chart.');
      return;
    }
    const lat = parseCoordinate(latitude, 'lat');
    const lon = parseCoordinate(longitude, 'lon');
    if (lat === null || lon === null) {
      setVaultError('Fix latitude/longitude before saving.');
      return;
    }
    if (!timezone.trim()) {
      setVaultError('Timezone is required before saving.');
      return;
    }
    const entryPayload = {
      name: cleanName,
      cityLabel: cityQuery.trim() || timezone.trim(),
      date,
      time: unknownTime ? '12:00:00' : time,
      unknownTime,
      timezone: timezone.trim(),
      latitude: lat,
      longitude: lon,
      zodiacMode,
      houseSystem,
      polarFallback,
      nodeMode,
      includeMinor,
    };

    setIsSavingVault(true);
    try {
      setVaultUpgradePrompt(false);
      if (account) {
        await createVaultChart(cleanName, entryPayload);
        const refreshed = await listVaultCharts();
        setSavedCharts(refreshed.charts.map(recordToSavedChartEntry));
        setCloudMaxCharts(refreshed.max_charts);
        onVaultChanged?.();
        setSaveBarOpen(false);
        setVaultError(null);
        setVaultMessage(`Saved "${cleanName}" to Cloud Vault.`);
      } else {
        await saveChartEntry(entryPayload);
        const updated = await listSavedCharts();
        setSavedCharts(updated);
        setSaveBarOpen(false);
        setVaultError(null);
        setVaultMessage(`Saved "${cleanName}" locally.`);
      }
    } catch (err) {
      if (err instanceof NatalisApiError && err.code === 'vault_limit_reached') {
        setVaultUpgradePrompt(true);
      }
      setVaultError(err instanceof Error ? err.message : 'Unable to save chart.');
    } finally {
      setIsSavingVault(false);
    }
  };

  const handleLoadSavedChart = (entry: SavedChartEntry) => {
    suppressNextSearch.current = true;
    setDate(entry.date);
    setTime(entry.time);
    setUnknownTime(entry.unknownTime);
    setCityQuery(entry.cityLabel);
    setLatitude(formatDecimalCoord(entry.latitude));
    setLongitude(formatDecimalCoord(entry.longitude));
    setTimezone(entry.timezone);
    setZodiacMode(entry.zodiacMode);
    setHouseSystem(entry.houseSystem);
    setPolarFallback(entry.polarFallback);
    setNodeMode(entry.nodeMode);
    setIncludeMinor(entry.includeMinor);
    setSuggestions([]);
    setDropdownOpen(false);
    setValidationError(null);
    setVaultError(null);
    setVaultMessage(`Loaded "${entry.name}".`);
    onSubmit({
      date: entry.date,
      time: entry.unknownTime ? null : entry.time,
      unknown_time: entry.unknownTime,
      timezone: entry.timezone,
      disambiguation: null,
      latitude: entry.latitude,
      longitude: entry.longitude,
      zodiac_mode: entry.zodiacMode,
      house_system: entry.houseSystem,
      polar_fallback: entry.polarFallback,
      node_mode: entry.nodeMode,
      include_minor_aspects: entry.includeMinor,
    });
  };

  const handleDeleteSavedChart = async (id: string, name: string) => {
    try {
      setVaultUpgradePrompt(false);
      if (account) {
        await deleteCloudVaultChart(id);
        const refreshed = await listVaultCharts();
        setSavedCharts(refreshed.charts.map(recordToSavedChartEntry));
        setCloudMaxCharts(refreshed.max_charts);
        onVaultChanged?.();
      } else {
        await deleteSavedChart(id);
        const updated = await listSavedCharts();
        setSavedCharts(updated);
      }
      setVaultError(null);
      setVaultMessage(`Removed "${name}".`);
    } catch (err) {
      setVaultError(err instanceof Error ? err.message : 'Unable to delete chart.');
    }
  };

  const handleExportVault = () => {
    const json = exportSavedChartsJson(savedCharts);
    const blob = new Blob([json], { type: 'application/json;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `natalis-vault-${new Date().toISOString().slice(0, 10)}.json`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    setVaultError(null);
    setVaultMessage(`Exported ${savedCharts.length} chart(s) as JSON.`);
  };

  const handleImportVaultFile = async (file: File | null) => {
    if (!file) return;
    try {
      setVaultUpgradePrompt(false);
      const text = await file.text();
      if (account) {
        const parsed = JSON.parse(text) as unknown;
        const candidates = Array.isArray(parsed)
          ? parsed
          : typeof parsed === 'object' &&
              parsed !== null &&
              Array.isArray((parsed as { charts?: unknown[] }).charts)
            ? ((parsed as { charts: unknown[] }).charts)
            : null;
        if (!candidates) {
          throw new Error('Invalid vault format: expected a JSON array or { charts: [...] }.');
        }
        let importedCount = 0;
        for (const item of candidates) {
          if (typeof item !== 'object' || item === null) continue;
          const obj = item as Record<string, unknown>;
          const label =
            typeof obj.name === 'string' && obj.name.trim()
              ? obj.name.trim()
              : typeof obj.label === 'string' && obj.label.trim()
                ? obj.label.trim()
                : 'Imported Chart';
          try {
            await createVaultChart(label, obj);
            importedCount += 1;
          } catch (err) {
            if (err instanceof NatalisApiError && err.code === 'vault_limit_reached') {
              setVaultUpgradePrompt(true);
              const refreshed = await listVaultCharts();
              setSavedCharts(refreshed.charts.map(recordToSavedChartEntry));
              setCloudMaxCharts(refreshed.max_charts);
              onVaultChanged?.();
              setVaultError(
                `Imported ${importedCount} chart(s) before reaching your Free Cloud Vault limit.`,
              );
              return;
            }
            throw err;
          }
        }
        const refreshed = await listVaultCharts();
        setSavedCharts(refreshed.charts.map(recordToSavedChartEntry));
        setCloudMaxCharts(refreshed.max_charts);
        onVaultChanged?.();
        setVaultError(null);
        setVaultMessage(`Imported ${importedCount} chart(s) into Cloud Vault.`);
      } else {
        const { imported, entries } = await importSavedChartsJson(text);
        setSavedCharts(entries);
        setVaultError(null);
        setVaultMessage(`Imported ${imported} chart(s) into local vault.`);
      }
    } catch (err) {
      setVaultError(err instanceof Error ? err.message : 'Failed to import JSON vault.');
    } finally {
      if (importInputRef.current) importInputRef.current.value = '';
    }
  };

  const handleLatitudeChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      setLatitude(formatDecimalCoord(pair.latitude));
      setLongitude(formatDecimalCoord(pair.longitude));
      setValidationError(null);
      return;
    }
    setLatitude(val);
  };

  const handleLongitudeChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      setLatitude(formatDecimalCoord(pair.latitude));
      setLongitude(formatDecimalCoord(pair.longitude));
      setValidationError(null);
      return;
    }
    setLongitude(val);
  };

  const handleCityInputChange = (val: string) => {
    const pair = parseCoordinatePair(val);
    if (pair) {
      suppressNextSearch.current = true;
      setCityQuery(val);
      setLatitude(formatDecimalCoord(pair.latitude));
      setLongitude(formatDecimalCoord(pair.longitude));
      setManualOverride(true);
      setSuggestions([]);
      setDropdownOpen(false);
      setCitySearchNote('Parsed coordinates — verify IANA timezone below.');
      setValidationError(null);
      return;
    }
    setCityQuery(val);
  };

  const buildAndSubmit = (disambiguation: DstDisambiguation | null = null) => {
    const lat = parseCoordinate(latitude, 'lat');
    const lon = parseCoordinate(longitude, 'lon');
    if (lat === null) {
      setValidationError(
        'Latitude must be between -90° and +90° (decimal or DMS, e.g. 13°44\'12.7"N).',
      );
      return;
    }
    if (lon === null) {
      setValidationError(
        'Longitude must be between -180° and +180° (decimal or DMS, e.g. 124°06\'21.6"E).',
      );
      return;
    }
    if (!isPlainDecimal(latitude)) {
      setLatitude(formatDecimalCoord(lat));
    }
    if (!isPlainDecimal(longitude)) {
      setLongitude(formatDecimalCoord(lon));
    }
    if (!timezone.trim()) {
      setValidationError('Select a birth city or supply a valid IANA timezone (e.g. Europe/London).');
      return;
    }
    setValidationError(null);

    onSubmit({
      date,
      time: unknownTime ? null : time,
      unknown_time: unknownTime,
      timezone: timezone.trim(),
      disambiguation,
      latitude: lat,
      longitude: lon,
      zodiac_mode: zodiacMode,
      house_system: houseSystem,
      polar_fallback: polarFallback,
      node_mode: nodeMode,
      include_minor_aspects: includeMinor,
    });
  };

  const ambiguousDetails =
    apiError?.code === 'ambiguous_local_time' && isAmbiguousDetails(apiError.details)
      ? apiError.details
      : null;

  const gapDetails =
    apiError?.code === 'non_existent_local_time' && isGapDetails(apiError.details)
      ? apiError.details
      : null;

  const customAdvancedCount =
    (nodeMode !== 'true' ? 1 : 0) +
    (polarFallback !== 'porphyry' ? 1 : 0) +
    (includeMinor ? 1 : 0);

  const parsedLatSummary = parseCoordinate(latitude, 'lat');
  const parsedLonSummary = parseCoordinate(longitude, 'lon');

  return (
    <form
      className="card birth-form sidebar-form"
      onSubmit={(e) => {
        e.preventDefault();
        buildAndSubmit(null);
      }}
      noValidate
    >
      <div className="sidebar-form-head">
        <h2>Birth Data</h2>
        <div className="sidebar-head-meta">
          <span className="muted sidebar-caption">DE441 · Sub-arcsecond</span>
          <div className="benchmarks-wrap" ref={benchmarksRef}>
            <button
              type="button"
              className="benchmarks-trigger"
              aria-haspopup="menu"
              aria-expanded={benchmarksOpen}
              onClick={() => setBenchmarksOpen((v) => !v)}
            >
              Benchmarks ▾
            </button>
            {benchmarksOpen && (
              <div className="benchmarks-menu" role="menu" aria-label="Benchmark chart presets">
                {PRESETS.map((p) => (
                  <button
                    key={p.label}
                    type="button"
                    role="menuitem"
                    className="benchmarks-item"
                    onClick={() => applyPreset(p)}
                  >
                    <span>{p.label}</span>
                    <span className="muted mono">{p.date}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Chart Vault (Cloud synced when signed in, browser-local IndexedDB when guest) */}
      <div className="vault-strip" aria-label={account ? 'Cloud saved charts vault' : 'Local saved charts vault'}>
        <div className="vault-head">
          <div className="vault-title-group">
            <span className="vault-title">Saved Charts</span>
            {account ? (
              <span className="vault-cloud-tag">
                Cloud {cloudMaxCharts !== null ? `${savedCharts.length}/${cloudMaxCharts}` : `${savedCharts.length} · ∞`}
              </span>
            ) : (
              <span className="vault-local-tag">Local</span>
            )}
          </div>
          <div className="vault-actions">
            <button
              type="button"
              className="btn-chip vault-action-btn"
              onClick={handleOpenSaveBar}
            >
              + Save
            </button>
            <button
              type="button"
              className="btn-chip vault-action-btn"
              onClick={handleExportVault}
              disabled={savedCharts.length === 0}
              title="Export saved charts as JSON"
            >
              Export
            </button>
            <button
              type="button"
              className="btn-chip vault-action-btn"
              onClick={() => importInputRef.current?.click()}
              title="Import saved charts JSON"
            >
              Import
            </button>
            <input
              ref={importInputRef}
              type="file"
              accept=".json,application/json"
              className="sr-only"
              tabIndex={-1}
              aria-label="Import saved charts JSON file"
              onChange={(e) => {
                const file = e.target.files?.[0] ?? null;
                void handleImportVaultFile(file);
              }}
            />
          </div>
        </div>

        {saveBarOpen && (
          <div className="vault-save-row">
            <input
              type="text"
              className="vault-save-input"
              aria-label="Saved chart name"
              placeholder="Chart name (e.g. My Chart)"
              value={saveName}
              onChange={(e) => setSaveName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  if (!isSavingVault) {
                    void handleSaveCurrentChart();
                  }
                } else if (e.key === 'Escape') {
                  setSaveBarOpen(false);
                }
              }}
              autoFocus
            />
            <button
              type="button"
              className="btn-chip btn-chip-active"
              disabled={isSavingVault}
              onClick={() => void handleSaveCurrentChart()}
            >
              {isSavingVault ? 'Saving…' : 'Save'}
            </button>
            <button
              type="button"
              className="btn-chip"
              onClick={() => setSaveBarOpen(false)}
            >
              Cancel
            </button>
          </div>
        )}

        {savedCharts.length > 0 ? (
          <div className="vault-chips" role="list">
            {savedCharts.map((entry) => (
              <div key={entry.id} className="vault-chip" role="listitem">
                <button
                  type="button"
                  className="vault-chip-load"
                  onClick={() => handleLoadSavedChart(entry)}
                  title={`${entry.cityLabel} · ${entry.date} ${entry.unknownTime ? '(Unknown time)' : entry.time}`}
                >
                  {entry.name}
                </button>
                <button
                  type="button"
                  className="vault-chip-delete"
                  aria-label={`Delete saved chart ${entry.name}`}
                  onClick={() => void handleDeleteSavedChart(entry.id, entry.name)}
                >
                  ×
                </button>
              </div>
            ))}
          </div>
        ) : (
          <p className="vault-empty muted">
            {account ? (
              'Your Cloud Vault is empty. Click + Save to store this chart.'
            ) : (
              <>
                Stored in this browser (IndexedDB).{' '}
                {onOpenAuth && (
                  <button type="button" className="btn-link" onClick={() => onOpenAuth('login')}>
                    Sign in to sync across devices
                  </button>
                )}
              </>
            )}
          </p>
        )}

        {vaultError && (
          <div className="vault-feedback vault-feedback-err" role="alert">
            <span>{vaultError}</span>
            {vaultUpgradePrompt && onOpenAccount && (
              <>
                {' '}
                <button type="button" className="btn-link" onClick={onOpenAccount}>
                  Upgrade to Pro
                </button>
              </>
            )}
          </div>
        )}
        {!vaultError && vaultMessage && (
          <p className="vault-feedback muted" role="status" aria-live="polite">
            {vaultMessage}
          </p>
        )}
      </div>

      <div className="sidebar-fields">
        <div className="field">
          <label htmlFor="birth-date">Birth Date</label>
          <input
            id="birth-date"
            type="date"
            min="1800-01-01"
            max="2399-12-31"
            value={date}
            onChange={(e) => setDate(e.target.value)}
            required
          />
        </div>

        <div className="field">
          <label htmlFor="birth-time">Local Birth Time</label>
          <input
            id="birth-time"
            type="time"
            step="1"
            value={time}
            disabled={unknownTime}
            onChange={(e) => setTime(e.target.value)}
            required={!unknownTime}
          />
          <label className="checkbox-inline" htmlFor="unknown-time-toggle">
            <input
              id="unknown-time-toggle"
              type="checkbox"
              checked={unknownTime}
              onChange={(e) => setUnknownTime(e.target.checked)}
            />
            Unknown birth time (no houses/ASC)
          </label>
        </div>

        <div className="field autocomplete-wrap" ref={autocompleteWrapRef}>
          <label htmlFor="birth-city">Birth Location</label>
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
              id="birth-city"
              ref={cityInputRef}
              type="text"
              role="combobox"
              aria-expanded={dropdownOpen && suggestions.length > 0}
              aria-controls={listboxId}
              aria-autocomplete="list"
              placeholder="Search city, town, or barangay..."
              value={cityQuery}
              onChange={(e) => handleCityInputChange(e.target.value)}
              onKeyDown={(e) => {
                if (!dropdownOpen || suggestions.length === 0) return;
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
                    selectCity(chosen);
                  }
                } else if (e.key === 'Escape') {
                  setDropdownOpen(false);
                }
              }}
            />
            {searchingCities ? (
              <span className="location-input-spinner" aria-hidden="true" />
            ) : cityQuery.trim().length > 0 ? (
              <button
                type="button"
                className="location-input-clear"
                aria-label="Clear birth location"
                onClick={() => {
                  suppressNextSearch.current = true;
                  setCityQuery('');
                  setSuggestions([]);
                  setDropdownOpen(false);
                  setCitySearchNote(null);
                  setActiveSuggestion(-1);
                  cityInputRef.current?.focus();
                }}
              >
                ×
              </button>
            ) : null}

            {dropdownOpen && suggestions.length > 0 && (
              <ul id={listboxId} className="autocomplete-list" role="listbox">
                {suggestions.map((loc, idx) => (
                  <li
                    key={loc.geoname_id}
                    role="option"
                    aria-selected={idx === activeSuggestion}
                    className={idx === activeSuggestion ? 'active' : undefined}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      selectCity(loc);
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
          {searchingCities && <span className="field-hint">Searching locations…</span>}
          {citySearchNote && <span className="field-hint">{citySearchNote}</span>}

          <div className="coord-summary">
            <span className="mono">
              {timezone} ({parsedLatSummary !== null ? parsedLatSummary.toFixed(2) : latitude}°,{' '}
              {parsedLonSummary !== null ? parsedLonSummary.toFixed(2) : longitude}°)
            </span>
            <button
              type="button"
              className="btn-link"
              onClick={() => setManualOverride((v) => !v)}
            >
              {manualOverride ? 'Hide coords' : 'Manual coords'}
            </button>
          </div>
        </div>

        {manualOverride && (
          <div className="manual-box sidebar-manual-box">
            <div className="field">
              <label htmlFor="manual-lat">Latitude</label>
              <input
                id="manual-lat"
                type="text"
                inputMode="decimal"
                placeholder={`e.g. 13.7369 or 13°44'12.7"N`}
                value={latitude}
                onChange={(e) => handleLatitudeChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(latitude)) {
                    const parsed = parseCoordinate(latitude, 'lat');
                    if (parsed !== null) setLatitude(formatDecimalCoord(parsed));
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="manual-lon">Longitude</label>
              <input
                id="manual-lon"
                type="text"
                inputMode="decimal"
                placeholder={`e.g. 124.106 or 124°06'21.6"E`}
                value={longitude}
                onChange={(e) => handleLongitudeChange(e.target.value)}
                onBlur={() => {
                  if (!isPlainDecimal(longitude)) {
                    const parsed = parseCoordinate(longitude, 'lon');
                    if (parsed !== null) setLongitude(formatDecimalCoord(parsed));
                  }
                }}
              />
            </div>
            <div className="field">
              <label htmlFor="manual-tz">IANA Timezone</label>
              <TimezoneSelect id="manual-tz" value={timezone} onChange={setTimezone} />
            </div>
          </div>
        )}

        <div className="sidebar-options-pair">
          <div className="field">
            <label htmlFor="zodiac-mode">Zodiac</label>
            <select
              id="zodiac-mode"
              value={zodiacMode}
              onChange={(e) => setZodiacMode(e.target.value as ZodiacMode)}
            >
              <option value="tropical">Tropical</option>
              <option value="sidereal_lahiri">Sidereal (Lahiri)</option>
            </select>
          </div>

          <div className="field">
            <label htmlFor="house-system">Houses</label>
            <select
              id="house-system"
              value={houseSystem}
              disabled={unknownTime}
              onChange={(e) => setHouseSystem(e.target.value as NatalHouseSystem)}
            >
              <option value="placidus">Placidus</option>
              <option value="whole_sign">Whole Sign</option>
              <option value="equal">Equal</option>
              <option value="koch">Koch</option>
              <option value="porphyry">Porphyry</option>
            </select>
          </div>
        </div>

        {/* Progressive Disclosure: Advanced Settings Collapsible Drawer */}
        <div className="advanced-drawer">
          <button
            type="button"
            className="drawer-toggle"
            aria-expanded={advancedOpen}
            aria-controls={advancedDrawerId}
            onClick={() => setAdvancedOpen((v) => !v)}
          >
            <span className="drawer-toggle-label">
              Advanced Settings
              {customAdvancedCount > 0 && (
                <span className="drawer-badge">{customAdvancedCount}</span>
              )}
            </span>
            <span className="drawer-chevron" aria-hidden="true">
              {advancedOpen ? '▴' : '▾'}
            </span>
          </button>

          {advancedOpen && (
            <div id={advancedDrawerId} className="drawer-body">
              <div className="field">
                <label htmlFor="node-mode">Lunar Node</label>
                <select
                  id="node-mode"
                  value={nodeMode}
                  onChange={(e) => setNodeMode(e.target.value as NodeMode)}
                >
                  <option value="true">True Node</option>
                  <option value="mean">Mean Node</option>
                </select>
              </div>

              <div className="field">
                <label htmlFor="polar-fallback">Arctic Fallback (|lat| ≥ 66.5°)</label>
                <select
                  id="polar-fallback"
                  value={polarFallback}
                  disabled={unknownTime}
                  onChange={(e) => setPolarFallback(e.target.value as PolarHouseFallback)}
                >
                  <option value="porphyry">Porphyry</option>
                  <option value="whole_sign">Whole Sign</option>
                </select>
              </div>

              <label className="checkbox-inline" htmlFor="minor-aspects-toggle">
                <input
                  id="minor-aspects-toggle"
                  type="checkbox"
                  checked={includeMinor}
                  onChange={(e) => setIncludeMinor(e.target.checked)}
                />
                Include minor aspects (30°, 45°, 72°, 135°, 150°)
              </label>
            </div>
          )}
        </div>
      </div>

      <button type="submit" className="btn-gold-solid sidebar-submit-btn" disabled={isLoading}>
        {isLoading ? 'Calculating…' : 'Calculate Natal Chart'}
      </button>

      {validationError && (
        <div className="alert alert-danger" role="alert">
          {validationError}
        </div>
      )}

      {/* Explicit DST Fall-Back Fold Disambiguation Prompt (FR-002) */}
      {ambiguousDetails && (
        <div className="alert alert-warning" role="alert">
          <strong>Ambiguous Local Time (DST Fall-Back Fold):</strong>{' '}
          {ambiguousDetails.local_datetime} occurred twice in {ambiguousDetails.timezone}. Choose
          which occurrence to calculate:
          <div className="disambig-actions">
            <button
              type="button"
              className="btn-secondary"
              onClick={() => buildAndSubmit('earlier')}
            >
              Earlier ({ambiguousDetails.earlier_offset_formatted} · {ambiguousDetails.earlier_utc})
            </button>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => buildAndSubmit('later')}
            >
              Later ({ambiguousDetails.later_offset_formatted} · {ambiguousDetails.later_utc})
            </button>
          </div>
        </div>
      )}

      {/* Explicit DST Spring-Forward Gap Notice (FR-002) */}
      {gapDetails && (
        <div className="alert alert-danger" role="alert">
          <strong>Non-Existent Local Time (DST Spring-Forward Gap):</strong>{' '}
          {gapDetails.local_datetime} was skipped in {gapDetails.timezone} (clocks jumped from{' '}
          {gapDetails.before_offset_formatted} to {gapDetails.after_offset_formatted}). Next valid
          local time is <span className="mono">{gapDetails.next_valid_local}</span>.
        </div>
      )}

      {apiError && !ambiguousDetails && !gapDetails && (
        <div className="alert alert-danger" role="alert">
          <strong>{apiError.code}:</strong> {apiError.message}
        </div>
      )}
    </form>
  );
}
