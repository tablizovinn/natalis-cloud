// SPDX-License-Identifier: AGPL-3.0-or-later

import type { AspectPattern, NatalChart } from '../types/chart';
import { ASPECT_COLORS, ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';

function capitalize(s: string): string {
  return s.length > 0 ? s[0]!.toUpperCase() + s.slice(1) : s;
}

function prettyPoint(p: string): string {
  return p.split('_').map(capitalize).join(' ');
}

function formatPatternTitle(pattern: AspectPattern): { title: string; detail: string } {
  switch (pattern.kind) {
    case 'stellium':
      return {
        title: pattern.sign ? `Stellium in ${capitalize(pattern.sign)}` : 'Cross-Sign Stellium',
        detail: `${pattern.members.map(prettyPoint).join(', ')} (${pattern.span_degrees.toFixed(1)}°)`,
      };
    case 'grand_trine':
      return {
        title: pattern.element
          ? `Grand Trine (${capitalize(pattern.element)})`
          : 'Grand Trine',
        detail: `${pattern.members.map(prettyPoint).join(' △ ')}`,
      };
    case 't_square':
      return {
        title: pattern.modality ? `T-Square (${capitalize(pattern.modality)})` : 'T-Square',
        detail: `Apex ${prettyPoint(pattern.apex)} · ${pattern.opposition_pair.map(prettyPoint).join(' ☍ ')}`,
      };
    case 'grand_cross':
      return {
        title: pattern.modality
          ? `Grand Cross (${capitalize(pattern.modality)})`
          : 'Grand Cross',
        detail: pattern.members.map(prettyPoint).join(' □ '),
      };
    case 'yod':
      return {
        title: 'Yod (Finger of God)',
        detail: `Apex ${prettyPoint(pattern.apex)} · ${pattern.sextile_base.map(prettyPoint).join(' ⚹ ')}`,
      };
  }
}

interface BalanceSummaryCardProps {
  chart: NatalChart;
  onOpenPatterns: () => void;
}

export function BalanceSummaryCard({ chart, onOpenPatterns }: BalanceSummaryCardProps) {
  const { elements, modalities, retrograde_planets } = chart.synthesis;

  return (
    <section className="card bento-subcard" aria-label="Balance, elements, and patterns summary">
      <div className="bento-card-head">
        <h3>Balance &amp; Elements</h3>
        <button type="button" className="btn-link-subtle no-print" onClick={onOpenPatterns}>
          Patterns ({chart.patterns.length}) →
        </button>
      </div>

      <div className="bento-balance-cols">
        <div>
          <span className="micro-heading">Elements</span>
          {(
            [
              { name: 'Fire', count: elements.fire_planets, color: '#f07167' },
              { name: 'Earth', count: elements.earth_planets, color: '#8ac926' },
              { name: 'Air', count: elements.air_planets, color: '#56cfe1' },
              { name: 'Water', count: elements.water_planets, color: '#729bff' },
            ] as const
          ).map((el) => (
            <div key={el.name} className="bar-row bar-row-compact">
              <span>{el.name}</span>
              <div className="bar-track" aria-hidden="true">
                <div
                  className="bar-fill"
                  style={{ width: `${el.count * 10}%`, backgroundColor: el.color }}
                />
              </div>
              <span className="mono">{el.count}</span>
            </div>
          ))}
        </div>

        <div>
          <span className="micro-heading">Modalities</span>
          {(
            [
              { name: 'Card', count: modalities.cardinal_planets, color: '#f5cb5c' },
              { name: 'Fixed', count: modalities.fixed_planets, color: '#ff8a5b' },
              { name: 'Mut', count: modalities.mutable_planets, color: '#b388ff' },
            ] as const
          ).map((mo) => (
            <div key={mo.name} className="bar-row bar-row-compact">
              <span>{mo.name}</span>
              <div className="bar-track" aria-hidden="true">
                <div
                  className="bar-fill"
                  style={{ width: `${mo.count * 10}%`, backgroundColor: mo.color }}
                />
              </div>
              <span className="mono">{mo.count}</span>
            </div>
          ))}
          {retrograde_planets.length > 0 && (
            <p className="muted mono" style={{ fontSize: '0.76rem', margin: '0.45rem 0 0' }}>
              ℞ {retrograde_planets.map(prettyPoint).join(', ')}
            </p>
          )}
        </div>
      </div>

      {chart.patterns.length > 0 && (
        <div className="bento-patterns-preview">
          <span className="micro-heading">Detected Patterns</span>
          <ul className="bento-pattern-list">
            {chart.patterns.slice(0, 3).map((pat, idx) => {
              const { title, detail } = formatPatternTitle(pat);
              return (
                <li key={idx}>
                  <strong>{title}</strong>
                  <span className="muted"> · {detail}</span>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </section>
  );
}

interface TopAspectsCardProps {
  chart: NatalChart;
  onOpenAspects: () => void;
}

export function TopAspectsCard({ chart, onOpenAspects }: TopAspectsCardProps) {
  const topAspects = chart.aspects.slice(0, 6);

  return (
    <section className="card bento-subcard" aria-label="Top tightest aspects">
      <div className="bento-card-head">
        <h3>Top Aspects</h3>
        <button type="button" className="btn-link-subtle no-print" onClick={onOpenAspects}>
          All {chart.aspects.length} →
        </button>
      </div>

      {topAspects.length === 0 ? (
        <p className="muted" style={{ margin: 0, fontSize: '0.86rem' }}>
          No aspects detected within configured orbs.
        </p>
      ) : (
        <ul className="top-aspects-list">
          {topAspects.map((asp, idx) => (
            <li key={`${asp.body_a}-${asp.body_b}-${asp.aspect}-${idx}`} className="top-aspect-row">
              <span className="top-aspect-pair">
                <span>
                  {POINT_GLYPHS[asp.body_a]} {prettyPoint(asp.body_a)}
                </span>
                <span
                  className="top-aspect-glyph"
                  style={{ color: ASPECT_COLORS[asp.nature] }}
                  title={prettyPoint(asp.aspect)}
                >
                  {ASPECT_GLYPHS[asp.aspect]}
                </span>
                <span>
                  {POINT_GLYPHS[asp.body_b]} {prettyPoint(asp.body_b)}
                </span>
              </span>
              <span className="mono muted top-aspect-orb">{asp.orb.toFixed(2)}°</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
