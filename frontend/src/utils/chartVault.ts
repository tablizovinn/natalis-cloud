// SPDX-License-Identifier: AGPL-3.0-or-later

//! 100% browser-local Chart Vault backed by native IndexedDB (zero server storage).
//! Falls back transparently to an in-memory store when IndexedDB is unavailable.

import type {
  NatalHouseSystem,
  NodeMode,
  PolarHouseFallback,
  ZodiacMode,
} from '../types/chart';
import { parseCoordinate } from './coordinates';

export interface SavedChartEntry {
  id: string;
  name: string;
  cityLabel: string;
  date: string;
  time: string;
  unknownTime: boolean;
  timezone: string;
  latitude: number;
  longitude: number;
  zodiacMode: ZodiacMode;
  houseSystem: NatalHouseSystem;
  polarFallback: PolarHouseFallback;
  nodeMode: NodeMode;
  includeMinor: boolean;
  savedAt: number;
}

export interface VaultExportEnvelope {
  app: 'natalis';
  schema_version: 1;
  exported_at: string;
  charts: readonly SavedChartEntry[];
}

const DB_NAME = 'natalis-vault';
const DB_VERSION = 1;
const STORE_NAME = 'charts';

const VALID_ZODIAC: ReadonlySet<string> = new Set(['tropical', 'sidereal_lahiri']);
const VALID_HOUSES: ReadonlySet<string> = new Set([
  'placidus',
  'whole_sign',
  'equal',
  'koch',
  'porphyry',
]);
const VALID_POLAR: ReadonlySet<string> = new Set(['porphyry', 'whole_sign']);
const VALID_NODE: ReadonlySet<string> = new Set(['true', 'mean']);
const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const TIME_RE = /^\d{2}:\d{2}(:\d{2})?$/;

const memoryFallback = new Map<string, SavedChartEntry>();

function hasIndexedDb(): boolean {
  return typeof indexedDB !== 'undefined' && indexedDB !== null;
}

function generateId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `chart-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

function openVaultDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME, { keyPath: 'id' });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('Failed to open IndexedDB chart vault.'));
  });
}

function sortNewestFirst(entries: SavedChartEntry[]): SavedChartEntry[] {
  return [...entries].sort((a, b) => b.savedAt - a.savedAt);
}

/**
 * List all locally saved charts sorted newest-first.
 */
export async function listSavedCharts(): Promise<SavedChartEntry[]> {
  if (!hasIndexedDb()) {
    return sortNewestFirst(Array.from(memoryFallback.values()));
  }

  let db: IDBDatabase | null = null;
  try {
    db = await openVaultDb();
    return await new Promise<SavedChartEntry[]>((resolve, reject) => {
      const tx = db!.transaction(STORE_NAME, 'readonly');
      const store = tx.objectStore(STORE_NAME);
      const req = store.getAll();
      req.onsuccess = () => {
        const rows = Array.isArray(req.result) ? (req.result as SavedChartEntry[]) : [];
        resolve(sortNewestFirst(rows));
      };
      req.onerror = () => reject(req.error ?? new Error('Failed to read saved charts.'));
    });
  } catch {
    return sortNewestFirst(Array.from(memoryFallback.values()));
  } finally {
    db?.close();
  }
}

/**
 * Save or update a chart entry in the browser-local IndexedDB vault.
 */
export async function saveChartEntry(
  input: Omit<SavedChartEntry, 'id' | 'savedAt'> & { id?: string; savedAt?: number },
): Promise<SavedChartEntry> {
  const entry: SavedChartEntry = {
    id: input.id?.trim() || generateId(),
    name: input.name.trim(),
    cityLabel: input.cityLabel.trim(),
    date: input.date,
    time: input.time,
    unknownTime: input.unknownTime,
    timezone: input.timezone.trim(),
    latitude: input.latitude,
    longitude: input.longitude,
    zodiacMode: input.zodiacMode,
    houseSystem: input.houseSystem,
    polarFallback: input.polarFallback,
    nodeMode: input.nodeMode,
    includeMinor: input.includeMinor,
    savedAt: typeof input.savedAt === 'number' && Number.isFinite(input.savedAt)
      ? input.savedAt
      : Date.now(),
  };

  if (!hasIndexedDb()) {
    memoryFallback.set(entry.id, entry);
    return entry;
  }

  let db: IDBDatabase | null = null;
  try {
    db = await openVaultDb();
    await new Promise<void>((resolve, reject) => {
      const tx = db!.transaction(STORE_NAME, 'readwrite');
      tx.objectStore(STORE_NAME).put(entry);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error ?? new Error('Failed to save chart to vault.'));
    });
    return entry;
  } catch {
    memoryFallback.set(entry.id, entry);
    return entry;
  } finally {
    db?.close();
  }
}

/**
 * Delete a saved chart by ID from the browser-local vault.
 */
export async function deleteSavedChart(id: string): Promise<void> {
  if (!hasIndexedDb()) {
    memoryFallback.delete(id);
    return;
  }

  let db: IDBDatabase | null = null;
  try {
    db = await openVaultDb();
    await new Promise<void>((resolve, reject) => {
      const tx = db!.transaction(STORE_NAME, 'readwrite');
      tx.objectStore(STORE_NAME).delete(id);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error ?? new Error('Failed to delete saved chart.'));
    });
  } catch {
    memoryFallback.delete(id);
  } finally {
    db?.close();
  }
}

/**
 * Clear the in-memory fallback (primarily for deterministic unit testing).
 */
export async function clearSavedCharts(): Promise<void> {
  memoryFallback.clear();
  if (!hasIndexedDb()) return;

  let db: IDBDatabase | null = null;
  try {
    db = await openVaultDb();
    await new Promise<void>((resolve, reject) => {
      const tx = db!.transaction(STORE_NAME, 'readwrite');
      tx.objectStore(STORE_NAME).clear();
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error ?? new Error('Failed to clear vault.'));
    });
  } catch {
    // Ignore fallback clear errors.
  } finally {
    db?.close();
  }
}

/**
 * Serialize saved charts into a portable client-side JSON backup.
 */
export function exportSavedChartsJson(entries: readonly SavedChartEntry[]): string {
  const envelope: VaultExportEnvelope = {
    app: 'natalis',
    schema_version: 1,
    exported_at: new Date().toISOString(),
    charts: entries,
  };
  return JSON.stringify(envelope, null, 2);
}

function parseEntryCandidate(raw: unknown, idx: number): SavedChartEntry {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
    throw new Error(`Chart entry #${idx + 1} must be an object.`);
  }
  const obj = raw as Record<string, unknown>;
  const name = typeof obj.name === 'string' ? obj.name.trim() : '';
  if (!name) {
    throw new Error(`Chart entry #${idx + 1} is missing a valid name.`);
  }

  const date = typeof obj.date === 'string' ? obj.date.trim() : '';
  if (!DATE_RE.test(date)) {
    throw new Error(`Chart "${name}" has an invalid date (expected YYYY-MM-DD).`);
  }

  const rawTime = typeof obj.time === 'string' ? obj.time.trim() : '12:00:00';
  const time = TIME_RE.test(rawTime)
    ? rawTime.length === 5
      ? `${rawTime}:00`
      : rawTime
    : '12:00:00';

  const timezone = typeof obj.timezone === 'string' ? obj.timezone.trim() : '';
  if (!timezone) {
    throw new Error(`Chart "${name}" is missing an IANA timezone.`);
  }

  const rawLat = obj.latitude;
  const rawLon = obj.longitude;
  const latitude =
    typeof rawLat === 'number' && Number.isFinite(rawLat) && rawLat >= -90 && rawLat <= 90
      ? rawLat
      : typeof rawLat === 'string'
        ? parseCoordinate(rawLat, 'lat')
        : null;
  const longitude =
    typeof rawLon === 'number' && Number.isFinite(rawLon) && rawLon >= -180 && rawLon <= 180
      ? rawLon
      : typeof rawLon === 'string'
        ? parseCoordinate(rawLon, 'lon')
        : null;

  if (latitude === null || longitude === null) {
    throw new Error(`Chart "${name}" has invalid latitude/longitude coordinates.`);
  }

  const zodiacMode: ZodiacMode =
    typeof obj.zodiacMode === 'string' && VALID_ZODIAC.has(obj.zodiacMode)
      ? (obj.zodiacMode as ZodiacMode)
      : 'tropical';
  const houseSystem: NatalHouseSystem =
    typeof obj.houseSystem === 'string' && VALID_HOUSES.has(obj.houseSystem)
      ? (obj.houseSystem as NatalHouseSystem)
      : 'placidus';
  const polarFallback: PolarHouseFallback =
    typeof obj.polarFallback === 'string' && VALID_POLAR.has(obj.polarFallback)
      ? (obj.polarFallback as PolarHouseFallback)
      : 'porphyry';
  const nodeMode: NodeMode =
    typeof obj.nodeMode === 'string' && VALID_NODE.has(obj.nodeMode)
      ? (obj.nodeMode as NodeMode)
      : 'true';

  return {
    id: typeof obj.id === 'string' && obj.id.trim() ? obj.id.trim() : generateId(),
    name,
    cityLabel: typeof obj.cityLabel === 'string' ? obj.cityLabel.trim() : timezone,
    date,
    time,
    unknownTime: Boolean(obj.unknownTime),
    timezone,
    latitude,
    longitude,
    zodiacMode,
    houseSystem,
    polarFallback,
    nodeMode,
    includeMinor: Boolean(obj.includeMinor),
    savedAt:
      typeof obj.savedAt === 'number' && Number.isFinite(obj.savedAt)
        ? obj.savedAt
        : Date.now() + idx,
  };
}

/**
 * Validate and import a JSON vault backup (either Natalis envelope or raw array)
 * into IndexedDB and return the updated list.
 */
export async function importSavedChartsJson(
  jsonText: string,
): Promise<{ imported: number; entries: SavedChartEntry[] }> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    throw new Error('Invalid JSON file. Expected a Natalis chart vault export.');
  }

  let candidates: unknown[];
  if (Array.isArray(parsed)) {
    candidates = parsed;
  } else if (
    typeof parsed === 'object' &&
    parsed !== null &&
    Array.isArray((parsed as Record<string, unknown>).charts)
  ) {
    candidates = (parsed as Record<string, unknown>).charts as unknown[];
  } else {
    throw new Error('Invalid vault format: expected a JSON array or { charts: [...] }.');
  }

  const validated = candidates.map((item, idx) => parseEntryCandidate(item, idx));
  for (const entry of validated) {
    await saveChartEntry(entry);
  }
  const entries = await listSavedCharts();
  return { imported: validated.length, entries };
}
