// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pure polar geometry, glyph catalogs, and circular stellium collision solver for the SVG natal wheel (FR-007).

import type { AspectNature, AspectType, ChartPoint, ZodiacSign } from '../types/chart';

export interface Point2D {
  x: number;
  y: number;
}

export interface GlyphInput {
  point: ChartPoint;
  longitude: number;
}

export interface ResolvedGlyphAngle {
  point: ChartPoint;
  /** Exact astronomical ecliptic longitude in [0, 360) for the degree tick mark. */
  exactLongitude: number;
  /** Collision-avoided display longitude in [0, 360) for legible glyph placement. */
  displayLongitude: number;
  /** True when the glyph was offset enough to warrant a subtle leader line to its exact tick. */
  shifted: boolean;
}

export const ZODIAC_SIGNS: ReadonlyArray<{
  sign: ZodiacSign;
  label: string;
  short: string;
  glyph: string;
  element: 'fire' | 'earth' | 'air' | 'water';
}> = [
  { sign: 'aries', label: 'Aries', short: 'Ari', glyph: '♈\uFE0E', element: 'fire' },
  { sign: 'taurus', label: 'Taurus', short: 'Tau', glyph: '♉\uFE0E', element: 'earth' },
  { sign: 'gemini', label: 'Gemini', short: 'Gem', glyph: '♊\uFE0E', element: 'air' },
  { sign: 'cancer', label: 'Cancer', short: 'Can', glyph: '♋\uFE0E', element: 'water' },
  { sign: 'leo', label: 'Leo', short: 'Leo', glyph: '♌\uFE0E', element: 'fire' },
  { sign: 'virgo', label: 'Virgo', short: 'Vir', glyph: '♍\uFE0E', element: 'earth' },
  { sign: 'libra', label: 'Libra', short: 'Lib', glyph: '♎\uFE0E', element: 'air' },
  { sign: 'scorpio', label: 'Scorpio', short: 'Sco', glyph: '♏\uFE0E', element: 'water' },
  { sign: 'sagittarius', label: 'Sagittarius', short: 'Sag', glyph: '♐\uFE0E', element: 'fire' },
  { sign: 'capricorn', label: 'Capricorn', short: 'Cap', glyph: '♑\uFE0E', element: 'earth' },
  { sign: 'aquarius', label: 'Aquarius', short: 'Aqu', glyph: '♒\uFE0E', element: 'air' },
  { sign: 'pisces', label: 'Pisces', short: 'Pis', glyph: '♓\uFE0E', element: 'water' },
];

export const POINT_GLYPHS: Record<ChartPoint, string> = {
  sun: '☉',
  moon: '☽',
  mercury: '☿',
  venus: '♀',
  mars: '♂',
  jupiter: '♃',
  saturn: '♄',
  uranus: '♅',
  neptune: '♆',
  pluto: '♇',
  north_node: '☊',
  chiron: '⚷',
  part_of_fortune: '⊗',
  ascendant: 'AC',
  midheaven: 'MC',
};

export const ASPECT_GLYPHS: Record<AspectType, string> = {
  conjunction: '☌',
  sextile: '⚹',
  square: '□',
  trine: '△',
  opposition: '☍',
  semi_sextile: '⚺',
  semi_square: '∠',
  quintile: 'Q',
  sesquiquadrate: '⚼',
  quincunx: '⚻',
};

export const ELEMENT_COLORS: Record<'fire' | 'earth' | 'air' | 'water', string> = {
  fire: '#f07167',
  earth: '#8ac926',
  air: '#56cfe1',
  water: '#729bff',
};

export const ASPECT_COLORS: Record<AspectNature, string> = {
  major_neutral: '#f5cb5c',
  harmonious: '#38d39f',
  challenging: '#ff5d73',
  adjustment: '#b388ff',
};

/** Normalize any angle in degrees into [0, 360). */
export function normalizeDeg(deg: number): number {
  const r = ((deg % 360) + 360) % 360;
  return r >= 360 || Math.abs(r) < 1e-12 ? 0 : r;
}

/** Shortest unsigned angular separation in [0, 180]. */
export function angularDistance(a: number, b: number): number {
  const d = Math.abs(normalizeDeg(a) - normalizeDeg(b));
  return d > 180 ? 360 - d : d;
}

/**
 * Project an ecliptic longitude onto SVG `(x, y)` coordinates.
 *
 * `originLon` sits at the 9 o'clock horizon (Ascendant when birth time is known, or `0° Aries`
 * when unknown). Increasing ecliptic longitude runs counter-clockwise (Houses 1..6 below the
 * horizon, Houses 7..12 above the horizon).
 */
export function eclipticToSvg(
  longitude: number,
  originLon: number,
  cx: number,
  cy: number,
  radius: number,
): Point2D {
  const rad = ((longitude - originLon) * Math.PI) / 180;
  return {
    x: cx - radius * Math.cos(rad),
    y: cy + radius * Math.sin(rad),
  };
}

/**
 * Build an SVG annular sector path from `startLon` to `endLon` (counter-clockwise).
 */
export function describeZodiacWedge(
  startLon: number,
  endLon: number,
  originLon: number,
  cx: number,
  cy: number,
  innerRadius: number,
  outerRadius: number,
): string {
  const p1 = eclipticToSvg(startLon, originLon, cx, cy, outerRadius);
  const p2 = eclipticToSvg(endLon, originLon, cx, cy, outerRadius);
  const p3 = eclipticToSvg(endLon, originLon, cx, cy, innerRadius);
  const p4 = eclipticToSvg(startLon, originLon, cx, cy, innerRadius);

  // In SVG screen coords (+y down), our counter-clockwise zodiac motion goes in sweep-flag 0.
  return [
    `M ${p1.x.toFixed(2)} ${p1.y.toFixed(2)}`,
    `A ${outerRadius} ${outerRadius} 0 0 0 ${p2.x.toFixed(2)} ${p2.y.toFixed(2)}`,
    `L ${p3.x.toFixed(2)} ${p3.y.toFixed(2)}`,
    `A ${innerRadius} ${innerRadius} 0 0 1 ${p4.x.toFixed(2)} ${p4.y.toFixed(2)}`,
    'Z',
  ].join(' ');
}

/**
 * Circular stellium collision-avoidance solver (FR-007) using unwrapped Pool-Adjacent-Violators
 * cluster centering.
 *
 * 1. Splits the circle at the largest empty gap and unwraps longitudes monotonically onto a
 *    1D real line (eliminating 360° -> 0° wraparound inversion bugs).
 * 2. Merges any adjacent clusters whose edge spacing falls below `minSeparationDeg`, centering
 *    each merged cluster on the mean of its members' exact longitudes with exact `minSeparationDeg`
 *    spacing.
 * 3. Guarantees zero pairwise overlap across all `n` glyphs (including 7-planet stelliums and
 *    clusters straddling 0° Aries) while preserving ecliptic order and exact inner tick marks.
 */
export function resolveGlyphAngles(
  items: readonly GlyphInput[],
  minSeparationDeg = 8.5,
): ResolvedGlyphAngle[] {
  const n = items.length;
  if (n === 0) return [];
  if (n === 1) {
    const only = items[0]!;
    const norm = normalizeDeg(only.longitude);
    return [
      {
        point: only.point,
        exactLongitude: norm,
        displayLongitude: norm,
        shifted: false,
      },
    ];
  }

  const sep = Math.min(minSeparationDeg, 355 / n);

  const sorted = items
    .map((it) => ({ point: it.point, exactLongitude: normalizeDeg(it.longitude) }))
    .sort((a, b) => a.exactLongitude - b.exactLongitude);

  // Split at the largest circular gap so any cross-0° Aries stellium stays contiguous.
  let maxGap = -1;
  let startIdx = 0;
  for (let i = 0; i < n; i += 1) {
    const cur = sorted[i]!.exactLongitude;
    const next = sorted[(i + 1) % n]!.exactLongitude;
    const gap = normalizeDeg(next - cur);
    if (gap > maxGap) {
      maxGap = gap;
      startIdx = (i + 1) % n;
    }
  }

  const rotated = [...sorted.slice(startIdx), ...sorted.slice(0, startIdx)];
  const base = rotated[0]!.exactLongitude;
  const unwrapped = rotated.map((it) => base + normalizeDeg(it.exactLongitude - base));

  interface Cluster {
    startIdx: number;
    count: number;
    sumExact: number;
  }

  const clusterStart = (c: Cluster) => c.sumExact / c.count - ((c.count - 1) * sep) / 2;
  const clusterEnd = (c: Cluster) => c.sumExact / c.count + ((c.count - 1) * sep) / 2;

  const stack: Cluster[] = [];
  for (let i = 0; i < n; i += 1) {
    stack.push({ startIdx: i, count: 1, sumExact: unwrapped[i]! });
    while (stack.length >= 2) {
      const right = stack[stack.length - 1]!;
      const left = stack[stack.length - 2]!;
      if (clusterStart(right) - clusterEnd(left) < sep - 1e-6) {
        stack.pop();
        left.count += right.count;
        left.sumExact += right.sumExact;
      } else {
        break;
      }
    }
  }

  // Final wrap-edge guard: if expansion pushed the last glyph within `sep` of the first glyph
  // around the 360° seam, compress symmetrically into the available 360° arc.
  const placed = new Array<number>(n);
  for (const c of stack) {
    const start = clusterStart(c);
    for (let k = 0; k < c.count; k += 1) {
      placed[c.startIdx + k] = start + k * sep;
    }
  }

  const totalSpan = placed[n - 1]! - placed[0]!;
  if (totalSpan > 360 - sep) {
    const center = (placed[0]! + placed[n - 1]!) / 2;
    const targetSpan = 360 - sep;
    const scale = targetSpan / totalSpan;
    for (let i = 0; i < n; i += 1) {
      placed[i] = center + (placed[i]! - center) * scale;
    }
  }

  return rotated.map((item, idx) => {
    const disp = normalizeDeg(placed[idx]!);
    return {
      point: item.point,
      exactLongitude: item.exactLongitude,
      displayLongitude: disp,
      shifted: angularDistance(item.exactLongitude, disp) > 0.45,
    };
  });
}
