// SPDX-License-Identifier: AGPL-3.0-or-later

//! Region-grouped IANA timezone catalog with cached UTC offset labels.

export interface TimezoneOption {
  value: string;
  label: string;
}

export interface TimezoneGroup {
  region: string;
  options: TimezoneOption[];
}

const REGION_ORDER: readonly string[] = [
  'Common / UTC',
  'Africa',
  'America',
  'Antarctica',
  'Arctic',
  'Asia',
  'Atlantic',
  'Australia',
  'Europe',
  'Indian',
  'Pacific',
  'Other',
];

const FALLBACK_TIMEZONES: readonly string[] = [
  'UTC',
  'Africa/Cairo',
  'Africa/Johannesburg',
  'Africa/Lagos',
  'Africa/Nairobi',
  'America/Anchorage',
  'America/Argentina/Buenos_Aires',
  'America/Bogota',
  'America/Chicago',
  'America/Denver',
  'America/Honolulu',
  'America/Lima',
  'America/Los_Angeles',
  'America/Mexico_City',
  'America/New_York',
  'America/Phoenix',
  'America/Santiago',
  'America/Sao_Paulo',
  'America/Toronto',
  'America/Vancouver',
  'Asia/Bangkok',
  'Asia/Dubai',
  'Asia/Ho_Chi_Minh',
  'Asia/Hong_Kong',
  'Asia/Jakarta',
  'Asia/Jerusalem',
  'Asia/Karachi',
  'Asia/Kolkata',
  'Asia/Kuala_Lumpur',
  'Asia/Manila',
  'Asia/Riyadh',
  'Asia/Seoul',
  'Asia/Shanghai',
  'Asia/Singapore',
  'Asia/Taipei',
  'Asia/Tokyo',
  'Atlantic/Azores',
  'Atlantic/Reykjavik',
  'Australia/Adelaide',
  'Australia/Brisbane',
  'Australia/Melbourne',
  'Australia/Perth',
  'Australia/Sydney',
  'Europe/Amsterdam',
  'Europe/Athens',
  'Europe/Berlin',
  'Europe/Dublin',
  'Europe/Helsinki',
  'Europe/Istanbul',
  'Europe/Lisbon',
  'Europe/London',
  'Europe/Madrid',
  'Europe/Moscow',
  'Europe/Oslo',
  'Europe/Paris',
  'Europe/Prague',
  'Europe/Rome',
  'Europe/Stockholm',
  'Europe/Vienna',
  'Europe/Warsaw',
  'Europe/Zurich',
  'Pacific/Auckland',
  'Pacific/Fiji',
  'Pacific/Guam',
  'Pacific/Honolulu',
];

function getRawTimezones(): string[] {
  const intlAny = Intl as unknown as {
    supportedValuesOf?: (key: string) => string[];
  };
  let zones: string[];
  try {
    const supported = intlAny.supportedValuesOf?.('timeZone');
    zones =
      Array.isArray(supported) && supported.length > 0
        ? [...supported]
        : [...FALLBACK_TIMEZONES];
  } catch {
    zones = [...FALLBACK_TIMEZONES];
  }
  if (!zones.includes('UTC')) {
    zones.unshift('UTC');
  }
  return Array.from(new Set(zones));
}

function formatUtcOffset(tz: string, refDate: Date): string {
  try {
    const parts = new Intl.DateTimeFormat('en-US', {
      timeZone: tz,
      timeZoneName: 'shortOffset',
    }).formatToParts(refDate);
    const raw = parts.find((p) => p.type === 'timeZoneName')?.value ?? 'GMT';
    if (raw === 'GMT' || raw === 'UTC') {
      return 'UTC+00:00';
    }
    const match = /^GMT([+-])(\d{1,2})(?::(\d{2}))?$/.exec(raw);
    if (match) {
      const sign = match[1]!;
      const hours = match[2]!.padStart(2, '0');
      const mins = (match[3] ?? '00').padStart(2, '0');
      return `UTC${sign}${hours}:${mins}`;
    }
    return raw.replace(/^GMT/, 'UTC');
  } catch {
    return 'UTC';
  }
}

function regionForZone(tz: string): string {
  if (tz === 'UTC' || tz === 'Etc/UTC') return 'Common / UTC';
  const slashIdx = tz.indexOf('/');
  if (slashIdx === -1) return 'Other';
  const prefix = tz.slice(0, slashIdx);
  if (REGION_ORDER.includes(prefix)) return prefix;
  return 'Other';
}

let cachedGroups: TimezoneGroup[] | null = null;
let cachedValueSet: Set<string> | null = null;

export function getTimezoneGroups(): readonly TimezoneGroup[] {
  if (cachedGroups) return cachedGroups;

  const refDate = new Date();
  const byRegion = new Map<string, TimezoneOption[]>();
  const valueSet = new Set<string>();

  for (const tz of getRawTimezones()) {
    valueSet.add(tz);
    const region = regionForZone(tz);
    const offset = formatUtcOffset(tz, refDate);
    const list = byRegion.get(region) ?? [];
    list.push({ value: tz, label: `${tz} (${offset})` });
    byRegion.set(region, list);
  }

  const groups: TimezoneGroup[] = [];
  for (const region of REGION_ORDER) {
    const options = byRegion.get(region);
    if (!options || options.length === 0) continue;
    options.sort((a, b) => a.value.localeCompare(b.value));
    groups.push({ region, options });
  }

  cachedGroups = groups;
  cachedValueSet = valueSet;
  return cachedGroups;
}

export function isKnownTimezone(tz: string): boolean {
  if (!cachedValueSet) {
    getTimezoneGroups();
  }
  return cachedValueSet ? cachedValueSet.has(tz) : false;
}
