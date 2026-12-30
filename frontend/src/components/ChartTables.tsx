// SPDX-License-Identifier: AGPL-3.0-or-later

import type { AspectPattern, NatalChart } from '../types/chart';
import { ASPECT_COLORS, ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';

interface ChartTablesProps {
  chart: NatalChart;
  view?: 'all' | 'placements' | 'patterns' | 'aspects';
}

function formatPattern(pattern: AspectPattern): { title: string; detail: string } {
  switch (pattern.kind) {
    case 'stellium':
      return {
        title: pattern.sign ? `Stellium in ${capitalize(pattern.sign)}` : 'Cross-Sign Stellium',
        detail: `${pattern.members.map(prettyPoint).join(', ')} (span ${pattern.span_degrees.toFixed(2)}°)`,
      };
    case 'grand_trine':
      return {
        title: pattern.element
          ? `Grand Trine (${capitalize(pattern.element)})`
          : 'Grand Trine',
        detail: `${pattern.members.map(prettyPoint).join(' △ ')} (max orb ${pattern.max_orb.toFixed(2)}°)`,
      };
    case 't_square':
      return {
        title: pattern.modality
          ? `T-Square (${capitalize(pattern.modality)})`
          : 'T-Square',
        detail: `Apex: ${prettyPoint(pattern.apex)} · Opposition: ${pattern.opposition_pair
          .map(prettyPoint)
          .join(' ☍ ')} (max orb ${pattern.max_orb.toFixed(2)}°)`,
      };
    case 'grand_cross':
      return {
        title: pattern.modality
          ? `Grand Cross (${capitalize(pattern.modality)})`
          : 'Grand Cross',
        detail: `${pattern.members.map(prettyPoint).join(' □ ')} (max orb ${pattern.max_orb.toFixed(2)}°)`,
      };
    case 'yod':
      return {
        title: 'Yod (Finger of God)',
        detail: `Apex: ${prettyPoint(pattern.apex)} · Base: ${pattern.sextile_base
          .map(prettyPoint)
          .join(' ⚹ ')} (max orb ${pattern.max_orb.toFixed(2)}°)`,
      };
  }
}

function prettyPoint(p: string): string {
  return p
    .split('_')
    .map(capitalize)
    .join(' ');
}

function capitalize(s: string): string {
  return s.length > 0 ? s[0]!.toUpperCase() + s.slice(1) : s;
}

export function ChartTables({ chart, view = 'all' }: ChartTablesProps) {
  const { elements, modalities } = chart.synthesis;
  const showMeta = view === 'all' || view === 'placements';
  const showPlacements = view === 'all' || view === 'placements';
  const showPatterns = view === 'all' || view === 'patterns';
  const showAspects = view === 'all' || view === 'aspects';

  return (
    <div className="tables-stack">
      {/* Metadata & Astronomical Time Header */}
      {showMeta && (
        <section className="card meta-strip" aria-label="Astronomical calculation summary">
        <div>
          <span className="meta-label">Local Time</span>
          <span className="mono">
            {chart.time.local_datetime} ({chart.time.utc_offset_formatted}{' '}
            {chart.time.tz_abbreviation})
          </span>
        </div>
        <div>
          <span className="meta-label">UTC &amp; Julian Day</span>
          <span className="mono">
            {chart.time.utc_timestamp} · JD {chart.time.julian_day_ut.toFixed(6)}
          </span>
        </div>
        <div>
          <span className="meta-label">Zodiac &amp; Houses</span>
          <span className="mono">
            {chart.meta.zodiac_mode === 'tropical'
              ? 'Tropical'
              : `Sidereal Lahiri (${chart.meta.ayanamsa_degrees?.toFixed(4) ?? '—'}°)`}
            {' · '}
            {chart.meta.effective_house_system
              ? prettyPoint(chart.meta.effective_house_system)
              : 'Omitted (Unknown Time)'}
          </span>
        </div>
        {chart.chart_ruler && (
          <div>
            <span className="meta-label">Chart Ruler ({capitalize(chart.chart_ruler.ascendant_sign)} ASC)</span>
            <span className="mono">
              {chart.chart_ruler.traditional === chart.chart_ruler.modern
                ? prettyPoint(chart.chart_ruler.traditional)
                : `Traditional: ${prettyPoint(chart.chart_ruler.traditional)} / Modern: ${prettyPoint(
                    chart.chart_ruler.modern,
                  )}`}
            </span>
          </div>
        )}
      </section>
      )}

      {/* Structured Warnings (Unknown Birth Time, Arctic Fallback, DST Disambiguation) */}
      {showMeta && chart.warnings.length > 0 && (
        <div className="warnings-stack">
          {chart.warnings.map((w, idx) => {
            if (w.category === 'time' && w.code === 'unknown_birth_time') {
              return (
                <div key={idx} className="alert alert-info" role="status">
                  <strong>Unknown Birth Time Mode:</strong> Calculated at {w.defaulted_local_time}{' '}
                  local noon. Ascendant, Midheaven, Houses, and Part of Fortune are omitted. Moon
                  longitude carries a {w.moon_uncertainty_degrees} daily range.
                </div>
              );
            }
            if (w.category === 'house' && w.code === 'high_latitude_fallback') {
              return (
                <div key={idx} className="alert alert-warning" role="status">
                  <strong>High-Latitude House Fallback:</strong> {prettyPoint(w.requested)} is
                  undefined at latitude {w.latitude.toFixed(2)}° (|lat| ≥ 66.5°); automatically
                  calculated using <strong>{prettyPoint(w.effective)}</strong> houses.
                </div>
              );
            }
            if (w.category === 'time' && w.code === 'dst_fold_disambiguated') {
              return (
                <div key={idx} className="alert alert-info" role="status">
                  <strong>DST Fall-Back Disambiguated:</strong> Resolved using the{' '}
                  <strong>{w.chosen}</strong> occurrence.
                </div>
              );
            }
            return null;
          })}
        </div>
      )}

      {/* Placements Table */}
      {showPlacements && (
        <section className="card" aria-label="Planetary placements table">
        <h3>Planetary &amp; Point Placements</h3>
        <div className="table-scroll">
          <table className="data-table">
            <thead>
              <tr>
                <th scope="col">Body</th>
                <th scope="col">Position</th>
                <th scope="col">Motion</th>
                {!chart.time.unknown_time && <th scope="col">House</th>}
                <th scope="col">Dignity</th>
                <th scope="col">Speed (°/d)</th>
              </tr>
            </thead>
            <tbody>
              {chart.placements.map((p) => (
                <tr key={p.point}>
                  <td>
                    <span className="glyph-cell" aria-hidden="true">
                      {POINT_GLYPHS[p.point]}
                    </span>{' '}
                    {p.name}
                  </td>
                  <td className="mono">{p.formatted_position}</td>
                  <td>
                    {p.is_retrograde ? (
                      <span className="pill pill-danger">Retrograde</span>
                    ) : p.motion === 'stationary' ? (
                      <span className="pill pill-warning">Stationary</span>
                    ) : (
                      <span className="muted">Direct</span>
                    )}
                  </td>
                  {!chart.time.unknown_time && (
                    <td className="mono">{p.house !== null ? `House ${p.house}` : '—'}</td>
                  )}
                  <td>
                    {p.dignities.length > 0
                      ? p.dignities.map(capitalize).join(', ')
                      : '—'}
                  </td>
                  <td className="mono">
                    {p.point === 'part_of_fortune'
                      ? '—'
                      : `${p.speed_longitude >= 0 ? '+' : ''}${p.speed_longitude.toFixed(4)}`}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
      )}

      {/* House Cusps & Angles (omitted when unknown_time = true, FR-005) */}
      {showPlacements && chart.houses && chart.angles && (
        <section className="card" aria-label="House cusps and angles">
          <h3>
            House Cusps ({prettyPoint(chart.houses.effective_system)}) &amp; Angles
          </h3>
          <div className="angles-bar mono">
            <span>ASC {chart.angles.ascendant.formatted_position}</span>
            <span>MC {chart.angles.midheaven.formatted_position}</span>
            <span>DSC {chart.angles.descendant.formatted_position}</span>
            <span>IC {chart.angles.imum_coeli.formatted_position}</span>
            <span>VTX {chart.angles.vertex.formatted_position}</span>
          </div>
          <div className="cusps-grid">
            {chart.houses.cusps_zodiac.map((z, idx) => (
              <div key={idx} className="cusp-cell">
                <span className="muted">House {idx + 1}</span>
                <span className="mono">
                  {String(z.degree).padStart(2, '0')}° {capitalize(z.sign).slice(0, 3)}{' '}
                  {String(z.minute).padStart(2, '0')}&apos;{' '}
                  {String(Math.round(z.second) % 60).padStart(2, '0')}&quot;
                </span>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Synthesis: Elements, Modalities & Geometric Aspect Patterns */}
      {showPatterns && (
        <section className="card" aria-label="Chart synthesis and aspect patterns">
        <h3>Balance &amp; Geometric Patterns</h3>
        <div className="balance-grid">
          <div>
            <h4>Elements (10 Planets)</h4>
            {(
              [
                { name: 'Fire', count: elements.fire_planets, color: '#f07167' },
                { name: 'Earth', count: elements.earth_planets, color: '#8ac926' },
                { name: 'Air', count: elements.air_planets, color: '#56cfe1' },
                { name: 'Water', count: elements.water_planets, color: '#729bff' },
              ] as const
            ).map((el) => (
              <div key={el.name} className="bar-row">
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
            <h4>Modalities (10 Planets)</h4>
            {(
              [
                { name: 'Cardinal', count: modalities.cardinal_planets, color: '#f5cb5c' },
                { name: 'Fixed', count: modalities.fixed_planets, color: '#ff8a5b' },
                { name: 'Mutable', count: modalities.mutable_planets, color: '#b388ff' },
              ] as const
            ).map((mo) => (
              <div key={mo.name} className="bar-row">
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
          </div>
        </div>

        <div className="patterns-block">
          <h4>Detected Aspect Patterns ({chart.patterns.length})</h4>
          {chart.patterns.length === 0 ? (
            <p className="muted">No closed geometric patterns (Stellium, Grand Trine, T-Square, Grand Cross, Yod) detected within configured orbs.</p>
          ) : (
            <ul className="pattern-list">
              {chart.patterns.map((pat, idx) => {
                const { title, detail } = formatPattern(pat);
                return (
                  <li key={idx} className="pattern-item">
                    <strong>{title}:</strong> {detail}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </section>
      )}

      {/* Complete Aspect Matrix */}
      {showAspects && (
        <section className="card" aria-label="Complete aspect matrix">
        <h3>Aspect Matrix ({chart.aspects.length} Aspects — Tightest Orb First)</h3>
        <div className="table-scroll">
          <table className="data-table">
            <thead>
              <tr>
                <th scope="col">Body A</th>
                <th scope="col">Aspect</th>
                <th scope="col">Body B</th>
                <th scope="col">Orb</th>
                <th scope="col">Motion</th>
              </tr>
            </thead>
            <tbody>
              {chart.aspects.map((asp, idx) => (
                <tr key={`${asp.body_a}-${asp.body_b}-${asp.aspect}-${idx}`}>
                  <td>
                    {POINT_GLYPHS[asp.body_a]} {prettyPoint(asp.body_a)}
                  </td>
                  <td>
                    <span style={{ color: ASPECT_COLORS[asp.nature], fontWeight: 600 }}>
                      {ASPECT_GLYPHS[asp.aspect]} {prettyPoint(asp.aspect)}
                    </span>
                  </td>
                  <td>
                    {POINT_GLYPHS[asp.body_b]} {prettyPoint(asp.body_b)}
                  </td>
                  <td className="mono">{asp.orb.toFixed(2)}°</td>
                  <td>{capitalize(asp.motion)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
      )}
    </div>
  );
}
