// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pure coordinate parsing utilities supporting decimal degrees, DM/DMS strings,
//! and pasted Google Maps coordinate pairs.

export type CoordinateAxis = 'lat' | 'lon';

export interface CoordinatePair {
  latitude: number;
  longitude: number;
}

const PLAIN_DECIMAL_RE = /^[+-]?\d+(?:\.\d+)?$/;
const LEADING_SIGN_RE = /^[+-]/;

const HEMISPHERE_RE = /^([NSEW])\b|\b([NSEW])$/i;
// Separate trailing hemisphere attached directly to a digit/symbol, e.g. `13°44'12.7"N` or `74.006W`.
const ATTACHED_TRAILING_HEMI_RE = /^(.+?)([NSEW])$/i;
const ATTACHED_LEADING_HEMI_RE = /^([NSEW])([\s\d+-].*)$/i;

function normalizeCoordString(raw: string): string {
  return raw
    .trim()
    .replace(/[\u2212\u2013\u2014]/g, '-')
    .replace(/[\u00B0\u00BA\u02DA]/g, '°')
    .replace(/[\u2033\u201D\u201C]|''/g, '"')
    .replace(/[\u2032\u2019`\u00B4]/g, "'");
}

function isHemisphereValidForAxis(hemi: string, axis: CoordinateAxis): boolean {
  const upper = hemi.toUpperCase();
  if (axis === 'lat') return upper === 'N' || upper === 'S';
  return upper === 'E' || upper === 'W';
}

function hemisphereSign(hemi: string): 1 | -1 {
  const upper = hemi.toUpperCase();
  return upper === 'S' || upper === 'W' ? -1 : 1;
}

function axisLimit(axis: CoordinateAxis): number {
  return axis === 'lat' ? 90 : 180;
}

function extractHemisphere(input: string): { core: string; hemi: string | null } | null {
  const trimmed = input.trim();
  if (!trimmed) return null;

  const lead = ATTACHED_LEADING_HEMI_RE.exec(trimmed);
  const trail = ATTACHED_TRAILING_HEMI_RE.exec(trimmed);

  // Reject if both leading and trailing hemisphere markers are present.
  const hasLead = Boolean(lead);
  const hasTrail = Boolean(trail);
  if (hasLead && hasTrail) return null;

  if (lead) {
    const hemi = lead[1]!;
    const core = lead[2]!.trim();
    if (!core) return null;
    return { core, hemi: hemi.toUpperCase() };
  }
  if (trail) {
    const core = trail[1]!.trim();
    const hemi = trail[2]!;
    // Ensure a trailing hemisphere isn't actually the last letter of a word (e.g. "London"),
    // while still allowing unit suffixes separated by whitespace (e.g. `13d 44m 12.7s N`).
    const charBeforeHemi = trimmed.slice(0, -1);
    if (!core || (!/\s$/.test(charBeforeHemi) && /[a-zA-Z]$/.test(charBeforeHemi))) {
      return { core: trimmed, hemi: null };
    }
    return { core, hemi: hemi.toUpperCase() };
  }
  return { core: trimmed, hemi: null };
}

/**
 * Returns true if `input` is a simple decimal number (e.g. `13.736861` or `-0.1278`).
 */
export function isPlainDecimal(input: string): boolean {
  return PLAIN_DECIMAL_RE.test(input.trim());
}

/**
 * Format a numeric coordinate to up to 6 decimal places, stripping trailing zeros
 * and normalizing `-0` to `"0"`.
 */
export function formatDecimalCoord(value: number): string {
  if (!Number.isFinite(value)) return '';
  const rounded = Object.is(value, -0) ? 0 : Number(value.toFixed(6));
  const normalized = Object.is(rounded, -0) ? 0 : rounded;
  return normalized.toFixed(6).replace(/\.?0+$/, '');
}

/**
 * Parse a single latitude or longitude string in decimal degrees, DM, or DMS format.
 * Returns `null` if invalid, wrong-axis hemisphere, minutes/seconds >= 60, or out of range.
 */
export function parseCoordinate(input: string, axis: CoordinateAxis): number | null {
  const normalized = normalizeCoordString(input);
  if (!normalized) return null;

  const extracted = extractHemisphere(normalized);
  if (!extracted) return null;

  const { core, hemi } = extracted;
  let sign: 1 | -1 = 1;

  if (hemi !== null) {
    if (!isHemisphereValidForAxis(hemi, axis)) return null;
    if (LEADING_SIGN_RE.test(core)) return null;
    sign = hemisphereSign(hemi);
  }

  let body = core;
  if (body.startsWith('+')) {
    body = body.slice(1).trim();
  } else if (body.startsWith('-')) {
    sign = -1;
    body = body.slice(1).trim();
  }
  if (!body) return null;

  let magnitude: number | null = null;

  // 1. Decimal degrees (optional trailing `°` or `d`).
  const decMatch = /^(\d+(?:\.\d+)?)\s*(?:°|d)?$/i.exec(body);
  if (decMatch) {
    magnitude = Number(decMatch[1]!);
  }

  // 2. Degrees + Minutes (DM, optional decimal minutes).
  if (magnitude === null) {
    const dmMatch = /^(\d+)\s*(?:°|d|\s)\s*(\d+(?:\.\d+)?)\s*(?:'|m)?$/i.exec(body);
    if (dmMatch) {
      const deg = Number(dmMatch[1]!);
      const min = Number(dmMatch[2]!);
      if (min >= 60) return null;
      magnitude = deg + min / 60;
    }
  }

  // 3. Degrees + Minutes + Seconds (DMS, optional decimal seconds).
  if (magnitude === null) {
    const dmsMatch =
      /^(\d+)\s*(?:°|d|\s)\s*(\d+)\s*(?:'|m|\s)\s*(\d+(?:\.\d+)?)\s*(?:"|s)?$/i.exec(body);
    if (dmsMatch) {
      const deg = Number(dmsMatch[1]!);
      const min = Number(dmsMatch[2]!);
      const sec = Number(dmsMatch[3]!);
      if (min >= 60 || sec >= 60) return null;
      magnitude = deg + min / 60 + sec / 3600;
    }
  }

  if (magnitude === null || !Number.isFinite(magnitude)) return null;
  const result = sign * magnitude;
  const limit = axisLimit(axis);
  if (result < -limit || result > limit) return null;
  return Object.is(result, -0) ? 0 : result;
}

function resolveAxisPair(firstRaw: string, secondRaw: string): CoordinatePair | null {
  const firstHemiMatch = HEMISPHERE_RE.exec(firstRaw.trim()) ?? ATTACHED_TRAILING_HEMI_RE.exec(firstRaw.trim());
  const secondHemiMatch = HEMISPHERE_RE.exec(secondRaw.trim()) ?? ATTACHED_TRAILING_HEMI_RE.exec(secondRaw.trim());

  const firstHemi = firstHemiMatch ? (firstHemiMatch[1] ?? firstHemiMatch[2] ?? '').toUpperCase() : '';
  const secondHemi = secondHemiMatch ? (secondHemiMatch[1] ?? secondHemiMatch[2] ?? '').toUpperCase() : '';

  const firstIsLon = firstHemi === 'E' || firstHemi === 'W';
  const secondIsLat = secondHemi === 'N' || secondHemi === 'S';

  if (firstIsLon && secondIsLat) {
    const longitude = parseCoordinate(firstRaw, 'lon');
    const latitude = parseCoordinate(secondRaw, 'lat');
    if (latitude !== null && longitude !== null) {
      return { latitude, longitude };
    }
    return null;
  }

  const latitude = parseCoordinate(firstRaw, 'lat');
  const longitude = parseCoordinate(secondRaw, 'lon');
  if (latitude !== null && longitude !== null) {
    return { latitude, longitude };
  }
  return null;
}

/**
 * Parse a full pasted coordinate pair such as:
 * - `13°44'12.7"N 124°06'21.6"E`
 * - `13°44'12.7"N, 124°06'21.6"E`
 * - `N 13°44'12.7" E 124°06'21.6"`
 * - `13.736861, 124.106`
 * - `13.736861 124.106`
 * - `124°06'21.6"E 13°44'12.7"N`
 */
export function parseCoordinatePair(input: string): CoordinatePair | null {
  const normalized = normalizeCoordString(input);
  if (!normalized) return null;

  // 1. Comma or semicolon separated pair.
  const delimitedParts = normalized.split(/[,;]+/).map((p) => p.trim()).filter(Boolean);
  if (delimitedParts.length === 2) {
    return resolveAxisPair(delimitedParts[0]!, delimitedParts[1]!);
  }

  // 2. Whitespace-separated plain decimal pair (strictly two signed decimals).
  const plainPairMatch = /^([+-]?\d+(?:\.\d+)?)\s+([+-]?\d+(?:\.\d+)?)$/.exec(normalized);
  if (plainPairMatch) {
    return resolveAxisPair(plainPairMatch[1]!, plainPairMatch[2]!);
  }

  // 3. Whitespace-separated pair with trailing hemispheres (e.g. `13°44'12.7"N 124°06'21.6"E`).
  const trailingHemiPair = /^(.+?[NSEW])\s+(.+?[NSEW])$/i.exec(normalized);
  if (trailingHemiPair) {
    return resolveAxisPair(trailingHemiPair[1]!, trailingHemiPair[2]!);
  }

  // 4. Whitespace-separated pair with leading hemispheres (e.g. `N 13°44'12.7" E 124°06'21.6"`).
  const leadingHemiPair = /^([NSEW]\s*[^NSEW]+?)\s+([NSEW]\s*[^NSEW]+)$/i.exec(normalized);
  if (leadingHemiPair) {
    return resolveAxisPair(leadingHemiPair[1]!, leadingHemiPair[2]!);
  }

  return null;
}
