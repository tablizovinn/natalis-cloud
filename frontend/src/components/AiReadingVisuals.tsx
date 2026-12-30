// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useMemo, useState } from 'react';
import type {
  AskFocusContext,
  ChartAspect,
  EssentialDignity,
  NatalChart,
  SectionDescriptor,
  WheelHighlight,
  ZodiacSign,
} from '../types/chart';
import { buildAspectFocus, buildPlanetFocus } from '../utils/inlineRefs';
import { ASPECT_COLORS, ASPECT_GLYPHS, ELEMENT_COLORS, POINT_GLYPHS } from '../wheel/geometry';

const SIGN_ELEMENT: Readonly<Record<ZodiacSign, 'fire' | 'earth' | 'air' | 'water'>> = {
  aries: 'fire',
  taurus: 'earth',
  gemini: 'air',
  cancer: 'water',
  leo: 'fire',
  virgo: 'earth',
  libra: 'air',
  scorpio: 'water',
  sagittarius: 'fire',
  capricorn: 'earth',
  aquarius: 'air',
  pisces: 'water',
};

function cap(s: string): string {
  return s.length > 0 ? s[0]!.toUpperCase() + s.slice(1) : s;
}

function prettyName(s: string): string {
  return s.split('_').map(cap).join(' ');
}

function dignityClass(d: EssentialDignity): string {
  switch (d) {
    case 'domicile':
      return 'dignity-domicile';
    case 'exaltation':
      return 'dignity-exaltation';
    case 'detriment':
      return 'dignity-detriment';
    case 'fall':
      return 'dignity-fall';
    case 'peregrine':
      return 'dignity-peregrine';
  }
}

function stripMarkdownForSpeech(md: string): string {
  return md
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#*_`>~]+/g, '')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
}

export function ExecutiveSnapshotCard({ chart }: { chart: NatalChart }) {
  const unknown = chart.time.unknown_time || !chart.angles;
  const sun = chart.placements.find((p) => p.point === 'sun');
  const moon = chart.placements.find((p) => p.point === 'moon');
  const tightest = chart.aspects[0];

  const domElement = useMemo(() => {
    const el = chart.synthesis.elements;
    const pairs: Array<[string, number]> = [
      ['Fire', el.fire_weight],
      ['Earth', el.earth_weight],
      ['Air', el.air_weight],
      ['Water', el.water_weight],
    ];
    pairs.sort((a, b) => b[1] - a[1]);
    return pairs[0]?.[0] ?? 'Balanced';
  }, [chart.synthesis.elements]);

  const domModality = useMemo(() => {
    const mod = chart.synthesis.modalities;
    const pairs: Array<[string, number]> = [
      ['Cardinal', mod.cardinal_weight],
      ['Fixed', mod.fixed_weight],
      ['Mutable', mod.mutable_weight],
    ];
    pairs.sort((a, b) => b[1] - a[1]);
    return pairs[0]?.[0] ?? 'Balanced';
  }, [chart.synthesis.modalities]);

  const patternSummary = useMemo(() => {
    if (chart.patterns.length === 0) return 'No closed major patterns detected.';
    return chart.patterns
      .slice(0, 2)
      .map((pat) => {
        if (pat.kind === 'stellium') return `${pat.sign ? cap(pat.sign) : 'Cross-Sign'} Stellium`;
        if (pat.kind === 't_square') return `T-Square (apex ${prettyName(pat.apex)})`;
        if (pat.kind === 'grand_trine') return `${pat.element ? cap(pat.element) : ''} Grand Trine`.trim();
        if (pat.kind === 'grand_cross') return 'Grand Cross';
        return `Yod (apex ${prettyName(pat.apex)})`;
      })
      .join(' · ');
  }, [chart.patterns]);

  const rxCount = chart.synthesis.retrograde_planets.length;

  return (
    <div className="executive-snapshot" aria-label="Executive chart snapshot">
      <div className="snapshot-header">
        <span className="snapshot-badge">Executive Snapshot</span>
        <span className="muted mono snapshot-meta">
          {chart.placements.length} bodies · {chart.aspects.length} aspects
          {unknown ? ' · Solar Noon' : ''}
        </span>
      </div>
      <ul className="snapshot-bullets">
        <li>
          <strong>Core Signature:</strong>{' '}
          {sun ? `Sun ${sun.formatted_position}` : 'Sun'}
          {moon ? ` · Moon ${moon.formatted_position}${unknown ? ' (±6.5°)' : ''}` : ''}
          {!unknown && chart.angles ? ` · ASC ${chart.angles.ascendant.formatted_position}` : ' · No ASC/Houses'}
        </li>
        <li>
          <strong>Lead Contact &amp; Patterns:</strong>{' '}
          {tightest
            ? `${prettyName(tightest.body_a)} ${ASPECT_GLYPHS[tightest.aspect]} ${prettyName(tightest.body_b)} (${tightest.orb.toFixed(2)}° ${tightest.motion})`
            : 'No major aspects within orb'}
          {' — '}
          {patternSummary}
        </li>
        <li>
          <strong>Temperament:</strong> {domElement}-dominant, {domModality} drive
          {rxCount > 0 ? ` · ${rxCount} retrograde (${chart.synthesis.retrograde_planets.slice(0, 3).map(prettyName).join(', ')})` : ' · All planets direct'}
        </li>
      </ul>
    </div>
  );
}

interface PlacementsVisualGridProps {
  chart: NatalChart;
  onHover?: (hl: WheelHighlight | null) => void;
  onSelect?: (focus: AskFocusContext) => void;
}

export function PlacementsVisualGrid({ chart, onHover, onSelect }: PlacementsVisualGridProps) {
  const unknown = chart.time.unknown_time || !chart.angles;

  return (
    <div className="placements-visual-grid" aria-label="Planetary placement visual cards">
      {chart.placements.map((p) => {
        const element = SIGN_ELEMENT[p.zodiac.sign];
        const elColor = ELEMENT_COLORS[element];
        const focus = buildPlanetFocus(p.point, chart, 'stat');
        return (
          <button
            key={p.point}
            type="button"
            className="placement-card"
            onMouseEnter={() => onHover?.({ points: [p.point] })}
            onMouseLeave={() => onHover?.(null)}
            onFocus={() => onHover?.({ points: [p.point] })}
            onBlur={() => onHover?.(null)}
            onClick={() => {
              if (focus) onSelect?.(focus);
            }}
          >
            <div className="placement-card-top">
              <span className="placement-card-title">
                <span className="placement-glyph" aria-hidden="true">
                  {POINT_GLYPHS[p.point]}
                </span>
                <strong>{p.name}</strong>
                {p.is_retrograde && <span className="placement-rx-badge">Rx</span>}
              </span>
              <span
                className="element-dot"
                style={{ backgroundColor: elColor }}
                title={`${cap(element)} sign`}
                aria-hidden="true"
              />
            </div>

            <div className="placement-card-pos mono">{p.formatted_position}</div>

            <div className="placement-card-badges">
              {!unknown && p.house !== null && (
                <span className="pill pill-subtle placement-mini-pill">H{p.house}</span>
              )}
              {p.dignities.length > 0 &&
                p.dignities.map((dig) => (
                  <span
                    key={dig}
                    className={`pill placement-mini-pill ${dignityClass(dig)}`}
                  >
                    {cap(dig)}
                  </span>
                ))}
            </div>
          </button>
        );
      })}
    </div>
  );
}

export type AspectFilterKey = 'all' | 'tight' | 'hard' | 'soft' | 'applying' | 'separating';

const ASPECT_FILTERS: ReadonlyArray<{ id: AspectFilterKey; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'tight', label: 'Tightest ≤ 1°' },
  { id: 'hard', label: 'Hard' },
  { id: 'soft', label: 'Soft' },
  { id: 'applying', label: 'Applying' },
  { id: 'separating', label: 'Separating' },
];

interface AspectsVisualListProps {
  aspects: readonly ChartAspect[];
  onHover?: (hl: WheelHighlight | null) => void;
  onSelect?: (focus: AskFocusContext) => void;
}

export function AspectsVisualList({ aspects, onHover, onSelect }: AspectsVisualListProps) {
  const [filter, setFilter] = useState<AspectFilterKey>('all');

  const filtered = useMemo(() => {
    return aspects.filter((asp) => {
      switch (filter) {
        case 'tight':
          return asp.orb <= 1.0;
        case 'hard':
          return asp.nature === 'challenging';
        case 'soft':
          return asp.nature === 'harmonious';
        case 'applying':
          return asp.motion === 'applying' || asp.motion === 'exact';
        case 'separating':
          return asp.motion === 'separating';
        case 'all':
          return true;
      }
    });
  }, [aspects, filter]);

  return (
    <div className="aspects-visual-wrap" aria-label="Interactive aspect matrix">
      <div className="aspect-filter-bar no-print" role="group" aria-label="Filter aspects">
        {ASPECT_FILTERS.map((f) => (
          <button
            key={f.id}
            type="button"
            className={filter === f.id ? 'btn-chip btn-chip-active' : 'btn-chip'}
            aria-pressed={filter === f.id}
            onClick={() => setFilter(f.id)}
          >
            {f.label}
          </button>
        ))}
      </div>

      {filtered.length === 0 ? (
        <p className="muted" style={{ fontSize: '0.82rem', margin: '0.4rem 0' }}>
          No aspects match this filter.
        </p>
      ) : (
        <div className="aspects-visual-list">
          {filtered.map((asp) => {
            const intensity = asp.max_orb > 0 ? Math.max(0.08, Math.min(1, 1 - asp.orb / asp.max_orb)) : 1;
            const color = ASPECT_COLORS[asp.nature];
            return (
              <button
                key={`${asp.body_a}-${asp.body_b}-${asp.aspect}`}
                type="button"
                className="aspect-visual-row"
                onMouseEnter={() =>
                  onHover?.({ points: [asp.body_a, asp.body_b], aspectPair: [asp.body_a, asp.body_b] })
                }
                onMouseLeave={() => onHover?.(null)}
                onFocus={() =>
                  onHover?.({ points: [asp.body_a, asp.body_b], aspectPair: [asp.body_a, asp.body_b] })
                }
                onBlur={() => onHover?.(null)}
                onClick={() => onSelect?.(buildAspectFocus(asp))}
              >
                <div className="aspect-row-main">
                  <span className="aspect-row-pair">
                    <span className="mono" style={{ color }}>
                      {POINT_GLYPHS[asp.body_a]} {ASPECT_GLYPHS[asp.aspect]} {POINT_GLYPHS[asp.body_b]}
                    </span>
                    <strong>
                      {prettyName(asp.body_a)} {prettyName(asp.aspect)} {prettyName(asp.body_b)}
                    </strong>
                  </span>
                  <span className="aspect-row-meta mono">
                    <span>{asp.orb.toFixed(2)}°</span>
                    <span className="pill pill-subtle placement-mini-pill">{cap(asp.motion)}</span>
                  </span>
                </div>
                <div className="orb-meter-track" aria-hidden="true">
                  <div
                    className="orb-meter-fill"
                    style={{ width: `${Math.round(intensity * 100)}%`, backgroundColor: color }}
                  />
                </div>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

interface SectionUtilityFooterProps {
  section: SectionDescriptor;
  content: string;
  isStreaming: boolean;
  onRegenerate?: (sectionIndex: number) => void;
  onAskSection?: () => void;
  chartKey: string;
}

export function SectionUtilityFooter({
  section,
  content,
  isStreaming,
  onRegenerate,
  onAskSection,
  chartKey,
}: SectionUtilityFooterProps) {
  const [copied, setCopied] = useState(false);
  const [speaking, setSpeaking] = useState(false);

  const canSpeak = typeof window !== 'undefined' && 'speechSynthesis' in window;

  // Cancel TTS cleanly on unmount, section change, or chart change.
  useEffect(() => {
    return () => {
      if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
        window.speechSynthesis.cancel();
      }
      setSpeaking(false);
    };
  }, [section.id, chartKey]);

  const handleCopy = async () => {
    const md = `## ${section.index}. ${section.title}\n\n${content || '_Not yet generated._'}`;
    try {
      await navigator.clipboard.writeText(md);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      setCopied(false);
    }
  };

  const handleToggleSpeech = () => {
    if (!canSpeak) return;
    if (speaking) {
      window.speechSynthesis.cancel();
      setSpeaking(false);
      return;
    }
    const plain = stripMarkdownForSpeech(content);
    if (!plain) return;
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(plain);
    utterance.rate = 1.0;
    utterance.onend = () => setSpeaking(false);
    utterance.onerror = () => setSpeaking(false);
    setSpeaking(true);
    window.speechSynthesis.speak(utterance);
  };

  return (
    <div className="interp-section-footer section-utility-footer no-print">
      <div className="utility-btn-group">
        <button
          type="button"
          className="btn-chip utility-btn"
          disabled={!content}
          onClick={() => void handleCopy()}
        >
          {copied ? 'Copied ✓' : 'Copy Markdown'}
        </button>

        {onRegenerate && (
          <button
            type="button"
            className="btn-chip utility-btn"
            disabled={isStreaming}
            onClick={() => onRegenerate(section.index)}
          >
            Regenerate Section
          </button>
        )}

        {canSpeak && (
          <button
            type="button"
            className={`btn-chip utility-btn ${speaking ? 'btn-chip-active' : ''}`}
            disabled={!content}
            aria-pressed={speaking}
            onClick={handleToggleSpeech}
          >
            {speaking ? 'Stop Listen' : 'Listen'}
          </button>
        )}
      </div>

      {onAskSection && (
        <button
          type="button"
          className="btn-link-subtle section-followup-btn"
          onClick={onAskSection}
        >
          Ask about this section ↗
        </button>
      )}
    </div>
  );
}
