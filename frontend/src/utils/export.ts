// SPDX-License-Identifier: AGPL-3.0-or-later

//! Client-side SVG, PNG, and Markdown report export utilities (FR-009).

import type {
  CompositeChart,
  NatalChart,
  ProgressedChart,
  QaMessage,
  SolarReturnChart,
  SynastryChart,
  TransitChart,
} from '../types/chart';

export interface ReportOverlays {
  transits?: TransitChart | null;
  synastry?: SynastryChart | null;
  progressions?: ProgressedChart | null;
  solarReturn?: SolarReturnChart | null;
  composite?: CompositeChart | null;
  qaMessages?: ReadonlyArray<Pick<QaMessage, 'role' | 'content' | 'focusLabel' | 'engine'>>;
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

function safeSlug(localDatetime: string): string {
  return localDatetime.replace(/[^0-9A-Za-z_-]/g, '-').slice(0, 19);
}

/**
 * Serialize the rendered SVG chart wheel into a standalone XML SVG string.
 */
export function serializeWheelSvg(svgElement: SVGSVGElement): string {
  const clone = svgElement.cloneNode(true) as SVGSVGElement;
  clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
  clone.setAttribute('xmlns:xlink', 'http://www.w3.org/1999/xlink');
  const vb = clone.getAttribute('viewBox')?.split(/\s+/).map(Number);
  const w = vb && vb.length === 4 && Number.isFinite(vb[2]) ? vb[2]! : 680;
  const h = vb && vb.length === 4 && Number.isFinite(vb[3]) ? vb[3]! : 680;
  if (!clone.getAttribute('width')) clone.setAttribute('width', String(w));
  if (!clone.getAttribute('height')) clone.setAttribute('height', String(h));
  return `<?xml version="1.0" encoding="UTF-8"?>\n${new XMLSerializer().serializeToString(clone)}`;
}

/**
 * Download the interactive natal chart wheel as a vector-sharp standalone `.svg` file.
 */
export function downloadChartSvg(svgId: string, chart: NatalChart): boolean {
  const el = document.getElementById(svgId);
  if (!(el instanceof SVGSVGElement)) return false;
  const svgText = serializeWheelSvg(el);
  const blob = new Blob([svgText], { type: 'image/svg+xml;charset=utf-8' });
  triggerDownload(blob, `natalis-wheel-${safeSlug(chart.time.local_datetime)}.svg`);
  return true;
}

/**
 * Render the SVG natal chart wheel to a 2x high-DPI PNG (`1360x1360`) and download it.
 */
export async function downloadChartPng(svgId: string, chart: NatalChart): Promise<boolean> {
  const el = document.getElementById(svgId);
  if (!(el instanceof SVGSVGElement)) return false;

  const svgText = serializeWheelSvg(el);
  const svgBlob = new Blob([svgText], { type: 'image/svg+xml;charset=utf-8' });
  const url = URL.createObjectURL(svgBlob);

  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const image = new Image();
      image.onload = () => resolve(image);
      image.onerror = () => reject(new Error('Failed to decode SVG for PNG export'));
      image.src = url;
    });

    const scale = 2;
    const vb = el.getAttribute('viewBox')?.split(/\s+/).map(Number);
    const baseW = vb && vb.length === 4 && Number.isFinite(vb[2]) ? vb[2]! : 680;
    const baseH = vb && vb.length === 4 && Number.isFinite(vb[3]) ? vb[3]! : 680;
    const width = baseW * scale;
    const height = baseH * scale;
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d');
    if (!ctx) return false;

    ctx.fillStyle = '#070b15';
    ctx.fillRect(0, 0, width, height);
    ctx.drawImage(img, 0, 0, width, height);

    const pngBlob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob((b) => resolve(b), 'image/png'),
    );
    if (!pngBlob) return false;

    triggerDownload(pngBlob, `natalis-wheel-${safeSlug(chart.time.local_datetime)}.png`);
    return true;
  } finally {
    URL.revokeObjectURL(url);
  }
}

/**
 * Build a complete Markdown report preserving exact placements, cusps, aspects, patterns,
 * any active Phase 6 overlay modules (Transits, Synastry, Progressions, Solar Return, Composite),
 * and any completed AI interpretation sections (FR-009).
 */
export function buildMarkdownReport(
  chart: NatalChart,
  interpretationSections: ReadonlyArray<{ title: string; text: string }>,
  overlays?: ReportOverlays,
): string {
  const lines: string[] = [
    '# Natalis — Natal Birth Chart Report',
    '',
    `- **Local Time:** ${chart.time.local_datetime} (${chart.time.timezone}, ${chart.time.utc_offset_formatted} ${chart.time.tz_abbreviation})`,
    `- **UTC:** ${chart.time.utc_timestamp}`,
    `- **Julian Day (UT):** ${chart.time.julian_day_ut.toFixed(8)}`,
    `- **Coordinates:** ${chart.meta.latitude.toFixed(4)}°, ${chart.meta.longitude.toFixed(4)}°`,
    `- **Zodiac:** ${
      chart.meta.zodiac_mode === 'tropical'
        ? 'Tropical (Western)'
        : `Sidereal (Lahiri, ayanamsa ${chart.meta.ayanamsa_degrees?.toFixed(4) ?? '—'}°)`
    }`,
    `- **Houses:** ${chart.meta.effective_house_system ?? 'Omitted (Unknown Birth Time)'}`,
    '',
    '## Planetary & Point Placements',
    '',
    chart.time.unknown_time
      ? '| Body | Exact Position | Motion | Dignity | Speed (°/d) |'
      : '| Body | Exact Position | House | Motion | Dignity | Speed (°/d) |',
    chart.time.unknown_time
      ? '|------|----------------|--------|---------|-------------|'
      : '|------|----------------|-------|--------|---------|-------------|',
  ];

  for (const p of chart.placements) {
    const motion = p.is_retrograde ? 'Retrograde' : p.motion;
    const dignity = p.dignities.length > 0 ? p.dignities.join(', ') : '—';
    const speed =
      p.point === 'part_of_fortune'
        ? '—'
        : `${p.speed_longitude >= 0 ? '+' : ''}${p.speed_longitude.toFixed(4)}`;
    if (chart.time.unknown_time) {
      lines.push(`| ${p.name} | ${p.formatted_position} | ${motion} | ${dignity} | ${speed} |`);
    } else {
      lines.push(
        `| ${p.name} | ${p.formatted_position} | ${p.house ?? '—'} | ${motion} | ${dignity} | ${speed} |`,
      );
    }
  }

  if (chart.angles && chart.houses) {
    lines.push(
      '',
      '## Angles & House Cusps',
      '',
      `- **Ascendant (ASC):** ${chart.angles.ascendant.formatted_position}`,
      `- **Midheaven (MC):** ${chart.angles.midheaven.formatted_position}`,
      `- **Descendant (DSC):** ${chart.angles.descendant.formatted_position}`,
      `- **Imum Coeli (IC):** ${chart.angles.imum_coeli.formatted_position}`,
      `- **Vertex:** ${chart.angles.vertex.formatted_position}`,
      '',
    );
    chart.houses.cusps_zodiac.forEach((z, idx) => {
      lines.push(
        `- **House ${idx + 1}:** ${String(z.degree).padStart(2, '0')}° ${z.sign} ${String(
          z.minute,
        ).padStart(2, '0')}' ${String(Math.round(z.second) % 60).padStart(2, '0')}"`,
      );
    });
  }

  lines.push(
    '',
    `## Aspect Matrix (${chart.aspects.length} Aspects)`,
    '',
    '| Body A | Aspect | Body B | Orb | Motion |',
    '|--------|--------|--------|-----|--------|',
  );
  for (const asp of chart.aspects) {
    lines.push(
      `| ${asp.body_a} | ${asp.aspect} | ${asp.body_b} | ${asp.orb.toFixed(2)}° | ${asp.motion} |`,
    );
  }

  if (overlays?.transits) {
    const tr = overlays.transits;
    lines.push(
      '',
      `## Planetary Transits (${tr.transit_time.local_datetime} ${tr.transit_time.timezone})`,
      '',
      `- **UTC:** ${tr.transit_time.utc_timestamp} | **Active Aspects:** ${tr.aspects.length} | **Peak (<= 1.0°):** ${tr.peak_aspect_count}`,
      '',
      '| Transit Body | Position | Natal House | Motion |',
      '|--------------|----------|-------------|--------|',
    );
    for (const tp of tr.transit_placements) {
      lines.push(
        `| ${tp.name} | ${tp.formatted_position} | ${tp.natal_house ?? '—'} | ${tp.is_retrograde ? 'Retrograde' : tp.motion} |`,
      );
    }
    if (tr.aspects.length > 0) {
      lines.push('', '| Transit | Aspect | Natal | Orb | Motion |', '|---------|--------|-------|-----|--------|');
      for (const a of tr.aspects) {
        lines.push(`| ${a.transit_body} | ${a.aspect} | ${a.natal_point} | ${a.orb.toFixed(2)}° | ${a.motion} |`);
      }
    }
  }

  if (overlays?.synastry) {
    const syn = overlays.synastry;
    lines.push(
      '',
      `## Synastry Comparison (${syn.label_a} ↔ ${syn.label_b})`,
      '',
      `- **Cross-Aspects:** ${syn.summary.total_aspects} | **Tight (<= 1.5°):** ${syn.summary.tight_contacts} | **Double-Whammies:** ${syn.summary.double_whammy_count}`,
      '',
    );
    if (syn.double_whammies.length > 0) {
      lines.push('### Mutual Double-Whammies', '');
      for (const dw of syn.double_whammies) {
        lines.push(
          `- **${dw.body_x} ↔ ${dw.body_y}:** ${dw.a_x_to_b_y_aspect} (${dw.a_x_to_b_y_orb.toFixed(2)}°) & ${dw.a_y_to_b_x_aspect} (${dw.a_y_to_b_x_orb.toFixed(2)}°)`,
        );
      }
      lines.push('');
    }
    lines.push(`| ${syn.label_a} | Aspect | ${syn.label_b} | Orb | Nature |`, '|---|---|---|---|---|');
    for (const a of syn.aspects) {
      lines.push(`| ${a.point_a} | ${a.aspect} | ${a.point_b} | ${a.orb.toFixed(2)}° | ${a.nature} |`);
    }
  }

  if (overlays?.progressions) {
    const pr = overlays.progressions;
    lines.push(
      '',
      `## Secondary Progressions (Age ${pr.age_years.toFixed(2)} yrs · ${pr.target_time.local_datetime})`,
      '',
      `- **Lunation Phase:** ${pr.lunar_phase.label} (${pr.lunar_phase.elongation_degrees.toFixed(1)}°)`,
      `- **Sign Shifts:** ${pr.sign_change_count} | **Station Reversals:** ${pr.motion_change_count} | **Peak (<= 0.5°):** ${pr.exact_peak_count}`,
    );
    if (pr.progressed_angles) {
      lines.push(
        `- **Progressed ASC:** ${pr.progressed_angles.ascendant.formatted_position} | **Progressed MC:** ${pr.progressed_angles.midheaven.formatted_position}`,
      );
    }
    lines.push('', '| Progressed Body | Position | Natal H | Prog H | Shifts |', '|-----------------|----------|---------|--------|--------|');
    for (const pp of pr.placements) {
      const tags = [
        pp.sign_changed ? 'Sign Shift' : '',
        pp.motion_changed ? 'Station Reversal' : '',
        pp.is_retrograde ? 'Rx' : '',
      ]
        .filter(Boolean)
        .join(', ');
      lines.push(
        `| ${pp.name} | ${pp.formatted_position} | ${pp.natal_house ?? '—'} | ${pp.progressed_house ?? '—'} | ${tags || '—'} |`,
      );
    }
  }

  if (overlays?.solarReturn) {
    const sr = overlays.solarReturn;
    lines.push(
      '',
      `## Solar Return ${sr.return_year} (${sr.solar_return.time.utc_timestamp})`,
      '',
      `- **Local Return:** ${sr.solar_return.time.local_datetime} (${sr.solar_return.time.timezone}) | **Sun Residual:** ${sr.sun_convergence_arcsec.toFixed(5)}" | **Relocated:** ${sr.is_relocated ? 'Yes' : 'No'}`,
    );
    if (sr.solar_return.angles) {
      lines.push(
        `- **SR ASC:** ${sr.solar_return.angles.ascendant.formatted_position}${sr.sr_asc_in_natal_house ? ` (Natal H${sr.sr_asc_in_natal_house})` : ''} | **SR MC:** ${sr.solar_return.angles.midheaven.formatted_position}`,
      );
    }
    lines.push('', '| SR Body | Position | SR House |', '|---------|----------|----------|');
    for (const p of sr.solar_return.placements) {
      lines.push(`| ${p.name} | ${p.formatted_position} | ${p.house ?? '—'} |`);
    }
  }

  if (overlays?.composite) {
    const comp = overlays.composite;
    lines.push(
      '',
      `## Composite (Midpoint) Chart (${comp.label_a} + ${comp.label_b})`,
      '',
      `- **Reference Latitude:** ${comp.reference_latitude.toFixed(2)}° | **Aspects:** ${comp.chart.aspects.length}`,
      '',
      '| Composite Body | Position | House | Dignity |',
      '|----------------|----------|-------|---------|',
    );
    for (const p of comp.chart.placements) {
      lines.push(
        `| ${p.name} | ${p.formatted_position} | ${p.house ?? '—'} | ${p.dignities.join(', ') || '—'} |`,
      );
    }
  }

  const populatedSections = interpretationSections.filter((s) => s.text.trim().length > 0);
  if (populatedSections.length > 0) {
    lines.push('', '## Local AI Chart Interpretation', '');
    for (const sec of populatedSections) {
      lines.push(`### ${sec.title}`, '', sec.text.trim(), '');
    }
  }

  const qaEntries = (overlays?.qaMessages ?? []).filter((m) => m.content.trim().length > 0);
  if (qaEntries.length > 0) {
    lines.push('', '## Chart Q&A Transcript', '');
    let qNum = 0;
    for (const msg of qaEntries) {
      if (msg.role === 'user') {
        qNum += 1;
        const focusNote = msg.focusLabel ? ` _(${msg.focusLabel})_` : '';
        lines.push(`### Q${qNum}: ${msg.content.trim()}${focusNote}`, '');
      } else {
        lines.push(msg.content.trim(), '');
      }
    }
  }

  lines.push(
    '',
    '---',
    '_Calculated deterministically via Natalis (Swiss Ephemeris DE441, AGPL-3.0-or-later). City coordinates from GeoNames (CC-BY 4.0)._',
    '',
  );
  return lines.join('\n');
}

export function downloadReportMarkdown(
  chart: NatalChart,
  interpretationSections: ReadonlyArray<{ title: string; text: string }>,
  overlays?: ReportOverlays,
): void {
  const md = buildMarkdownReport(chart, interpretationSections, overlays);
  const blob = new Blob([md], { type: 'text/markdown;charset=utf-8' });
  triggerDownload(blob, `natalis-report-${safeSlug(chart.time.local_datetime)}.md`);
}
