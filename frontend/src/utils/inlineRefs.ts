// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pure XSS-safe tokenizer turning astrological planet/aspect references inside streamed
//! AI prose into interactive Mini-Wheel highlight & Q&A Focus Pill triggers.

import type {
  AskFocusContext,
  ChartAspect,
  ChartPoint,
  NatalChart,
  WheelHighlight,
} from '../types/chart';
import { ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';

export type InlineSegment =
  | { kind: 'text'; value: string }
  | {
      kind: 'ref';
      display: string;
      highlight: WheelHighlight;
      focusContext: AskFocusContext;
    };

const GLYPH_TO_POINT: Readonly<Record<string, ChartPoint>> = {
  '☉': 'sun',
  '☽': 'moon',
  '☿': 'mercury',
  '♀': 'venus',
  '♂': 'mars',
  '♃': 'jupiter',
  '♄': 'saturn',
  '♅': 'uranus',
  '♆': 'neptune',
  '♇': 'pluto',
  '☊': 'north_node',
  '⚷': 'chiron',
  '⊗': 'part_of_fortune',
};

const NAME_TO_POINT: Readonly<Record<string, ChartPoint>> = {
  sun: 'sun',
  moon: 'moon',
  mercury: 'mercury',
  venus: 'venus',
  mars: 'mars',
  jupiter: 'jupiter',
  saturn: 'saturn',
  uranus: 'uranus',
  neptune: 'neptune',
  pluto: 'pluto',
  'north node': 'north_node',
  chiron: 'chiron',
  'part of fortune': 'part_of_fortune',
  ascendant: 'ascendant',
  asc: 'ascendant',
  midheaven: 'midheaven',
  mc: 'midheaven',
};

const GLYPH_TO_ASPECT: Readonly<Record<string, string>> = {
  '☌': 'conjunction',
  '⚹': 'sextile',
  '□': 'square',
  '△': 'trine',
  '☍': 'opposition',
  '⚺': 'semi_sextile',
  '∠': 'semi_square',
  '⚼': 'sesquiquadrate',
  '⚻': 'quincunx',
};

const ANGLE_POINTS: ReadonlySet<ChartPoint> = new Set([
  'ascendant',
  'midheaven',
  'part_of_fortune',
]);

function pretty(s: string): string {
  return s
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

const COMBINED_RE =
  /([☉☽☿♀♂♃♄♅♆♇☊⚷⊗])\s*([☌⚹□△☍⚺∠⚼⚻])\s*([☉☽☿♀♂♃♄♅♆♇☊⚷⊗])(?:\s*\(\s*\d+(?:\.\d+)?°\s*\))?|\b(Sun|Moon|Mercury|Venus|Mars|Jupiter|Saturn|Uranus|Neptune|Pluto|North Node|Chiron|Ascendant|Midheaven)\s+(conjunction|conjunct|sextile|square|trine|opposition|opposite|quincunx|semi-square|sesquiquadrate)\s+(Sun|Moon|Mercury|Venus|Mars|Jupiter|Saturn|Uranus|Neptune|Pluto|North Node|Chiron|Ascendant|Midheaven)(?:\s*\(\s*\d+(?:\.\d+)?°\s*\))?|\b(Sun|Moon|Mercury|Venus|Mars|Jupiter|Saturn|Uranus|Neptune|Pluto|North Node|Chiron|Ascendant|Midheaven)\s+in\s+(Aries|Taurus|Gemini|Cancer|Leo|Virgo|Libra|Scorpio|Sagittarius|Capricorn|Aquarius|Pisces)\b/gi;

/**
 * Parse inline astrological references (glyph aspects, named aspects, and `Planet in Sign`
 * placements) into typed segments while skipping angle references in Unknown Birth Time mode.
 */
export function parseInlineAstroRefs(text: string, unknownTime = false): InlineSegment[] {
  const segments: InlineSegment[] = [];
  let lastIndex = 0;

  COMBINED_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = COMBINED_RE.exec(text)) !== null) {
    const start = match.index;
    const raw = match[0];

    if (start > lastIndex) {
      segments.push({ kind: 'text', value: text.slice(lastIndex, start) });
    }

    // Case 1: Glyph aspect e.g. `☉ △ ♄ (0.03°)`
    if (match[1] && match[2] && match[3]) {
      const a = GLYPH_TO_POINT[match[1]];
      const b = GLYPH_TO_POINT[match[3]];
      const asp = GLYPH_TO_ASPECT[match[2]] ?? 'aspect';
      if (a && b && (!unknownTime || (!ANGLE_POINTS.has(a) && !ANGLE_POINTS.has(b)))) {
        segments.push({
          kind: 'ref',
          display: raw,
          highlight: { points: [a, b], aspectPair: [a, b] },
          focusContext: {
            source: 'selection',
            label: `${pretty(a)} ${match[2]} ${pretty(b)}`,
            payload_key: `aspects.${a}_${asp}_${b}`,
            summary: `Focus on aspect reference ${raw}.`,
          },
        });
        lastIndex = start + raw.length;
        continue;
      }
    }

    // Case 2: Named aspect e.g. `Sun trine Saturn (0.03°)`
    if (match[4] && match[5] && match[6]) {
      const a = NAME_TO_POINT[match[4].toLowerCase()];
      const b = NAME_TO_POINT[match[6].toLowerCase()];
      const asp = match[5].toLowerCase();
      if (a && b && (!unknownTime || (!ANGLE_POINTS.has(a) && !ANGLE_POINTS.has(b)))) {
        segments.push({
          kind: 'ref',
          display: raw,
          highlight: { points: [a, b], aspectPair: [a, b] },
          focusContext: {
            source: 'selection',
            label: `${pretty(a)} ${pretty(asp)} ${pretty(b)}`,
            payload_key: `aspects.${a}_${asp}_${b}`,
            summary: `Focus on aspect reference ${raw}.`,
          },
        });
        lastIndex = start + raw.length;
        continue;
      }
    }

    // Case 3: Placement e.g. `Moon in Scorpio`
    if (match[7] && match[8]) {
      const pt = NAME_TO_POINT[match[7].toLowerCase()];
      if (pt && (!unknownTime || !ANGLE_POINTS.has(pt))) {
        segments.push({
          kind: 'ref',
          display: raw,
          highlight: { points: [pt] },
          focusContext: {
            source: 'selection',
            label: `${pretty(pt)} in ${match[8]}`,
            payload_key: `placements.${pt}`,
            summary: `Focus on placement reference ${raw}.`,
          },
        });
        lastIndex = start + raw.length;
        continue;
      }
    }

    // Fallback plain text if skipped (e.g., unknown-time angle guard).
    segments.push({ kind: 'text', value: raw });
    lastIndex = start + raw.length;
  }

  if (lastIndex < text.length) {
    segments.push({ kind: 'text', value: text.slice(lastIndex) });
  }
  return segments;
}

/**
 * Build a Q&A Focus Pill payload when clicking a planet glyph on the Mini-Wheel or a placement card.
 */
export function buildPlanetFocus(
  point: ChartPoint,
  chart: NatalChart,
  source: 'wheel' | 'stat' = 'wheel',
): AskFocusContext | null {
  const unknown = chart.time.unknown_time || !chart.angles;
  if (unknown && ANGLE_POINTS.has(point)) return null;

  const p = chart.placements.find((item) => item.point === point);
  if (!p) {
    if (point === 'ascendant' && chart.angles && !unknown) {
      return {
        source,
        label: `ASC ${chart.angles.ascendant.formatted_position}`,
        payload_key: 'angles.ascendant',
        summary: `Ascendant at ${chart.angles.ascendant.formatted_position}, Midheaven at ${chart.angles.midheaven.formatted_position}.`,
      };
    }
    if (point === 'midheaven' && chart.angles && !unknown) {
      return {
        source,
        label: `MC ${chart.angles.midheaven.formatted_position}`,
        payload_key: 'angles.midheaven',
        summary: `Midheaven at ${chart.angles.midheaven.formatted_position}.`,
      };
    }
    return null;
  }

  const housePart = !unknown && p.house != null ? `, House ${p.house}` : '';
  const rxPart = p.is_retrograde ? ' (Rx)' : '';
  const digPart = p.dignities.length > 0 ? `, Dignity: ${p.dignities.join(', ')}` : '';
  const moonNote =
    unknown && p.point === 'moon'
      ? ' Unknown birth time: Moon carries a ±6.5° daily uncertainty range.'
      : '';

  return {
    source,
    label: `${p.name} · ${POINT_GLYPHS[p.point]} ${p.formatted_position}`,
    payload_key: `placements.${p.point}`,
    summary: `${p.name} at ${p.formatted_position}${housePart}${rxPart}${digPart}.${moonNote}`,
  };
}

/**
 * Build a Q&A Focus Pill payload when clicking an aspect card/row.
 */
export function buildAspectFocus(asp: ChartAspect): AskFocusContext {
  const aName = pretty(asp.body_a);
  const bName = pretty(asp.body_b);
  const aspName = pretty(asp.aspect);
  return {
    source: 'stat',
    label: `${POINT_GLYPHS[asp.body_a]} ${ASPECT_GLYPHS[asp.aspect]} ${POINT_GLYPHS[asp.body_b]} (${asp.orb.toFixed(2)}°)`,
    payload_key: `aspects.${asp.body_a}_${asp.aspect}_${asp.body_b}`,
    summary: `${aName} ${aspName} ${bName} — orb ${asp.orb.toFixed(2)}° (max ${asp.max_orb.toFixed(1)}°), ${asp.motion}, ${asp.nature.replace('_', ' ')}.`,
  };
}

/**
 * Build a Highlight-to-Ask Focus Pill payload for a user-selected text snippet.
 */
export function buildSelectionFocus(excerpt: string, sectionTitle?: string): AskFocusContext {
  const clean = excerpt.trim().replace(/\s+/g, ' ');
  const clipped = clean.length > 360 ? `${clean.slice(0, 357)}…` : clean;
  return {
    source: 'selection',
    label: sectionTitle ? `Selection · ${sectionTitle}` : 'Selected excerpt',
    payload_key: 'reading.selection',
    summary: `Follow-up about highlighted passage.`,
    excerpt: clipped,
  };
}
