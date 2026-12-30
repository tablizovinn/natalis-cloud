// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pure chart-aware context builders and dynamic suggestion chip generators for grounded Q&A.
//! Zero hardcoded signs: every focus label and starter chip derives strictly from the active
//! deterministic Rust chart JSON and strictly omits ASC/House/Ruler chips in Unknown Birth Time mode.

import type {
  AskEngine,
  AskFocusContext,
  AskSuggestionChip,
  AspectPattern,
  CompositeChart,
  NatalChart,
  ProgressedChart,
  SectionDescriptor,
  SolarReturnChart,
  SynastryChart,
  TransitChart,
} from '../types/chart';
import { ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';

export const ENGINE_LABELS: Record<AskEngine, string> = {
  natal: 'Natal Chart',
  transits: 'Transits',
  synastry: 'Synastry',
  progressions: 'Progressions',
  solar_return: 'Solar Return',
  composite: 'Composite',
};

function cap(s: string): string {
  return s.length > 0 ? s[0]!.toUpperCase() + s.slice(1) : s;
}

function prettyName(s: string): string {
  return s.split('_').map(cap).join(' ');
}

function describePattern(pattern: AspectPattern): { label: string; question: string } {
  switch (pattern.kind) {
    case 'stellium': {
      const signLabel = pattern.sign ? cap(pattern.sign) : 'Cross-Sign';
      return {
        label: `${signLabel} Stellium`,
        question: `Break down my ${signLabel} Stellium (${pattern.members.map(prettyName).join(', ')}) over ${pattern.span_degrees.toFixed(1)}°—strengths, blind spots, and shadow dynamics.`,
      };
    }
    case 't_square': {
      const apex = prettyName(pattern.apex);
      const pair = pattern.opposition_pair.map(prettyName).join('–');
      return {
        label: `${apex} T-Square`,
        question: `Analyze my T-Square with apex ${apex} and opposition ${pair}—where does the core tension erupt and how do I master it?`,
      };
    }
    case 'grand_trine': {
      const el = pattern.element ? cap(pattern.element) : 'Elemental';
      return {
        label: `${el} Grand Trine`,
        question: `Interpret my ${el} Grand Trine (${pattern.members.map(prettyName).join(', ')})—both natural gifts and inertia traps.`,
      };
    }
    case 'grand_cross':
      return {
        label: 'Grand Cross',
        question: `Dissect my Grand Cross (${pattern.members.map(prettyName).join(', ')}) directly—what central life conflict defines it?`,
      };
    case 'yod': {
      const apex = prettyName(pattern.apex);
      return {
        label: `${apex} Yod`,
        question: `Explain my Yod pointing at apex ${apex} (base ${pattern.sextile_base.map(prettyName).join(' & ')}) without softening the pressure.`,
      };
    }
  }
}

/**
 * Produce a deterministic identity key for the active chart/overlay so recalculating birth data
 * or switching engines resets the Q&A thread cleanly instead of mixing stale context.
 */
export function buildChartIdentityKey(engine: AskEngine, data: unknown): string {
  if (!data || typeof data !== 'object') return `${engine}:none`;
  switch (engine) {
    case 'natal': {
      const c = data as NatalChart;
      return `natal:${c.time.utc_timestamp}:${c.meta.zodiac_mode}:${c.meta.effective_house_system ?? 'none'}:${c.time.unknown_time}:${c.meta.latitude.toFixed(4)}:${c.meta.longitude.toFixed(4)}`;
    }
    case 'transits': {
      const t = data as TransitChart;
      return `transits:${t.natal.time.utc_timestamp}:${t.transit_time.utc_timestamp}:${t.natal.meta.zodiac_mode}:${t.natal.time.unknown_time}`;
    }
    case 'synastry': {
      const s = data as SynastryChart;
      return `synastry:${s.label_a}:${s.chart_a.time.utc_timestamp}:${s.chart_a.time.unknown_time}:${s.label_b}:${s.chart_b.time.utc_timestamp}:${s.chart_b.time.unknown_time}:${s.chart_a.meta.zodiac_mode}`;
    }
    case 'progressions': {
      const p = data as ProgressedChart;
      return `progressions:${p.natal.time.utc_timestamp}:${p.target_time.utc_timestamp}:${p.natal.meta.zodiac_mode}:${p.natal.time.unknown_time}`;
    }
    case 'solar_return': {
      const sr = data as SolarReturnChart;
      return `solar_return:${sr.natal.time.utc_timestamp}:${sr.return_year}:${sr.solar_return.time.utc_timestamp}:${sr.solar_return.meta.latitude.toFixed(4)}:${sr.solar_return.meta.longitude.toFixed(4)}`;
    }
    case 'composite': {
      const comp = data as CompositeChart;
      return `composite:${comp.label_a}:${comp.label_b}:${comp.chart.time.utc_timestamp}:${comp.chart.meta.zodiac_mode}:${comp.chart.time.unknown_time}:${comp.reference_latitude.toFixed(2)}`;
    }
  }
}

/**
 * Build a scoped Focus Pill payload when the user clicks one of the summary stat cards.
 * Returns `null` for `rising` when birth time is unknown (FR-005).
 */
export function buildStatFocus(
  kind: 'sun' | 'moon' | 'rising' | 'tightest_aspect',
  chart: NatalChart,
): AskFocusContext | null {
  switch (kind) {
    case 'sun': {
      const sun = chart.placements.find((p) => p.point === 'sun');
      if (!sun) return null;
      const housePart = sun.house != null ? `, House ${sun.house}` : '';
      const digPart = sun.dignities.length > 0 ? `, Dignity: ${sun.dignities.join(', ')}` : '';
      return {
        label: `Sun · ${POINT_GLYPHS.sun} ${sun.formatted_position}`,
        payload_key: 'placements.sun',
        summary: `Sun at ${sun.formatted_position}${housePart}${digPart}.`,
      };
    }
    case 'moon': {
      const moon = chart.placements.find((p) => p.point === 'moon');
      if (!moon) return null;
      const housePart = moon.house != null ? `, House ${moon.house}` : '';
      const digPart = moon.dignities.length > 0 ? `, Dignity: ${moon.dignities.join(', ')}` : '';
      const uncertainty = chart.time.unknown_time
        ? ' Unknown birth time: Moon carries a ±6.5° daily uncertainty range.'
        : '';
      return {
        label: `Moon · ${POINT_GLYPHS.moon} ${moon.formatted_position}`,
        payload_key: 'placements.moon',
        summary: `Moon at ${moon.formatted_position}${housePart}${digPart}.${uncertainty}`,
      };
    }
    case 'rising': {
      if (!chart.angles || chart.time.unknown_time) return null;
      const rulerPart = chart.chart_ruler
        ? ` Chart Ruler: ${prettyName(chart.chart_ruler.traditional)}${
            chart.chart_ruler.modern !== chart.chart_ruler.traditional
              ? ` / ${prettyName(chart.chart_ruler.modern)}`
              : ''
          }.`
        : '';
      return {
        label: `Rising · ASC ${chart.angles.ascendant.formatted_position}`,
        payload_key: 'angles.ascendant',
        summary: `Ascendant at ${chart.angles.ascendant.formatted_position}, Midheaven at ${chart.angles.midheaven.formatted_position}.${rulerPart}`,
      };
    }
    case 'tightest_aspect': {
      const asp = chart.aspects[0];
      if (!asp) return null;
      const aName = prettyName(asp.body_a);
      const bName = prettyName(asp.body_b);
      const aspName = prettyName(asp.aspect);
      return {
        label: `Tightest Aspect · ${POINT_GLYPHS[asp.body_a]} ${ASPECT_GLYPHS[asp.aspect]} ${POINT_GLYPHS[asp.body_b]} (${asp.orb.toFixed(2)}°)`,
        payload_key: `aspects.${asp.body_a}_${asp.aspect}_${asp.body_b}`,
        summary: `${aName} ${aspName} ${bName} — orb ${asp.orb.toFixed(2)}°, ${asp.motion}, ${asp.nature.replace('_', ' ')}.`,
      };
    }
  }
}

/**
 * Build a scoped Focus Pill payload when clicking "Ask follow-up on this section ↗".
 */
export function buildSectionFocus(section: SectionDescriptor, sectionText: string): AskFocusContext {
  const num = String(section.index).padStart(2, '0');
  const trimmed = sectionText.trim().replace(/\s+/g, ' ');
  const snippet = trimmed.length > 360 ? `${trimmed.slice(0, 357)}…` : trimmed;
  return {
    label: `Section ${num} · ${section.title}`,
    payload_key: `section.${section.id}`,
    summary: snippet || `Follow-up scoped to report section ${num}: ${section.title}.`,
  };
}

/**
 * Generate 3–4 dynamic, chart-aware suggestion chips strictly from the active calculated JSON.
 * Never uses hardcoded static signs and strictly omits ASC/House/Ruler chips in Unknown Time mode.
 */
export function buildSuggestionChips(engine: AskEngine, data: unknown): AskSuggestionChip[] {
  if (!data || typeof data !== 'object') return [];

  switch (engine) {
    case 'natal':
      return buildNatalChips(data as NatalChart);
    case 'transits':
      return buildTransitChips(data as TransitChart);
    case 'synastry':
      return buildSynastryChips(data as SynastryChart);
    case 'progressions':
      return buildProgressionChips(data as ProgressedChart);
    case 'solar_return':
      return buildSolarReturnChips(data as SolarReturnChart);
    case 'composite':
      return buildCompositeChips(data as CompositeChart);
  }
}

function buildNatalChips(chart: NatalChart): AskSuggestionChip[] {
  const chips: AskSuggestionChip[] = [];
  const unknown = chart.time.unknown_time || !chart.angles;
  const sun = chart.placements.find((p) => p.point === 'sun');
  const moon = chart.placements.find((p) => p.point === 'moon');
  const tightest = chart.aspects[0];

  if (tightest) {
    const a = prettyName(tightest.body_a);
    const b = prettyName(tightest.body_b);
    const asp = prettyName(tightest.aspect);
    chips.push({
      id: 'natal-tightest',
      label: `Tightest: ${a} ${ASPECT_GLYPHS[tightest.aspect]} ${b}`,
      question: `Break down my tightest aspect—${a} ${asp} ${b} (${tightest.orb.toFixed(2)}° ${tightest.motion})—in direct, practical detail.`,
    });
  }

  const firstPattern = chart.patterns[0];
  if (firstPattern) {
    const pat = describePattern(firstPattern);
    chips.push({
      id: 'natal-pattern',
      label: pat.label,
      question: pat.question,
    });
  }

  if (!unknown && chart.chart_ruler && chart.angles) {
    const ruler = prettyName(chart.chart_ruler.traditional);
    const ascSign = cap(chart.chart_ruler.ascendant_sign);
    chips.push({
      id: 'natal-ruler',
      label: `Chart Ruler: ${ruler}`,
      question: `How does my Chart Ruler (${ruler} ruling ${ascSign} ASC at ${chart.angles.ascendant.formatted_position}) steer my life direction?`,
    });
  }

  if (unknown && sun && moon) {
    chips.push({
      id: 'natal-sun-moon',
      label: 'Sun & Moon Core Tension',
      question: `Synthesize my Sun (${sun.formatted_position}) and Moon (${moon.formatted_position}) core dynamic while accounting for the Moon's ±6.5° unknown-time range.`,
    });
  } else if (!unknown && moon && chart.angles) {
    chips.push({
      id: 'natal-moon-asc',
      label: 'Moon & ASC Synthesis',
      question: `Compare my inner emotional wiring (Moon ${moon.formatted_position}) against my outward persona (ASC ${chart.angles.ascendant.formatted_position}).`,
    });
  }

  const rxCount = chart.synthesis.retrograde_planets.length;
  if (chips.length < 4 && rxCount > 0) {
    const rxNames = chart.synthesis.retrograde_planets.slice(0, 3).map(prettyName).join(', ');
    chips.push({
      id: 'natal-rx',
      label: `Retrogrades (${rxCount})`,
      question: `What internalized pressures come from my retrograde planets (${rxNames})?`,
    });
  }

  if (chips.length < 4 && sun) {
    chips.push({
      id: 'natal-shadow',
      label: 'Core Shadow Traits',
      question: `Give me an unfiltered assessment of the sharpest shadow traits and blind spots shown in this chart data.`,
    });
  }

  return chips.slice(0, 4);
}

function buildTransitChips(transit: TransitChart): AskSuggestionChip[] {
  const chips: AskSuggestionChip[] = [];
  const peak = transit.aspects.find((a) => a.is_peak_intensity) ?? transit.aspects[0];
  if (peak) {
    const tName = prettyName(peak.transit_body);
    const nName = prettyName(peak.natal_point);
    chips.push({
      id: 'tr-peak',
      label: `Peak: T.${tName} ${ASPECT_GLYPHS[peak.aspect]} N.${nName}`,
      question: `Explain the exact impact of transiting ${tName} ${prettyName(peak.aspect)} natal ${nName} (${peak.orb.toFixed(2)}° ${peak.motion}).`,
    });
  }
  const hard = transit.aspects.find((a) => a.nature === 'challenging');
  if (hard && hard !== peak) {
    chips.push({
      id: 'tr-friction',
      label: `Friction: ${prettyName(hard.transit_body)} ${ASPECT_GLYPHS[hard.aspect]} ${prettyName(hard.natal_point)}`,
      question: `Where does transiting ${prettyName(hard.transit_body)} ${prettyName(hard.aspect)} natal ${prettyName(hard.natal_point)} (${hard.orb.toFixed(2)}°) create pressure right now?`,
    });
  }
  if (!transit.natal.time.unknown_time) {
    const outer = transit.transit_placements.find(
      (p) => (p.point === 'saturn' || p.point === 'pluto') && p.natal_house != null,
    );
    if (outer && outer.natal_house != null) {
      chips.push({
        id: 'tr-house',
        label: `T.${outer.name} in Natal H${outer.natal_house}`,
        question: `What concrete changes is transiting ${outer.name} (${outer.formatted_position}) forcing through my Natal House ${outer.natal_house}?`,
      });
    }
  }
  chips.push({
    id: 'tr-window',
    label: `Peak Windows (${transit.peak_aspect_count})`,
    question: `Summarize the most consequential active transit pressures on ${transit.transit_time.local_datetime.slice(0, 10)}—applying vs separating.`,
  });
  return chips.slice(0, 4);
}

function buildSynastryChips(syn: SynastryChart): AskSuggestionChip[] {
  const chips: AskSuggestionChip[] = [];
  const dw = syn.double_whammies[0];
  if (dw) {
    chips.push({
      id: 'syn-dw',
      label: `Double-Whammy: ${prettyName(dw.body_x)} ↔ ${prettyName(dw.body_y)}`,
      question: `Dissect the mutual ${prettyName(dw.body_x)}–${prettyName(dw.body_y)} double-whammy between ${syn.label_a} and ${syn.label_b}.`,
    });
  }
  const tight = syn.aspects[0];
  if (tight) {
    chips.push({
      id: 'syn-tight',
      label: `Tightest: ${prettyName(tight.point_a)} ${ASPECT_GLYPHS[tight.aspect]} ${prettyName(tight.point_b)}`,
      question: `Break down ${syn.label_a}'s ${prettyName(tight.point_a)} ${prettyName(tight.aspect)} ${syn.label_b}'s ${prettyName(tight.point_b)} (${tight.orb.toFixed(2)}°).`,
    });
  }
  if (syn.summary.challenging_count > 0) {
    chips.push({
      id: 'syn-fault',
      label: `Fault Lines (${syn.summary.challenging_count})`,
      question: `What are the sharpest conflict triggers and power struggles across the ${syn.summary.challenging_count} challenging cross-aspects?`,
    });
  }
  if (syn.b_in_a_houses && syn.a_in_b_houses) {
    chips.push({
      id: 'syn-overlays',
      label: 'House Overlay Dynamic',
      question: `Which mutual house overlays create the strongest pull or friction between ${syn.label_a} and ${syn.label_b}?`,
    });
  }
  return chips.slice(0, 4);
}

function buildProgressionChips(prog: ProgressedChart): AskSuggestionChip[] {
  const chips: AskSuggestionChip[] = [
    {
      id: 'prog-lunation',
      label: `Phase: ${prog.lunar_phase.label}`,
      question: `What does the ${prog.lunar_phase.label} progressed lunation phase (${prog.lunar_phase.elongation_degrees.toFixed(1)}°) demand of me at age ${prog.age_years.toFixed(1)}?`,
    },
  ];
  const peak = prog.aspects_to_natal[0];
  if (peak) {
    chips.push({
      id: 'prog-peak',
      label: `P.${prettyName(peak.progressed_point)} ${ASPECT_GLYPHS[peak.aspect]} N.${prettyName(peak.natal_point)}`,
      question: `Interpret progressed ${prettyName(peak.progressed_point)} ${prettyName(peak.aspect)} natal ${prettyName(peak.natal_point)} (${peak.orb.toFixed(2)}° ${peak.motion}).`,
    });
  }
  if (prog.sign_change_count > 0) {
    const shifted = prog.placements.find((p) => p.sign_changed);
    if (shifted) {
      chips.push({
        id: 'prog-shift',
        label: `Sign Shift: P.${shifted.name}`,
        question: `How has progressed ${shifted.name}'s shift to ${shifted.formatted_position} altered my internal priorities?`,
      });
    }
  }
  if (prog.motion_change_count > 0) {
    const rev = prog.placements.find((p) => p.motion_changed);
    if (rev) {
      chips.push({
        id: 'prog-rev',
        label: `Station Reversal: ${rev.name}`,
        question: `What does the direction reversal of progressed ${rev.name} (${rev.is_retrograde ? 'now retrograde' : 'now direct'}) signal?`,
      });
    }
  }
  return chips.slice(0, 4);
}

function buildSolarReturnChips(sr: SolarReturnChart): AskSuggestionChip[] {
  const chips: AskSuggestionChip[] = [];
  if (sr.sr_asc_in_natal_house != null && sr.solar_return.angles) {
    chips.push({
      id: 'sr-asc',
      label: `SR ASC in Natal H${sr.sr_asc_in_natal_house}`,
      question: `Explain the ${sr.return_year} annual theme set by SR Ascendant ${sr.solar_return.angles.ascendant.formatted_position} rising in Natal House ${sr.sr_asc_in_natal_house}.`,
    });
  }
  const srSun = sr.solar_return.placements.find((p) => p.point === 'sun');
  if (srSun) {
    const hText = srSun.house != null ? ` in SR House ${srSun.house}` : '';
    chips.push({
      id: 'sr-sun',
      label: `SR ${sr.return_year} Sun${srSun.house != null ? ` H${srSun.house}` : ''}`,
      question: `What is the central focus of Solar Return ${sr.return_year} with the Sun at ${srSun.formatted_position}${hText}?`,
    });
  }
  const tight = sr.aspects_to_natal[0];
  if (tight) {
    chips.push({
      id: 'sr-tight',
      label: `SR ${prettyName(tight.sr_point)} ${ASPECT_GLYPHS[tight.aspect]} N.${prettyName(tight.natal_point)}`,
      question: `Break down the tightest SR-to-Natal trigger: SR ${prettyName(tight.sr_point)} ${prettyName(tight.aspect)} Natal ${prettyName(tight.natal_point)} (${tight.orb.toFixed(2)}°).`,
    });
  }
  chips.push({
    id: 'sr-verdict',
    label: `${sr.return_year} Pressure Points`,
    question: `Give me an unfiltered forecast of the biggest breakthroughs and friction points in Solar Return ${sr.return_year}.`,
  });
  return chips.slice(0, 4);
}

function buildCompositeChips(comp: CompositeChart): AskSuggestionChip[] {
  const chips: AskSuggestionChip[] = [];
  const sun = comp.chart.placements.find((p) => p.point === 'sun');
  const moon = comp.chart.placements.find((p) => p.point === 'moon');
  if (sun) {
    chips.push({
      id: 'comp-sun',
      label: `Purpose: Comp Sun`,
      question: `What shared purpose does Composite Sun at ${sun.formatted_position}${sun.house != null ? ` (House ${sun.house})` : ''} define for ${comp.label_a} + ${comp.label_b}?`,
    });
  }
  if (moon) {
    chips.push({
      id: 'comp-moon',
      label: `Atmosphere: Comp Moon`,
      question: `Describe the daily emotional climate shown by Composite Moon at ${moon.formatted_position}${moon.house != null ? ` (House ${moon.house})` : ''}.`,
    });
  }
  const tight = comp.chart.aspects[0];
  if (tight) {
    chips.push({
      id: 'comp-aspect',
      label: `Comp ${prettyName(tight.body_a)} ${ASPECT_GLYPHS[tight.aspect]} ${prettyName(tight.body_b)}`,
      question: `Analyze the tightest Composite aspect: ${prettyName(tight.body_a)} ${prettyName(tight.aspect)} ${prettyName(tight.body_b)} (${tight.orb.toFixed(2)}°).`,
    });
  }
  chips.push({
    id: 'comp-staying',
    label: 'Fault Lines & Longevity',
    question: `Give a candid assessment of this relationship entity's core magnetic glue, fault lines, and staying power.`,
  });
  return chips.slice(0, 4);
}
