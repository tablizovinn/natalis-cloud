// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shareable 1080×1920 vertical story PNG card generators for Natal & Synastry charts (Phase 4).

import type { AspectPattern, NatalChart, SynastryChart } from '../types/chart';
import { ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import { extractBigThree } from './bigThreeCopy';
import { serializeWheelSvg } from './export';

export type BigThreeShareFormat = 'story' | 'square';

export interface BigThreeShareCardItem {
  role: 'sun' | 'moon' | 'rising';
  heading: string;
  signLabel: string;
  glyph: string;
  position: string;
  archetype: string;
  elementModality: string;
  summary: string;
  shortSummary: string;
  isUnknownTime?: boolean;
}

export interface BigThreeShareCardData {
  subtitle: string;
  signatureTagline: string;
  cards: BigThreeShareCardItem[];
  elements: Array<{ label: string; count: number; color: string }>;
  topPattern: string | null;
  watermark: string;
}

export interface NatalShareCardData {
  title: string;
  subtitle: string;
  bigThree: Array<{ label: string; value: string }>;
  tightestAspect: string | null;
  elements: Array<{ label: string; count: number; color: string }>;
  patterns: string[];
  watermark: string;
}

export interface SynastryShareCardData {
  title: string;
  subtitle: string;
  stats: Array<{ label: string; value: string }>;
  doubleWhammies: string[];
  topAspects: string[];
  watermark: string;
}

function prettyWord(s: string): string {
  return s
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

function formatPatternLabel(p: AspectPattern): string {
  switch (p.kind) {
    case 'stellium':
      return `Stellium${p.sign ? ` in ${prettyWord(p.sign)}` : ''} (${p.members.length})`;
    case 'grand_trine':
      return `Grand Trine${p.element ? ` (${prettyWord(p.element)})` : ''}`;
    case 't_square':
      return `T-Square (Apex ${prettyWord(p.apex)})`;
    case 'grand_cross':
      return `Grand Cross${p.modality ? ` (${prettyWord(p.modality)})` : ''}`;
    case 'yod':
      return `Yod (Apex ${prettyWord(p.apex)})`;
  }
}

function triggerDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function safeSlug(raw: string): string {
  return raw.replace(/[^0-9A-Za-z_-]/g, '-').slice(0, 24);
}

/**
 * Pure helper extracting display-ready data for the 1080×1920 Natal Story PNG card.
 */
export function buildNatalShareCardData(chart: NatalChart): NatalShareCardData {
  const sun = chart.placements.find((p) => p.point === 'sun');
  const moon = chart.placements.find((p) => p.point === 'moon');
  const unknownTime = Boolean(chart.time.unknown_time || !chart.angles);

  const bigThree: Array<{ label: string; value: string }> = [
    {
      label: 'SUN',
      value: sun ? `${POINT_GLYPHS.sun} ${sun.formatted_position}` : '—',
    },
    {
      label: 'MOON',
      value: moon
        ? `${POINT_GLYPHS.moon} ${moon.formatted_position}${unknownTime ? ' ±6.5°' : ''}`
        : '—',
    },
    {
      label: unknownTime ? 'TIME' : 'RISING',
      value: unknownTime
        ? 'Solar Noon (No ASC)'
        : `ASC ${chart.angles!.ascendant.formatted_position}`,
    },
  ];

  const tightest = chart.aspects[0];
  const tightestAspect = tightest
    ? `${POINT_GLYPHS[tightest.body_a]} ${prettyWord(tightest.body_a)} ${ASPECT_GLYPHS[tightest.aspect]} ${POINT_GLYPHS[tightest.body_b]} ${prettyWord(tightest.body_b)} (${tightest.orb.toFixed(2)}°)`
    : null;

  const modeLabel =
    chart.meta.zodiac_mode === 'tropical' ? 'Tropical' : 'Sidereal (Lahiri)';
  const houseLabel = chart.meta.effective_house_system
    ? prettyWord(chart.meta.effective_house_system)
    : 'No Houses';

  return {
    title: 'NATAL BLUEPRINT',
    subtitle: `${chart.time.local_datetime.slice(0, 10)} · ${chart.time.timezone} · ${modeLabel} · ${houseLabel}`,
    bigThree,
    tightestAspect,
    elements: [
      { label: 'Fire', count: chart.synthesis.elements.fire_planets, color: '#ff6b6b' },
      { label: 'Earth', count: chart.synthesis.elements.earth_planets, color: '#7dd87d' },
      { label: 'Air', count: chart.synthesis.elements.air_planets, color: '#5cc8ff' },
      { label: 'Water', count: chart.synthesis.elements.water_planets, color: '#a78bfa' },
    ],
    patterns: chart.patterns.slice(0, 2).map(formatPatternLabel),
    watermark: 'natalischart.com · Swiss Ephemeris DE441',
  };
}

/**
 * Pure helper extracting display-ready data for the 1080×1920 Synastry Story PNG card.
 */
export function buildSynastryShareCardData(synastry: SynastryChart): SynastryShareCardData {
  return {
    title: `${synastry.label_a} ↔ ${synastry.label_b}`,
    subtitle: `Synastry Bi-Wheel · ${
      synastry.chart_a.meta.zodiac_mode === 'tropical' ? 'Tropical' : 'Sidereal (Lahiri)'
    }`,
    stats: [
      { label: 'ASPECTS', value: String(synastry.summary.total_aspects) },
      { label: 'TIGHT ≤1.5°', value: String(synastry.summary.tight_contacts) },
      { label: 'HARMONY', value: String(synastry.summary.harmonious_count) },
      { label: 'TENSION', value: String(synastry.summary.challenging_count) },
    ],
    doubleWhammies: synastry.double_whammies
      .slice(0, 3)
      .map(
        (dw) =>
          `${POINT_GLYPHS[dw.body_x]} ${prettyWord(dw.body_x)} ↔ ${POINT_GLYPHS[dw.body_y]} ${prettyWord(dw.body_y)} (${ASPECT_GLYPHS[dw.a_x_to_b_y_aspect]} ${dw.a_x_to_b_y_orb.toFixed(2)}° & ${ASPECT_GLYPHS[dw.a_y_to_b_x_aspect]} ${dw.a_y_to_b_x_orb.toFixed(2)}°)`,
      ),
    topAspects: synastry.aspects
      .slice(0, 4)
      .map(
        (asp) =>
          `${POINT_GLYPHS[asp.point_a]} ${prettyWord(asp.point_a)} ${ASPECT_GLYPHS[asp.aspect]} ${POINT_GLYPHS[asp.point_b]} ${prettyWord(asp.point_b)} · ${asp.orb.toFixed(2)}°`,
      ),
    watermark: 'natalischart.com · Synastry Engine',
  };
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
  fill: string,
  stroke?: string,
) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
  ctx.fillStyle = fill;
  ctx.fill();
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = 2;
    ctx.stroke();
  }
}

async function loadSvgImage(svgId: string): Promise<HTMLImageElement | null> {
  const el = document.getElementById(svgId);
  if (!(el instanceof SVGSVGElement)) return null;
  const svgText = serializeWheelSvg(el);
  const svgBlob = new Blob([svgText], { type: 'image/svg+xml;charset=utf-8' });
  const url = URL.createObjectURL(svgBlob);
  try {
    return await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error('Failed to decode wheel SVG'));
      img.src = url;
    });
  } finally {
    URL.revokeObjectURL(url);
  }
}

/**
 * Render and download a 1080×1920 vertical Natal Story PNG card embedding the live chart wheel.
 */
export async function downloadNatalShareCard(svgId: string, chart: NatalChart): Promise<boolean> {
  const wheelImg = await loadSvgImage(svgId);
  if (!wheelImg) return false;

  const data = buildNatalShareCardData(chart);
  const canvas = document.createElement('canvas');
  canvas.width = 1080;
  canvas.height = 1920;
  const ctx = canvas.getContext('2d');
  if (!ctx) return false;

  // Deep cosmic gradient background
  const bg = ctx.createLinearGradient(0, 0, 1080, 1920);
  bg.addColorStop(0, '#070b17');
  bg.addColorStop(0.45, '#101934');
  bg.addColorStop(1, '#060913');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, 1080, 1920);

  // Subtle gold hairline border frame
  drawRoundedRect(ctx, 42, 42, 996, 1836, 36, 'rgba(12, 18, 34, 0.35)', 'rgba(245, 203, 92, 0.32)');

  // Header
  ctx.textAlign = 'center';
  ctx.fillStyle = '#f5cb5c';
  ctx.font = '700 32px Inter, Segoe UI, sans-serif';
  ctx.fillText('✦  NATALIS  ✦', 540, 128);
  ctx.fillStyle = '#eef3ff';
  ctx.font = '800 52px Inter, Segoe UI, sans-serif';
  ctx.fillText(data.title, 540, 198);
  ctx.fillStyle = '#98abc9';
  ctx.font = '500 24px Inter, Segoe UI, sans-serif';
  ctx.fillText(data.subtitle, 540, 244);

  // Embedded Wheel
  const wheelSize = 740;
  ctx.drawImage(wheelImg, (1080 - wheelSize) / 2, 286, wheelSize, wheelSize);

  // Big 3 Cards
  const cardW = 304;
  const gap = 22;
  const startX = (1080 - (cardW * 3 + gap * 2)) / 2;
  data.bigThree.forEach((item, idx) => {
    const x = startX + idx * (cardW + gap);
    drawRoundedRect(ctx, x, 1068, cardW, 134, 20, 'rgba(18, 26, 47, 0.92)', 'rgba(148, 163, 184, 0.25)');
    ctx.fillStyle = '#98abc9';
    ctx.font = '700 20px Inter, Segoe UI, sans-serif';
    ctx.fillText(item.label, x + cardW / 2, 1114);
    ctx.fillStyle = '#ffe08a';
    ctx.font = '700 25px Cascadia Code, monospace';
    ctx.fillText(item.value, x + cardW / 2, 1166);
  });

  // Tightest aspect highlight
  if (data.tightestAspect) {
    drawRoundedRect(ctx, 84, 1236, 912, 92, 18, 'rgba(245, 203, 92, 0.08)', 'rgba(245, 203, 92, 0.35)');
    ctx.fillStyle = '#98abc9';
    ctx.font = '600 18px Inter, Segoe UI, sans-serif';
    ctx.fillText('TIGHTEST ASPECT', 540, 1268);
    ctx.fillStyle = '#eef3ff';
    ctx.font = '700 27px Inter, Segoe UI, sans-serif';
    ctx.fillText(data.tightestAspect, 540, 1308);
  }

  // Element balance bars
  drawRoundedRect(ctx, 84, 1364, 912, 232, 22, 'rgba(12, 18, 34, 0.85)', 'rgba(148, 163, 184, 0.2)');
  ctx.fillStyle = '#cbd8ee';
  ctx.font = '700 22px Inter, Segoe UI, sans-serif';
  ctx.fillText('ELEMENT BALANCE', 540, 1412);
  const maxEl = Math.max(1, ...data.elements.map((e) => e.count));
  data.elements.forEach((el, idx) => {
    const y = 1456 + idx * 34;
    ctx.textAlign = 'left';
    ctx.fillStyle = '#dbe6fa';
    ctx.font = '600 22px Inter, Segoe UI, sans-serif';
    ctx.fillText(el.label, 132, y);
    drawRoundedRect(ctx, 250, y - 18, 560, 18, 9, 'rgba(255,255,255,0.08)');
    drawRoundedRect(ctx, 250, y - 18, Math.max(20, (el.count / maxEl) * 560), 18, 9, el.color);
    ctx.textAlign = 'right';
    ctx.fillStyle = '#eef3ff';
    ctx.font = '700 22px Cascadia Code, monospace';
    ctx.fillText(String(el.count), 860, y);
  });

  // Patterns row
  ctx.textAlign = 'center';
  if (data.patterns.length > 0) {
    ctx.fillStyle = '#98abc9';
    ctx.font = '700 18px Inter, Segoe UI, sans-serif';
    ctx.fillText('DETECTED PATTERNS', 540, 1656);
    ctx.fillStyle = '#ffe08a';
    ctx.font = '600 25px Inter, Segoe UI, sans-serif';
    ctx.fillText(data.patterns.join('  ·  '), 540, 1698);
  }

  // Watermark footer
  ctx.fillStyle = '#98abc9';
  ctx.font = '600 24px Inter, Segoe UI, sans-serif';
  ctx.fillText(data.watermark, 540, 1824);

  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
  if (!blob) return false;
  triggerDownload(blob, `natalis-story-${safeSlug(chart.time.local_datetime)}.png`);
  return true;
}

/**
 * Render and download a 1080×1920 vertical Synastry Story PNG card embedding the Bi-Wheel.
 */
export async function downloadSynastryShareCard(
  svgId: string,
  synastry: SynastryChart,
): Promise<boolean> {
  const wheelImg = await loadSvgImage(svgId);
  if (!wheelImg) return false;

  const data = buildSynastryShareCardData(synastry);
  const canvas = document.createElement('canvas');
  canvas.width = 1080;
  canvas.height = 1920;
  const ctx = canvas.getContext('2d');
  if (!ctx) return false;

  const bg = ctx.createLinearGradient(0, 0, 1080, 1920);
  bg.addColorStop(0, '#0a0818');
  bg.addColorStop(0.5, '#19142c');
  bg.addColorStop(1, '#060913');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, 1080, 1920);

  drawRoundedRect(ctx, 42, 42, 996, 1836, 36, 'rgba(12, 18, 34, 0.35)', 'rgba(244, 114, 182, 0.38)');

  ctx.textAlign = 'center';
  ctx.fillStyle = '#f9a8d4';
  ctx.font = '700 30px Inter, Segoe UI, sans-serif';
  ctx.fillText('✦  NATALIS SYNASTRY  ✦', 540, 128);
  ctx.fillStyle = '#eef3ff';
  ctx.font = '800 46px Inter, Segoe UI, sans-serif';
  ctx.fillText(data.title, 540, 196);
  ctx.fillStyle = '#98abc9';
  ctx.font = '500 24px Inter, Segoe UI, sans-serif';
  ctx.fillText(data.subtitle, 540, 242);

  const wheelSize = 700;
  ctx.drawImage(wheelImg, (1080 - wheelSize) / 2, 282, wheelSize, wheelSize);

  // 4 stat pills
  const statW = 216;
  const statGap = 18;
  const statStartX = (1080 - (statW * 4 + statGap * 3)) / 2;
  data.stats.forEach((s, idx) => {
    const x = statStartX + idx * (statW + statGap);
    drawRoundedRect(ctx, x, 1020, statW, 116, 18, 'rgba(24, 30, 56, 0.92)', 'rgba(244, 114, 182, 0.32)');
    ctx.fillStyle = '#98abc9';
    ctx.font = '700 17px Inter, Segoe UI, sans-serif';
    ctx.fillText(s.label, x + statW / 2, 1062);
    ctx.fillStyle = '#fbcfe8';
    ctx.font = '800 38px Cascadia Code, monospace';
    ctx.fillText(s.value, x + statW / 2, 1112);
  });

  // Double-Whammies
  drawRoundedRect(ctx, 84, 1178, 912, 250, 22, 'rgba(12, 18, 34, 0.85)', 'rgba(245, 203, 92, 0.28)');
  ctx.fillStyle = '#f5cb5c';
  ctx.font = '700 22px Inter, Segoe UI, sans-serif';
  ctx.fillText('MUTUAL DOUBLE-WHAMMIES', 540, 1228);
  const dwLines =
    data.doubleWhammies.length > 0 ? data.doubleWhammies : ['No mutual double-whammies detected'];
  dwLines.forEach((line, idx) => {
    ctx.fillStyle = '#eef3ff';
    ctx.font = '600 24px Inter, Segoe UI, sans-serif';
    ctx.fillText(line, 540, 1286 + idx * 48);
  });

  // Top Cross-Aspects
  drawRoundedRect(ctx, 84, 1462, 912, 286, 22, 'rgba(12, 18, 34, 0.85)', 'rgba(148, 163, 184, 0.22)');
  ctx.fillStyle = '#cbd8ee';
  ctx.font = '700 22px Inter, Segoe UI, sans-serif';
  ctx.fillText('TIGHTEST CROSS-ASPECTS', 540, 1510);
  data.topAspects.forEach((line, idx) => {
    ctx.fillStyle = '#dbe6fa';
    ctx.font = '600 24px Inter, Segoe UI, sans-serif';
    ctx.fillText(line, 540, 1564 + idx * 46);
  });

  ctx.fillStyle = '#98abc9';
  ctx.font = '600 24px Inter, Segoe UI, sans-serif';
  ctx.fillText(data.watermark, 540, 1824);

  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
  if (!blob) return false;
  triggerDownload(
    blob,
    `natalis-synastry-story-${safeSlug(`${synastry.label_a}-${synastry.label_b}`)}.png`,
  );
  return true;
}

function wrapCanvasText(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  maxLines: number,
): string[] {
  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const lines: string[] = [];
  let current = '';

  for (let i = 0; i < words.length; i += 1) {
    const word = words[i]!;
    const candidate = current ? `${current} ${word}` : word;
    if (ctx.measureText(candidate).width <= maxWidth || !current) {
      current = candidate;
    } else {
      lines.push(current);
      if (lines.length === maxLines) {
        let last = lines[maxLines - 1]!;
        while (last.length > 1 && ctx.measureText(`${last}…`).width > maxWidth) {
          last = last.slice(0, -1).trimEnd();
        }
        lines[maxLines - 1] = `${last}…`;
        return lines;
      }
      current = word;
    }
  }

  if (current) {
    if (lines.length === maxLines) {
      let last = lines[maxLines - 1]!;
      while (last.length > 1 && ctx.measureText(`${last}…`).width > maxWidth) {
        last = last.slice(0, -1).trimEnd();
      }
      lines[maxLines - 1] = `${last}…`;
    } else {
      lines.push(current);
    }
  }

  return lines;
}

function firstSentence(text: string): string {
  const trimmed = text.trim();
  const match = trimmed.match(/^.+?[.!?](?:\s|$)/);
  return match ? match[0].trim() : trimmed;
}

/**
 * Pure helper extracting display-ready data for the Viral Big Three Share Card (Story & Square).
 */
export function buildBigThreeShareCardData(chart: NatalChart): BigThreeShareCardData {
  const { sun, moon, rising } = extractBigThree(chart);
  const modeLabel =
    chart.meta.zodiac_mode === 'tropical' ? 'Tropical' : 'Sidereal (Lahiri)';
  const subtitle = `${chart.time.local_datetime.slice(0, 10)} · ${chart.time.timezone} · ${modeLabel}`;

  const taglineParts: string[] = [];
  if (sun) taglineParts.push(`${sun.copy.archetype} Sun`);
  if (moon) taglineParts.push(`${moon.copy.archetype} Moon`);
  if (rising) taglineParts.push(`${rising.copy.archetype} Rising`);
  const signatureTagline = taglineParts.join(' · ');

  const cards: BigThreeShareCardItem[] = [];
  if (sun) {
    cards.push({
      role: 'sun',
      heading: 'SUN SIGN',
      signLabel: sun.copy.label,
      glyph: sun.copy.glyph,
      position: sun.formattedPosition,
      archetype: sun.copy.archetype,
      elementModality: `${sun.copy.element} · ${sun.copy.modality}`,
      summary: sun.summary,
      shortSummary: firstSentence(sun.summary),
    });
  }
  if (moon) {
    cards.push({
      role: 'moon',
      heading: 'MOON SIGN',
      signLabel: moon.copy.label,
      glyph: moon.copy.glyph,
      position: moon.formattedPosition,
      archetype: moon.copy.archetype,
      elementModality: `${moon.copy.element} · ${moon.copy.modality}`,
      summary: moon.summary,
      shortSummary: firstSentence(moon.summary),
    });
  }
  if (rising) {
    cards.push({
      role: 'rising',
      heading: 'RISING SIGN',
      signLabel: rising.copy.label,
      glyph: rising.copy.glyph,
      position: rising.formattedPosition,
      archetype: rising.copy.archetype,
      elementModality: `${rising.copy.element} · ${rising.copy.modality}`,
      summary: rising.summary,
      shortSummary: firstSentence(rising.summary),
    });
  } else {
    const unknownSummary = 'Enter exact birth time to unlock Rising sign and house cusps.';
    cards.push({
      role: 'rising',
      heading: 'RISING SIGN',
      signLabel: 'Unknown Time',
      glyph: 'ASC',
      position: 'Birth time required',
      archetype: 'Ascendant Pending',
      elementModality: 'Time-sensitive',
      summary: unknownSummary,
      shortSummary: firstSentence(unknownSummary),
      isUnknownTime: true,
    });
  }

  return {
    subtitle,
    signatureTagline,
    cards,
    elements: [
      { label: 'Fire', count: chart.synthesis.elements.fire_planets, color: '#ff6b6b' },
      { label: 'Earth', count: chart.synthesis.elements.earth_planets, color: '#7dd87d' },
      { label: 'Air', count: chart.synthesis.elements.air_planets, color: '#5cc8ff' },
      { label: 'Water', count: chart.synthesis.elements.water_planets, color: '#a78bfa' },
    ],
    topPattern: chart.patterns[0] ? formatPatternLabel(chart.patterns[0]) : null,
    watermark: 'natalischart.com · Free Birth Chart & AI Astrology',
  };
}

/**
 * Render and download a viral Big Three PNG card in Story (1080×1920) or Square (1080×1080) format.
 */
export async function downloadBigThreeShareCard(
  chart: NatalChart,
  format: BigThreeShareFormat = 'story',
): Promise<boolean> {
  const data = buildBigThreeShareCardData(chart);
  const canvas = document.createElement('canvas');
  canvas.width = 1080;
  canvas.height = format === 'story' ? 1920 : 1080;
  const ctx = canvas.getContext('2d');
  if (!ctx) return false;

  const bg = ctx.createLinearGradient(0, 0, 1080, canvas.height);
  bg.addColorStop(0, '#070b17');
  bg.addColorStop(0.45, '#101934');
  bg.addColorStop(1, '#060913');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, 1080, canvas.height);

  if (format === 'story') {
    // Subtle gold hairline border frame
    drawRoundedRect(
      ctx,
      42,
      42,
      996,
      1836,
      36,
      'rgba(12, 18, 34, 0.35)',
      'rgba(245, 203, 92, 0.32)',
    );

    // Header
    ctx.textAlign = 'center';
    ctx.fillStyle = '#f5cb5c';
    ctx.font = '700 28px Inter, Segoe UI, sans-serif';
    ctx.fillText('✦  NATALISCHART  ✦', 540, 134);
    ctx.fillStyle = '#eef3ff';
    ctx.font = '800 58px Inter, Segoe UI, sans-serif';
    ctx.fillText('MY BIG THREE', 540, 212);
    if (data.signatureTagline) {
      ctx.fillStyle = '#f5cb5c';
      ctx.font = '600 26px Inter, Segoe UI, sans-serif';
      const tagLines = wrapCanvasText(ctx, data.signatureTagline, 880, 1);
      ctx.fillText(tagLines[0] ?? data.signatureTagline, 540, 266);
    }
    ctx.fillStyle = '#98abc9';
    ctx.font = '500 22px Inter, Segoe UI, sans-serif';
    ctx.fillText(data.subtitle, 540, 312);

    // 3 stacked horizontal archetype cards
    const cardX = 84;
    const cardW = 912;
    const cardH = 300;
    const gap = 26;
    const startY = 374;

    data.cards.forEach((card, idx) => {
      const y = startY + idx * (cardH + gap);
      drawRoundedRect(
        ctx,
        cardX,
        y,
        cardW,
        cardH,
        24,
        card.isUnknownTime ? 'rgba(18, 26, 47, 0.58)' : 'rgba(18, 26, 47, 0.92)',
        card.isUnknownTime ? 'rgba(148, 163, 184, 0.25)' : 'rgba(245, 203, 92, 0.34)',
      );

      // Glowing circular glyph badge on the left
      const badgeCx = cardX + 94;
      const badgeCy = y + cardH / 2;
      ctx.beginPath();
      ctx.arc(badgeCx, badgeCy, 56, 0, Math.PI * 2);
      ctx.fillStyle = card.isUnknownTime
        ? 'rgba(148, 163, 184, 0.12)'
        : 'rgba(245, 203, 92, 0.14)';
      ctx.fill();
      ctx.strokeStyle = card.isUnknownTime
        ? 'rgba(148, 163, 184, 0.35)'
        : 'rgba(245, 203, 92, 0.55)';
      ctx.lineWidth = 3;
      ctx.stroke();

      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillStyle = card.isUnknownTime ? '#98abc9' : '#ffe08a';
      ctx.font = card.isUnknownTime
        ? '700 26px Inter, Segoe UI, sans-serif'
        : '700 54px "Segoe UI Symbol", "Apple Symbols", "Noto Sans Symbols 2", "DejaVu Sans", serif';
      ctx.fillText(card.glyph, badgeCx, badgeCy + 2);
      ctx.textBaseline = 'alphabetic';

      // Right text column
      const tx = cardX + 184;
      const maxTextW = cardW - 220;

      ctx.textAlign = 'left';
      ctx.fillStyle = '#f5cb5c';
      ctx.font = '700 20px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.heading, tx, y + 54);

      // Element & modality pill
      ctx.font = '600 18px Inter, Segoe UI, sans-serif';
      const pillText = card.elementModality;
      const pillW = ctx.measureText(pillText).width + 32;
      drawRoundedRect(
        ctx,
        cardX + cardW - pillW - 34,
        y + 29,
        pillW,
        36,
        18,
        'rgba(245, 203, 92, 0.1)',
        'rgba(245, 203, 92, 0.28)',
      );
      ctx.textAlign = 'center';
      ctx.fillStyle = '#cbd8ee';
      ctx.fillText(pillText, cardX + cardW - pillW / 2 - 34, y + 53);

      // Sign name + position
      ctx.textAlign = 'left';
      ctx.fillStyle = '#eef3ff';
      ctx.font = '800 44px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.signLabel, tx, y + 112);

      const signW = ctx.measureText(card.signLabel).width;
      ctx.fillStyle = '#98abc9';
      ctx.font = '600 22px Cascadia Code, monospace';
      ctx.fillText(card.position, tx + signW + 20, y + 109);

      // Archetype subtitle
      ctx.fillStyle = '#ffe08a';
      ctx.font = '600 24px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.archetype, tx, y + 152);

      // Wrapped summary (2-3 lines)
      ctx.fillStyle = '#cbd8ee';
      ctx.font = '400 22px Inter, Segoe UI, sans-serif';
      const summaryLines = wrapCanvasText(ctx, card.summary, maxTextW, 3);
      summaryLines.forEach((line, lIdx) => {
        ctx.fillText(line, tx, y + 196 + lIdx * 32);
      });
    });

    // Element Balance card
    const elY = 1368;
    drawRoundedRect(
      ctx,
      84,
      elY,
      912,
      220,
      24,
      'rgba(12, 18, 34, 0.85)',
      'rgba(148, 163, 184, 0.22)',
    );
    ctx.textAlign = 'center';
    ctx.fillStyle = '#cbd8ee';
    ctx.font = '700 21px Inter, Segoe UI, sans-serif';
    ctx.fillText('ELEMENT BALANCE', 540, elY + 46);

    const maxEl = Math.max(1, ...data.elements.map((e) => e.count));
    data.elements.forEach((el, idx) => {
      const rowY = elY + 86 + idx * 33;
      ctx.textAlign = 'left';
      ctx.fillStyle = '#dbe6fa';
      ctx.font = '600 21px Inter, Segoe UI, sans-serif';
      ctx.fillText(el.label, 136, rowY);
      drawRoundedRect(ctx, 252, rowY - 17, 560, 17, 8, 'rgba(255,255,255,0.08)');
      drawRoundedRect(
        ctx,
        252,
        rowY - 17,
        Math.max(20, (el.count / maxEl) * 560),
        17,
        8,
        el.color,
      );
      ctx.textAlign = 'right';
      ctx.fillStyle = '#eef3ff';
      ctx.font = '700 21px Cascadia Code, monospace';
      ctx.fillText(String(el.count), 860, rowY);
    });

    // Optional top pattern pill
    if (data.topPattern) {
      ctx.font = '600 23px Inter, Segoe UI, sans-serif';
      const patW = Math.min(860, ctx.measureText(data.topPattern).width + 64);
      drawRoundedRect(
        ctx,
        540 - patW / 2,
        1642,
        patW,
        58,
        29,
        'rgba(245, 203, 92, 0.12)',
        'rgba(245, 203, 92, 0.48)',
      );
      ctx.textAlign = 'center';
      ctx.fillStyle = '#ffe08a';
      ctx.fillText(data.topPattern, 540, 1679);
    }

    // Bottom watermark
    ctx.textAlign = 'center';
    ctx.fillStyle = '#f5cb5c';
    ctx.font = '700 28px Inter, Segoe UI, sans-serif';
    ctx.fillText(data.watermark, 540, 1812);
  } else {
    // Square 1080×1080 layout
    drawRoundedRect(
      ctx,
      32,
      32,
      1016,
      1016,
      32,
      'rgba(12, 18, 34, 0.35)',
      'rgba(245, 203, 92, 0.32)',
    );

    ctx.textAlign = 'center';
    ctx.fillStyle = '#f5cb5c';
    ctx.font = '700 22px Inter, Segoe UI, sans-serif';
    ctx.fillText('✦  NATALISCHART  ✦', 540, 88);
    ctx.fillStyle = '#eef3ff';
    ctx.font = '800 46px Inter, Segoe UI, sans-serif';
    ctx.fillText('MY BIG THREE', 540, 146);
    if (data.signatureTagline) {
      ctx.fillStyle = '#f5cb5c';
      ctx.font = '600 22px Inter, Segoe UI, sans-serif';
      const tagLines = wrapCanvasText(ctx, data.signatureTagline, 940, 1);
      ctx.fillText(tagLines[0] ?? data.signatureTagline, 540, 186);
    }
    ctx.fillStyle = '#98abc9';
    ctx.font = '500 18px Inter, Segoe UI, sans-serif';
    ctx.fillText(data.subtitle, 540, 218);

    // 3 side-by-side vertical cards
    const cardW = 302;
    const gap = 18;
    const cardH = 520;
    const startX = (1080 - (cardW * 3 + gap * 2)) / 2;
    const startY = 262;

    data.cards.forEach((card, idx) => {
      const x = startX + idx * (cardW + gap);
      drawRoundedRect(
        ctx,
        x,
        startY,
        cardW,
        cardH,
        22,
        card.isUnknownTime ? 'rgba(18, 26, 47, 0.58)' : 'rgba(18, 26, 47, 0.92)',
        card.isUnknownTime ? 'rgba(148, 163, 184, 0.25)' : 'rgba(245, 203, 92, 0.34)',
      );

      const cx = x + cardW / 2;
      ctx.textAlign = 'center';
      ctx.fillStyle = '#f5cb5c';
      ctx.font = '700 17px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.heading, cx, startY + 42);

      // Circular glyph badge
      const badgeCy = startY + 114;
      ctx.beginPath();
      ctx.arc(cx, badgeCy, 44, 0, Math.PI * 2);
      ctx.fillStyle = card.isUnknownTime
        ? 'rgba(148, 163, 184, 0.12)'
        : 'rgba(245, 203, 92, 0.14)';
      ctx.fill();
      ctx.strokeStyle = card.isUnknownTime
        ? 'rgba(148, 163, 184, 0.35)'
        : 'rgba(245, 203, 92, 0.55)';
      ctx.lineWidth = 2.5;
      ctx.stroke();

      ctx.textBaseline = 'middle';
      ctx.fillStyle = card.isUnknownTime ? '#98abc9' : '#ffe08a';
      ctx.font = card.isUnknownTime
        ? '700 20px Inter, Segoe UI, sans-serif'
        : '700 44px "Segoe UI Symbol", "Apple Symbols", "Noto Sans Symbols 2", "DejaVu Sans", serif';
      ctx.fillText(card.glyph, cx, badgeCy + 2);
      ctx.textBaseline = 'alphabetic';

      ctx.fillStyle = '#eef3ff';
      ctx.font = '800 32px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.signLabel, cx, startY + 206);

      ctx.fillStyle = '#98abc9';
      ctx.font = '600 17px Cascadia Code, monospace';
      ctx.fillText(card.position, cx, startY + 238);

      ctx.fillStyle = '#ffe08a';
      ctx.font = '600 19px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.archetype, cx, startY + 278);

      ctx.fillStyle = '#98abc9';
      ctx.font = '500 16px Inter, Segoe UI, sans-serif';
      ctx.fillText(card.elementModality, cx, startY + 308);

      // Divider
      ctx.fillStyle = 'rgba(245, 203, 92, 0.22)';
      ctx.fillRect(x + 42, startY + 332, cardW - 84, 1);

      // Wrapped first-sentence summary (no truncation)
      ctx.fillStyle = '#cbd8ee';
      ctx.font = '400 18px Inter, Segoe UI, sans-serif';
      const lines = wrapCanvasText(ctx, card.shortSummary, cardW - 44, 5);
      lines.forEach((line, lIdx) => {
        ctx.fillText(line, cx, startY + 368 + lIdx * 26);
      });
    });

    // Compact horizontal 4-column Element Balance strip
    const elY = 824;
    const elW = 942;
    const elX = (1080 - elW) / 2;
    drawRoundedRect(
      ctx,
      elX,
      elY,
      elW,
      96,
      20,
      'rgba(12, 18, 34, 0.85)',
      'rgba(148, 163, 184, 0.22)',
    );
    const colW = elW / 4;
    const maxEl = Math.max(1, ...data.elements.map((e) => e.count));
    data.elements.forEach((el, idx) => {
      const cx = elX + idx * colW;
      ctx.textAlign = 'left';
      ctx.fillStyle = '#dbe6fa';
      ctx.font = '600 18px Inter, Segoe UI, sans-serif';
      ctx.fillText(el.label, cx + 28, elY + 38);
      ctx.textAlign = 'right';
      ctx.fillStyle = '#eef3ff';
      ctx.font = '700 18px Cascadia Code, monospace';
      ctx.fillText(String(el.count), cx + colW - 28, elY + 38);
      drawRoundedRect(ctx, cx + 28, elY + 54, colW - 56, 12, 6, 'rgba(255,255,255,0.08)');
      drawRoundedRect(
        ctx,
        cx + 28,
        elY + 54,
        Math.max(14, (el.count / maxEl) * (colW - 56)),
        12,
        6,
        el.color,
      );
    });

    // Watermark footer
    ctx.textAlign = 'center';
    ctx.fillStyle = '#f5cb5c';
    ctx.font = '700 22px Inter, Segoe UI, sans-serif';
    ctx.fillText(data.watermark, 540, 992);
  }

  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
  if (!blob) return false;
  triggerDownload(blob, `natalis-big-three-${format}-${safeSlug(chart.time.local_datetime)}.png`);
  return true;
}
