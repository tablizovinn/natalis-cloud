// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shareable 1080×1920 vertical story PNG card generators for Natal & Synastry charts (Phase 4).

import type { AspectPattern, NatalChart, SynastryChart } from '../types/chart';
import { ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import { serializeWheelSvg } from './export';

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
