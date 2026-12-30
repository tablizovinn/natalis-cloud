// SPDX-License-Identifier: AGPL-3.0-or-later

import { useMemo, useState } from 'react';
import type {
  ChartAspect,
  ChartPlacement,
  ChartPoint,
  NatalChart,
  ProgressedAspect,
  ProgressedChart,
  ProgressedPlacement,
  SolarReturnAspect,
  SolarReturnChart,
  SynastryAspect,
  SynastryChart,
  TransitAspect,
  TransitChart,
  TransitPlacement,
  WheelHighlight,
} from '../types/chart';
import {
  ASPECT_COLORS,
  ASPECT_GLYPHS,
  ELEMENT_COLORS,
  POINT_GLYPHS,
  ZODIAC_SIGNS,
  describeZodiacWedge,
  eclipticToSvg,
  normalizeDeg,
  resolveGlyphAngles,
} from '../wheel/geometry';

interface NatalWheelProps {
  chart: NatalChart;
  transits?: TransitChart | null;
  synastry?: SynastryChart | null;
  progressions?: ProgressedChart | null;
  solarReturn?: SolarReturnChart | null;
  svgId?: string;
  compact?: boolean;
  externalHighlight?: WheelHighlight | null;
  onSelectPoint?: (point: ChartPoint) => void;
}

type SelectedTarget =
  | { ring: 'natal'; point: ChartPoint }
  | { ring: 'transit'; point: ChartPoint }
  | { ring: 'synastry'; point: ChartPoint }
  | { ring: 'progressed'; point: ChartPoint }
  | { ring: 'solar_return'; point: ChartPoint };

const R_OUTER = 312;
const R_ZODIAC_INNER = 264;
const R_TICK_OUTER = 264;
const R_TICK_MAJOR = 252;
const R_TICK_MINOR = 258;
const R_GLYPH = 224;
const R_HOUSE_LABEL = 176;
const R_ASPECT_RING = 158;
const R_OUTER_TICK_OUTER = 323;
const R_OUTER_GLYPH = 345;
const R_OUTER_RIM = 370;

export function NatalWheel({
  chart,
  transits = null,
  synastry = null,
  progressions = null,
  solarReturn = null,
  svgId = 'natalis-chart-wheel',
  compact = false,
  externalHighlight = null,
  onSelectPoint,
}: NatalWheelProps) {
  const [hovered, setHovered] = useState<SelectedTarget | null>(null);
  const [pinned, setPinned] = useState<SelectedTarget | null>(null);
  const [aspectMode, setAspectMode] = useState<'overlay' | 'natal'>('overlay');

  const activeSr = solarReturn;
  const activeProgressed = activeSr ? null : progressions;
  const activeSynastry = activeSr || activeProgressed ? null : synastry;
  const activeTransits = activeSr || activeProgressed || activeSynastry ? null : transits;
  const isBiWheel =
    activeSr !== null ||
    activeProgressed !== null ||
    activeSynastry !== null ||
    activeTransits !== null;
  const showOverlayAspects = isBiWheel && aspectMode === 'overlay';

  const size = isBiWheel ? 780 : 680;
  const cx = size / 2;
  const cy = size / 2;

  const activeSelection = pinned ?? hovered;
  const extPoints = externalHighlight?.points ?? [];
  const extPair = externalHighlight?.aspectPair ?? null;
  const hasAnyFocus = activeSelection !== null || extPoints.length > 0 || extPair !== null;
  const isPointPulsing = (pt: ChartPoint) =>
    extPoints.includes(pt) || (extPair !== null && (extPair[0] === pt || extPair[1] === pt));
  const isAspectPairMatch = (a: ChartPoint, b: ChartPoint) =>
    extPair !== null &&
    ((a === extPair[0] && b === extPair[1]) || (a === extPair[1] && b === extPair[0]));
  const originLon = chart.angles ? chart.angles.ascendant.longitude : 0;

  const placementMap = useMemo(() => {
    const m = new Map<ChartPoint, ChartPlacement>();
    for (const p of chart.placements) {
      m.set(p.point, p);
    }
    return m;
  }, [chart.placements]);

  const transitMap = useMemo(() => {
    const m = new Map<ChartPoint, TransitPlacement>();
    if (activeTransits) {
      for (const tp of activeTransits.transit_placements) {
        m.set(tp.point, tp);
      }
    }
    return m;
  }, [activeTransits]);

  const synastryPlacementMap = useMemo(() => {
    const m = new Map<ChartPoint, ChartPlacement>();
    if (activeSynastry) {
      for (const p of activeSynastry.chart_b.placements) {
        m.set(p.point, p);
      }
    }
    return m;
  }, [activeSynastry]);

  const synastryBInAHouseMap = useMemo(() => {
    const m = new Map<ChartPoint, number>();
    if (activeSynastry?.b_in_a_houses) {
      for (const ov of activeSynastry.b_in_a_houses) {
        m.set(ov.point, ov.house);
      }
    }
    return m;
  }, [activeSynastry]);

  const progressedMap = useMemo(() => {
    const m = new Map<ChartPoint, ProgressedPlacement>();
    if (activeProgressed) {
      for (const p of activeProgressed.placements) {
        m.set(p.point, p);
      }
    }
    return m;
  }, [activeProgressed]);

  const srPlacementMap = useMemo(() => {
    const m = new Map<ChartPoint, ChartPlacement>();
    if (activeSr) {
      for (const p of activeSr.solar_return.placements) {
        m.set(p.point, p);
      }
    }
    return m;
  }, [activeSr]);

  const srNatalHouseMap = useMemo(() => {
    const m = new Map<ChartPoint, number>();
    if (activeSr?.sr_in_natal_houses) {
      for (const ov of activeSr.sr_in_natal_houses) {
        m.set(ov.point, ov.natal_house);
      }
    }
    return m;
  }, [activeSr]);

  const resolvedGlyphs = useMemo(
    () =>
      resolveGlyphAngles(
        chart.placements.map((p) => ({ point: p.point, longitude: p.longitude })),
        9.0,
      ),
    [chart.placements],
  );

  const resolvedTransitGlyphs = useMemo(() => {
    if (!activeTransits) return [];
    return resolveGlyphAngles(
      activeTransits.transit_placements.map((p) => ({ point: p.point, longitude: p.longitude })),
      8.5,
    );
  }, [activeTransits]);

  const resolvedSynastryGlyphs = useMemo(() => {
    if (!activeSynastry) return [];
    return resolveGlyphAngles(
      activeSynastry.chart_b.placements.map((p) => ({ point: p.point, longitude: p.longitude })),
      8.5,
    );
  }, [activeSynastry]);

  const resolvedProgressedGlyphs = useMemo(() => {
    if (!activeProgressed) return [];
    return resolveGlyphAngles(
      activeProgressed.placements.map((p) => ({ point: p.point, longitude: p.longitude })),
      8.5,
    );
  }, [activeProgressed]);

  const resolvedSrGlyphs = useMemo(() => {
    if (!activeSr) return [];
    return resolveGlyphAngles(
      activeSr.solar_return.placements.map((p) => ({ point: p.point, longitude: p.longitude })),
      8.5,
    );
  }, [activeSr]);

  const pointLongitude = useMemo(() => {
    const map = new Map<ChartPoint, number>();
    for (const p of chart.placements) {
      map.set(p.point, p.longitude);
    }
    if (chart.angles) {
      map.set('ascendant', chart.angles.ascendant.longitude);
      map.set('midheaven', chart.angles.midheaven.longitude);
    }
    return map;
  }, [chart.placements, chart.angles]);

  const transitLongitude = useMemo(() => {
    const map = new Map<ChartPoint, number>();
    if (activeTransits) {
      for (const tp of activeTransits.transit_placements) {
        map.set(tp.point, tp.longitude);
      }
    }
    return map;
  }, [activeTransits]);

  const synastryLongitudeB = useMemo(() => {
    const map = new Map<ChartPoint, number>();
    if (activeSynastry) {
      for (const p of activeSynastry.chart_b.placements) {
        map.set(p.point, p.longitude);
      }
      if (activeSynastry.chart_b.angles) {
        map.set('ascendant', activeSynastry.chart_b.angles.ascendant.longitude);
        map.set('midheaven', activeSynastry.chart_b.angles.midheaven.longitude);
      }
    }
    return map;
  }, [activeSynastry]);

  const progressedLongitude = useMemo(() => {
    const map = new Map<ChartPoint, number>();
    if (activeProgressed) {
      for (const p of activeProgressed.placements) {
        map.set(p.point, p.longitude);
      }
      if (activeProgressed.progressed_angles) {
        map.set('ascendant', activeProgressed.progressed_angles.ascendant.longitude);
        map.set('midheaven', activeProgressed.progressed_angles.midheaven.longitude);
      }
    }
    return map;
  }, [activeProgressed]);

  const srLongitude = useMemo(() => {
    const map = new Map<ChartPoint, number>();
    if (activeSr) {
      for (const p of activeSr.solar_return.placements) {
        map.set(p.point, p.longitude);
      }
      if (activeSr.solar_return.angles) {
        map.set('ascendant', activeSr.solar_return.angles.ascendant.longitude);
        map.set('midheaven', activeSr.solar_return.angles.midheaven.longitude);
      }
    }
    return map;
  }, [activeSr]);

  const selectedNatal: ChartPlacement | null =
    activeSelection?.ring === 'natal' ? placementMap.get(activeSelection.point) ?? null : null;
  const selectedTransit: TransitPlacement | null =
    activeSelection?.ring === 'transit' ? transitMap.get(activeSelection.point) ?? null : null;
  const selectedSynastry: ChartPlacement | null =
    activeSelection?.ring === 'synastry'
      ? synastryPlacementMap.get(activeSelection.point) ?? null
      : null;
  const selectedProgressed: ProgressedPlacement | null =
    activeSelection?.ring === 'progressed'
      ? progressedMap.get(activeSelection.point) ?? null
      : null;
  const selectedSr: ChartPlacement | null =
    activeSelection?.ring === 'solar_return'
      ? srPlacementMap.get(activeSelection.point) ?? null
      : null;

  const connectedNatalAspects: ChartAspect[] = useMemo(() => {
    if (!selectedNatal) return [];
    return chart.aspects.filter(
      (a) => a.body_a === selectedNatal.point || a.body_b === selectedNatal.point,
    );
  }, [chart.aspects, selectedNatal]);

  const connectedTransitAspects: TransitAspect[] = useMemo(() => {
    if (!activeTransits || !activeSelection) return [];
    if (activeSelection.ring === 'transit') {
      return activeTransits.aspects.filter((a) => a.transit_body === activeSelection.point);
    }
    if (activeSelection.ring === 'natal') {
      return activeTransits.aspects.filter((a) => a.natal_point === activeSelection.point);
    }
    return [];
  }, [activeTransits, activeSelection]);

  const connectedSynastryAspects: SynastryAspect[] = useMemo(() => {
    if (!activeSynastry || !activeSelection) return [];
    if (activeSelection.ring === 'synastry') {
      return activeSynastry.aspects.filter((a) => a.point_b === activeSelection.point);
    }
    if (activeSelection.ring === 'natal') {
      return activeSynastry.aspects.filter((a) => a.point_a === activeSelection.point);
    }
    return [];
  }, [activeSynastry, activeSelection]);

  const connectedProgressedAspects: ProgressedAspect[] = useMemo(() => {
    if (!activeProgressed || !activeSelection) return [];
    if (activeSelection.ring === 'progressed') {
      return activeProgressed.aspects_to_natal.filter(
        (a) => a.progressed_point === activeSelection.point,
      );
    }
    if (activeSelection.ring === 'natal') {
      return activeProgressed.aspects_to_natal.filter(
        (a) => a.natal_point === activeSelection.point,
      );
    }
    return [];
  }, [activeProgressed, activeSelection]);

  const connectedSrAspects: SolarReturnAspect[] = useMemo(() => {
    if (!activeSr || !activeSelection) return [];
    if (activeSelection.ring === 'solar_return') {
      return activeSr.aspects_to_natal.filter((a) => a.sr_point === activeSelection.point);
    }
    if (activeSelection.ring === 'natal') {
      return activeSr.aspects_to_natal.filter((a) => a.natal_point === activeSelection.point);
    }
    return [];
  }, [activeSr, activeSelection]);

  const degreeTicks = useMemo(() => {
    const ticks: Array<{ lon: number; major: boolean }> = [];
    for (let deg = 0; deg < 360; deg += 5) {
      ticks.push({ lon: deg, major: deg % 10 === 0 });
    }
    return ticks;
  }, []);

  const houseMidpoints = useMemo(() => {
    if (!chart.houses) return [];
    return chart.houses.cusps.map((cusp, idx) => {
      const next = chart.houses!.cusps[(idx + 1) % 12]!;
      const span = normalizeDeg(next - cusp);
      return {
        house: idx + 1,
        cusp,
        midLon: normalizeDeg(cusp + span / 2),
      };
    });
  }, [chart.houses]);

  const chartTitle = activeSr
    ? `Natal + Solar Return ${activeSr.return_year} bi-wheel (${activeSr.solar_return.time.utc_timestamp})`
    : activeProgressed
      ? `Natal + Secondary Progressions bi-wheel (${chart.time.local_datetime}, age ${activeProgressed.age_years.toFixed(1)} yrs at ${activeProgressed.target_time.local_datetime})`
      : activeSynastry
        ? `Synastry bi-wheel comparing ${activeSynastry.label_a} (${chart.time.local_datetime}) and ${activeSynastry.label_b} (${activeSynastry.chart_b.time.local_datetime})`
        : activeTransits
          ? `Natal + Transit bi-wheel (${chart.time.local_datetime} with transits for ${activeTransits.transit_time.local_datetime})`
          : chart.time.unknown_time
            ? `Natal chart wheel (solar noon, unknown birth time) for ${chart.time.local_datetime}`
            : `Natal chart wheel for ${chart.time.local_datetime} (${chart.time.timezone})`;

  const isSame = (a: SelectedTarget | null, b: SelectedTarget) =>
    a !== null && a.ring === b.ring && a.point === b.point;

  const togglePin = (target: SelectedTarget) => {
    setPinned((cur) => (isSame(cur, target) ? null : target));
    if (onSelectPoint) {
      onSelectPoint(target.point);
    }
  };

  return (
    <div className={`wheel-container ${compact ? 'wheel-container-compact' : ''}`}>
      {isBiWheel && !compact && (
        <div className="biwheel-controls no-print" role="group" aria-label="Bi-wheel aspect lines">
          {activeSr ? (
            <>
              <span className="pill pill-sr">
                Outer Ring: Solar Return {activeSr.return_year} ({activeSr.solar_return.time.utc_timestamp})
              </span>
              <button
                type="button"
                className={showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('overlay')}
              >
                SR-to-Natal Aspects ({activeSr.aspects_to_natal.length})
              </button>
              <button
                type="button"
                className={!showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('natal')}
              >
                Natal Aspects ({chart.aspects.length})
              </button>
            </>
          ) : activeProgressed ? (
            <>
              <span className="pill pill-progressed">
                Outer Ring: Secondary Progressions (Age {activeProgressed.age_years.toFixed(1)} yrs)
              </span>
              <button
                type="button"
                className={showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('overlay')}
              >
                Progressed-to-Natal ({activeProgressed.aspects_to_natal.length})
              </button>
              <button
                type="button"
                className={!showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('natal')}
              >
                Natal Aspects ({chart.aspects.length})
              </button>
            </>
          ) : activeSynastry ? (
            <>
              <span className="pill pill-synastry">
                Outer Ring: {activeSynastry.label_b} ({activeSynastry.chart_b.time.local_datetime})
              </span>
              <button
                type="button"
                className={showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('overlay')}
              >
                Synastry Aspects ({activeSynastry.aspects.length})
              </button>
              <button
                type="button"
                className={!showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('natal')}
              >
                Natal Aspects ({chart.aspects.length})
              </button>
            </>
          ) : activeTransits ? (
            <>
              <span className="pill pill-transit">
                Outer Ring: Transits ({activeTransits.transit_time.local_datetime})
              </span>
              <button
                type="button"
                className={showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('overlay')}
              >
                Transit-to-Natal Aspects ({activeTransits.aspects.length})
              </button>
              <button
                type="button"
                className={!showOverlayAspects ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={() => setAspectMode('natal')}
              >
                Natal Aspects ({chart.aspects.length})
              </button>
            </>
          ) : null}
        </div>
      )}

      <svg
        id={svgId}
        className="natal-wheel-svg"
        viewBox={`0 0 ${size} ${size}`}
        role="img"
        aria-label={chartTitle}
      >
        <title>{chartTitle}</title>
        <desc>
          Interactive vector natal chart wheel displaying zodiac signs, collision-free planetary
          glyphs, house cusps when birth time is known, optional outer transit or synastry bi-wheel
          ring, and color-coded aspect chords.
        </desc>

        {/* Outer Bi-Wheel track (amber for Solar Return, violet for Progressions, rose for Synastry, cyan for Transits) */}
        {isBiWheel && (
          <circle
            cx={cx}
            cy={cy}
            r={R_OUTER_RIM}
            fill={
              activeSr
                ? '#1c1406'
                : activeProgressed
                  ? '#150e29'
                  : activeSynastry
                    ? '#1b0d1d'
                    : '#081322'
            }
            stroke={
              activeSr
                ? '#b45309'
                : activeProgressed
                  ? '#7c52c9'
                  : activeSynastry
                    ? '#a33b72'
                    : '#2c6f82'
            }
            strokeWidth={1.5}
          />
        )}

        {/* Natal celestial backdrop */}
        <circle cx={cx} cy={cy} r={R_OUTER + 6} fill="#0c1222" stroke="#283654" strokeWidth={1.5} />

        {/* 12 Zodiac sign wedges */}
        <g aria-label="Zodiac signs">
          {ZODIAC_SIGNS.map((z, idx) => {
            const startLon = idx * 30;
            const endLon = startLon + 30;
            const midLon = startLon + 15;
            const path = describeZodiacWedge(
              startLon,
              endLon,
              originLon,
              cx,
              cy,
              R_ZODIAC_INNER,
              R_OUTER,
            );
            const labelPos = eclipticToSvg(
              midLon,
              originLon,
              cx,
              cy,
              (R_ZODIAC_INNER + R_OUTER) / 2,
            );
            const color = ELEMENT_COLORS[z.element];

            return (
              <g key={z.sign}>
                <path
                  d={path}
                  fill={idx % 2 === 0 ? '#111a2e' : '#152038'}
                  stroke="#2b3a59"
                  strokeWidth={1}
                />
                <text
                  x={labelPos.x}
                  y={labelPos.y}
                  fill={color}
                  fontSize="18"
                  fontWeight="600"
                  textAnchor="middle"
                  dominantBaseline="central"
                  aria-label={z.label}
                >
                  {z.glyph}
                </text>
              </g>
            );
          })}
        </g>

        {/* Degree tick marks */}
        <g aria-hidden="true">
          {degreeTicks.map(({ lon, major }) => {
            const pOuter = eclipticToSvg(lon, originLon, cx, cy, R_TICK_OUTER);
            const pInner = eclipticToSvg(
              lon,
              originLon,
              cx,
              cy,
              major ? R_TICK_MAJOR : R_TICK_MINOR,
            );
            return (
              <line
                key={lon}
                x1={pOuter.x}
                y1={pOuter.y}
                x2={pInner.x}
                y2={pInner.y}
                stroke={lon % 30 === 0 ? '#7a8fb8' : major ? '#475a80' : '#2d3b59'}
                strokeWidth={lon % 30 === 0 ? 1.5 : 1}
              />
            );
          })}
        </g>

        {/* House divisions & cardinal axes (omitted in Unknown Birth Time mode, FR-005) */}
        {chart.houses && chart.angles && (
          <g aria-label="House cusps and angles">
            {houseMidpoints.map(({ house, cusp, midLon }) => {
              const isAngle = house === 1 || house === 4 || house === 7 || house === 10;
              const pOuter = eclipticToSvg(cusp, originLon, cx, cy, R_ZODIAC_INNER);
              const pInner = eclipticToSvg(cusp, originLon, cx, cy, R_ASPECT_RING);
              const numPos = eclipticToSvg(midLon, originLon, cx, cy, R_HOUSE_LABEL);

              return (
                <g key={house}>
                  <line
                    x1={pOuter.x}
                    y1={pOuter.y}
                    x2={pInner.x}
                    y2={pInner.y}
                    stroke={isAngle ? '#e6c27a' : '#314266'}
                    strokeWidth={isAngle ? 2 : 1}
                    strokeDasharray={isAngle ? undefined : '3 3'}
                  />
                  <text
                    x={numPos.x}
                    y={numPos.y}
                    fill="#90a4cb"
                    fontSize="11"
                    fontWeight="600"
                    textAnchor="middle"
                    dominantBaseline="central"
                  >
                    {house}
                  </text>
                </g>
              );
            })}

            {/* ASC / DSC / MC / IC axis badges */}
            {(
              [
                { label: 'ASC', lon: chart.angles.ascendant.longitude },
                { label: 'DSC', lon: chart.angles.descendant.longitude },
                { label: 'MC', lon: chart.angles.midheaven.longitude },
                { label: 'IC', lon: chart.angles.imum_coeli.longitude },
              ] as const
            ).map(({ label, lon }) => {
              const tipR = isBiWheel ? R_ZODIAC_INNER : R_OUTER + 2;
              const labelR = isBiWheel ? R_ASPECT_RING - 16 : R_OUTER + 19;
              const pTip = eclipticToSvg(lon, originLon, cx, cy, tipR);
              const pLabel = eclipticToSvg(lon, originLon, cx, cy, labelR);
              return (
                <g key={label}>
                  <circle cx={pTip.x} cy={pTip.y} r={3} fill="#e6c27a" />
                  <text
                    x={pLabel.x}
                    y={pLabel.y}
                    fill="#f5cb5c"
                    fontSize="10.5"
                    fontWeight="700"
                    textAnchor="middle"
                    dominantBaseline="central"
                  >
                    {label}
                  </text>
                </g>
              );
            })}
          </g>
        )}

        {/* Inner aspect hub rings */}
        <circle cx={cx} cy={cy} r={R_ASPECT_RING} fill="#0a0f1d" stroke="#2d3e61" strokeWidth={1.5} />
        <circle cx={cx} cy={cy} r={R_ZODIAC_INNER} fill="none" stroke="#364a73" strokeWidth={1.5} />

        {/* Central Aspect Chords (Solar Return, Progressions, Synastry, Transit-to-Natal, or Natal) */}
        <g aria-label="Aspect lines">
          {showOverlayAspects && activeSr
            ? activeSr.aspects_to_natal.map((asp, idx) => {
                const lonS = srLongitude.get(asp.sr_point);
                const lonN = pointLongitude.get(asp.natal_point);
                if (lonS === undefined || lonN === undefined) return null;

                const pS = eclipticToSvg(lonS, originLon, cx, cy, R_ASPECT_RING - 2);
                const pN = eclipticToSvg(lonN, originLon, cx, cy, R_ASPECT_RING - 2);
                const isHighlighted =
                  isAspectPairMatch(asp.sr_point, asp.natal_point) ||
                  (activeSelection !== null &&
                    ((activeSelection.ring === 'solar_return' &&
                      asp.sr_point === activeSelection.point) ||
                      (activeSelection.ring === 'natal' &&
                        asp.natal_point === activeSelection.point)));
                const dimmed = hasAnyFocus && !isHighlighted;
                const color = ASPECT_COLORS[asp.nature];

                return (
                  <line
                    key={`sr-${asp.sr_point}-${asp.natal_point}-${asp.aspect}-${idx}`}
                    x1={pS.x}
                    y1={pS.y}
                    x2={pN.x}
                    y2={pN.y}
                    stroke={color}
                    strokeWidth={isHighlighted ? 2.5 : asp.is_tight ? 1.9 : 1.15}
                    strokeOpacity={dimmed ? 0.12 : isHighlighted ? 1 : asp.is_tight ? 0.88 : 0.48}
                    strokeDasharray={asp.is_tight ? undefined : '4 3'}
                  />
                );
              })
            : showOverlayAspects && activeProgressed
            ? activeProgressed.aspects_to_natal.map((asp, idx) => {
                const lonP = progressedLongitude.get(asp.progressed_point);
                const lonN = pointLongitude.get(asp.natal_point);
                if (lonP === undefined || lonN === undefined) return null;

                const pP = eclipticToSvg(lonP, originLon, cx, cy, R_ASPECT_RING - 2);
                const pN = eclipticToSvg(lonN, originLon, cx, cy, R_ASPECT_RING - 2);
                const isHighlighted =
                  isAspectPairMatch(asp.progressed_point, asp.natal_point) ||
                  (activeSelection !== null &&
                    ((activeSelection.ring === 'progressed' &&
                      asp.progressed_point === activeSelection.point) ||
                      (activeSelection.ring === 'natal' &&
                        asp.natal_point === activeSelection.point)));
                const dimmed = hasAnyFocus && !isHighlighted;
                const color = ASPECT_COLORS[asp.nature];

                return (
                  <line
                    key={`p-${asp.progressed_point}-${asp.natal_point}-${asp.aspect}-${idx}`}
                    x1={pP.x}
                    y1={pP.y}
                    x2={pN.x}
                    y2={pN.y}
                    stroke={color}
                    strokeWidth={isHighlighted ? 2.5 : asp.is_exact_peak ? 2.0 : 1.2}
                    strokeOpacity={dimmed ? 0.12 : isHighlighted ? 1 : asp.is_exact_peak ? 0.9 : 0.52}
                    strokeDasharray={asp.is_exact_peak ? undefined : '4 3'}
                  />
                );
              })
            : showOverlayAspects && activeSynastry
            ? activeSynastry.aspects.map((asp, idx) => {
                const lonA = pointLongitude.get(asp.point_a);
                const lonB = synastryLongitudeB.get(asp.point_b);
                if (lonA === undefined || lonB === undefined) return null;

                const pA = eclipticToSvg(lonA, originLon, cx, cy, R_ASPECT_RING - 2);
                const pB = eclipticToSvg(lonB, originLon, cx, cy, R_ASPECT_RING - 2);
                const isHighlighted =
                  isAspectPairMatch(asp.point_a, asp.point_b) ||
                  (activeSelection !== null &&
                    ((activeSelection.ring === 'natal' && asp.point_a === activeSelection.point) ||
                      (activeSelection.ring === 'synastry' &&
                        asp.point_b === activeSelection.point)));
                const dimmed = hasAnyFocus && !isHighlighted;
                const color = ASPECT_COLORS[asp.nature];

                return (
                  <line
                    key={`s-${asp.point_a}-${asp.point_b}-${asp.aspect}-${idx}`}
                    x1={pA.x}
                    y1={pA.y}
                    x2={pB.x}
                    y2={pB.y}
                    stroke={color}
                    strokeWidth={isHighlighted ? 2.5 : asp.is_tight ? 1.85 : 1.15}
                    strokeOpacity={dimmed ? 0.12 : isHighlighted ? 1 : asp.is_tight ? 0.85 : 0.48}
                    strokeDasharray={asp.is_tight ? undefined : '4 3'}
                  />
                );
              })
            : showOverlayAspects && activeTransits
              ? activeTransits.aspects.map((asp, idx) => {
                  const lonT = transitLongitude.get(asp.transit_body);
                  const lonN = pointLongitude.get(asp.natal_point);
                  if (lonT === undefined || lonN === undefined) return null;

                  const pT = eclipticToSvg(lonT, originLon, cx, cy, R_ASPECT_RING - 2);
                  const pN = eclipticToSvg(lonN, originLon, cx, cy, R_ASPECT_RING - 2);
                  const isHighlighted =
                    isAspectPairMatch(asp.transit_body, asp.natal_point) ||
                    (activeSelection !== null &&
                      ((activeSelection.ring === 'transit' &&
                        asp.transit_body === activeSelection.point) ||
                        (activeSelection.ring === 'natal' &&
                          asp.natal_point === activeSelection.point)));
                  const dimmed = hasAnyFocus && !isHighlighted;
                  const color = ASPECT_COLORS[asp.nature];

                  return (
                    <line
                      key={`t-${asp.transit_body}-${asp.natal_point}-${asp.aspect}-${idx}`}
                      x1={pT.x}
                      y1={pT.y}
                      x2={pN.x}
                      y2={pN.y}
                      stroke={color}
                      strokeWidth={isHighlighted ? 2.5 : asp.is_peak_intensity ? 1.9 : 1.2}
                      strokeOpacity={
                        dimmed ? 0.14 : isHighlighted ? 1 : asp.is_peak_intensity ? 0.85 : 0.52
                      }
                      strokeDasharray={asp.is_peak_intensity ? undefined : '4 3'}
                    />
                  );
                })
              : chart.aspects.map((asp) => {
                  const lonA = pointLongitude.get(asp.body_a);
                  const lonB = pointLongitude.get(asp.body_b);
                  if (lonA === undefined || lonB === undefined) return null;

                  const pA = eclipticToSvg(lonA, originLon, cx, cy, R_ASPECT_RING - 2);
                  const pB = eclipticToSvg(lonB, originLon, cx, cy, R_ASPECT_RING - 2);
                  const isHighlighted =
                    isAspectPairMatch(asp.body_a, asp.body_b) ||
                    (extPair === null && (extPoints.includes(asp.body_a) || extPoints.includes(asp.body_b))) ||
                    (activeSelection?.ring === 'natal' &&
                      (asp.body_a === activeSelection.point || asp.body_b === activeSelection.point));
                  const dimmed = hasAnyFocus && !isHighlighted;
                  const color = ASPECT_COLORS[asp.nature];
                  const isMinor =
                    asp.aspect === 'semi_sextile' ||
                    asp.aspect === 'semi_square' ||
                    asp.aspect === 'quintile' ||
                    asp.aspect === 'sesquiquadrate' ||
                    asp.aspect === 'quincunx';

                  return (
                    <line
                      key={`${asp.body_a}-${asp.body_b}-${asp.aspect}`}
                      x1={pA.x}
                      y1={pA.y}
                      x2={pB.x}
                      y2={pB.y}
                      stroke={color}
                      strokeWidth={isHighlighted ? 2.4 : isMinor ? 1 : 1.35}
                      strokeOpacity={dimmed ? 0.14 : isHighlighted ? 0.98 : 0.62}
                      strokeDasharray={isMinor ? '4 4' : undefined}
                    />
                  );
                })}
        </g>

        {/* Inner Ring: Natal Planetary Placements */}
        <g aria-label="Planetary placements">
          {resolvedGlyphs.map((item) => {
            const placement = placementMap.get(item.point);
            if (!placement) return null;

            const tickOuter = eclipticToSvg(item.exactLongitude, originLon, cx, cy, R_ZODIAC_INNER);
            const tickInner = eclipticToSvg(
              item.exactLongitude,
              originLon,
              cx,
              cy,
              R_ZODIAC_INNER - 11,
            );
            const glyphPos = eclipticToSvg(item.displayLongitude, originLon, cx, cy, R_GLYPH);
            const target: SelectedTarget = { ring: 'natal', point: item.point };
            const isPulsing = isPointPulsing(item.point);
            const isSelected = isSame(activeSelection, target) || isPulsing;

            return (
              <g
                key={`natal-${item.point}`}
                className={`wheel-planet-node ${isPulsing ? 'wheel-node-pulsing' : ''}`}
                tabIndex={0}
                role="button"
                aria-label={`${placement.name} at ${placement.formatted_position}${
                  placement.house ? `, House ${placement.house}` : ''
                }${placement.is_retrograde ? ', retrograde' : ''}`}
                aria-pressed={isSame(pinned, target)}
                onMouseEnter={() => setHovered(target)}
                onMouseLeave={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                onFocus={() => setHovered(target)}
                onBlur={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                onClick={() => togglePin(target)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    togglePin(target);
                  }
                }}
              >
                <line
                  x1={tickOuter.x}
                  y1={tickOuter.y}
                  x2={tickInner.x}
                  y2={tickInner.y}
                  stroke={isSelected ? '#f5cb5c' : '#cbd7f0'}
                  strokeWidth={isSelected ? 2.2 : 1.5}
                />
                {item.shifted && (
                  <line
                    x1={tickInner.x}
                    y1={tickInner.y}
                    x2={glyphPos.x}
                    y2={glyphPos.y}
                    stroke={isSelected ? '#f5cb5c' : '#536891'}
                    strokeWidth={1}
                    strokeDasharray="2 2"
                  />
                )}
                <circle
                  cx={glyphPos.x}
                  cy={glyphPos.y}
                  r={14}
                  fill={isSelected ? '#253963' : '#121c33'}
                  stroke={isSelected ? '#f5cb5c' : '#4a628f'}
                  strokeWidth={isSelected ? 2 : 1.2}
                />
                <text
                  x={glyphPos.x}
                  y={glyphPos.y}
                  fill={isSelected ? '#ffe082' : '#f1f5ff'}
                  fontSize="15"
                  fontWeight="600"
                  textAnchor="middle"
                  dominantBaseline="central"
                >
                  {POINT_GLYPHS[item.point]}
                </text>
                {placement.is_retrograde && (
                  <text
                    x={glyphPos.x + 12}
                    y={glyphPos.y - 10}
                    fill="#ff7b89"
                    fontSize="9.5"
                    fontWeight="700"
                    textAnchor="middle"
                  >
                    ℞
                  </text>
                )}
              </g>
            );
          })}
        </g>

        {/* Outer Bi-Wheel Ring: Transiting Planetary Placements */}
        {activeTransits && (
          <g aria-label="Transiting placements">
            {resolvedTransitGlyphs.map((item) => {
              const tp = transitMap.get(item.point);
              if (!tp) return null;

              const tickInner = eclipticToSvg(item.exactLongitude, originLon, cx, cy, R_OUTER + 6);
              const tickOuter = eclipticToSvg(
                item.exactLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_TICK_OUTER,
              );
              const glyphPos = eclipticToSvg(
                item.displayLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_GLYPH,
              );
              const target: SelectedTarget = { ring: 'transit', point: item.point };
              const isPulsing = isPointPulsing(item.point);
              const isSelected = isSame(activeSelection, target) || isPulsing;

              return (
                <g
                  key={`transit-${item.point}`}
                  className={`wheel-planet-node wheel-transit-node ${isPulsing ? 'wheel-node-pulsing' : ''}`}
                  tabIndex={0}
                  role="button"
                  aria-label={`Transit ${tp.name} at ${tp.formatted_position}${
                    tp.natal_house ? `, Natal House ${tp.natal_house}` : ''
                  }${tp.is_retrograde ? ', retrograde' : ''}`}
                  aria-pressed={isSame(pinned, target)}
                  onMouseEnter={() => setHovered(target)}
                  onMouseLeave={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onFocus={() => setHovered(target)}
                  onBlur={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onClick={() => togglePin(target)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      togglePin(target);
                    }
                  }}
                >
                  <line
                    x1={tickInner.x}
                    y1={tickInner.y}
                    x2={tickOuter.x}
                    y2={tickOuter.y}
                    stroke={isSelected ? '#7df9ff' : '#56cfe1'}
                    strokeWidth={isSelected ? 2.2 : 1.5}
                  />
                  {item.shifted && (
                    <line
                      x1={tickOuter.x}
                      y1={tickOuter.y}
                      x2={glyphPos.x}
                      y2={glyphPos.y}
                      stroke={isSelected ? '#7df9ff' : '#327b8f'}
                      strokeWidth={1}
                      strokeDasharray="2 2"
                    />
                  )}
                  <circle
                    cx={glyphPos.x}
                    cy={glyphPos.y}
                    r={13}
                    fill={isSelected ? '#124659' : '#0b2233'}
                    stroke={isSelected ? '#7df9ff' : '#56cfe1'}
                    strokeWidth={isSelected ? 2 : 1.25}
                  />
                  <text
                    x={glyphPos.x}
                    y={glyphPos.y}
                    fill="#d7f9ff"
                    fontSize="14"
                    fontWeight="600"
                    textAnchor="middle"
                    dominantBaseline="central"
                  >
                    {POINT_GLYPHS[item.point]}
                  </text>
                  {tp.is_retrograde && (
                    <text
                      x={glyphPos.x + 11}
                      y={glyphPos.y - 9}
                      fill="#ff7b89"
                      fontSize="9"
                      fontWeight="700"
                      textAnchor="middle"
                    >
                      ℞
                    </text>
                  )}
                </g>
              );
            })}
          </g>
        )}

        {/* Outer Bi-Wheel Ring: Synastry Partner B Planetary Placements */}
        {activeSynastry && (
          <g aria-label={`Partner placements for ${activeSynastry.label_b}`}>
            {resolvedSynastryGlyphs.map((item) => {
              const pb = synastryPlacementMap.get(item.point);
              if (!pb) return null;
              const inAHouse = synastryBInAHouseMap.get(item.point) ?? null;

              const tickInner = eclipticToSvg(item.exactLongitude, originLon, cx, cy, R_OUTER + 6);
              const tickOuter = eclipticToSvg(
                item.exactLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_TICK_OUTER,
              );
              const glyphPos = eclipticToSvg(
                item.displayLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_GLYPH,
              );
              const target: SelectedTarget = { ring: 'synastry', point: item.point };
              const isPulsing = isPointPulsing(item.point);
              const isSelected = isSame(activeSelection, target) || isPulsing;

              return (
                <g
                  key={`synastry-${item.point}`}
                  className={`wheel-planet-node wheel-synastry-node ${isPulsing ? 'wheel-node-pulsing' : ''}`}
                  tabIndex={0}
                  role="button"
                  aria-label={`${activeSynastry.label_b} ${pb.name} at ${pb.formatted_position}${
                    inAHouse ? `, in ${activeSynastry.label_a} House ${inAHouse}` : ''
                  }${pb.is_retrograde ? ', retrograde' : ''}`}
                  aria-pressed={isSame(pinned, target)}
                  onMouseEnter={() => setHovered(target)}
                  onMouseLeave={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onFocus={() => setHovered(target)}
                  onBlur={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onClick={() => togglePin(target)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      togglePin(target);
                    }
                  }}
                >
                  <line
                    x1={tickInner.x}
                    y1={tickInner.y}
                    x2={tickOuter.x}
                    y2={tickOuter.y}
                    stroke={isSelected ? '#fbcfe8' : '#f472b6'}
                    strokeWidth={isSelected ? 2.2 : 1.5}
                  />
                  {item.shifted && (
                    <line
                      x1={tickOuter.x}
                      y1={tickOuter.y}
                      x2={glyphPos.x}
                      y2={glyphPos.y}
                      stroke={isSelected ? '#fbcfe8' : '#a33b72'}
                      strokeWidth={1}
                      strokeDasharray="2 2"
                    />
                  )}
                  <circle
                    cx={glyphPos.x}
                    cy={glyphPos.y}
                    r={13}
                    fill={isSelected ? '#5c1a40' : '#2e1026'}
                    stroke={isSelected ? '#fbcfe8' : '#f472b6'}
                    strokeWidth={isSelected ? 2 : 1.25}
                  />
                  <text
                    x={glyphPos.x}
                    y={glyphPos.y}
                    fill="#ffe4f2"
                    fontSize="14"
                    fontWeight="600"
                    textAnchor="middle"
                    dominantBaseline="central"
                  >
                    {POINT_GLYPHS[item.point]}
                  </text>
                  {pb.is_retrograde && (
                    <text
                      x={glyphPos.x + 11}
                      y={glyphPos.y - 9}
                      fill="#ff7b89"
                      fontSize="9"
                      fontWeight="700"
                      textAnchor="middle"
                    >
                      ℞
                    </text>
                  )}
                </g>
              );
            })}
          </g>
        )}
        {/* Outer Bi-Wheel Ring: Secondary Progressed Planetary Placements */}
        {activeProgressed && (
          <g aria-label="Secondary progressed placements">
            {resolvedProgressedGlyphs.map((item) => {
              const pp = progressedMap.get(item.point);
              if (!pp) return null;

              const tickInner = eclipticToSvg(item.exactLongitude, originLon, cx, cy, R_OUTER + 6);
              const tickOuter = eclipticToSvg(
                item.exactLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_TICK_OUTER,
              );
              const glyphPos = eclipticToSvg(
                item.displayLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_GLYPH,
              );
              const target: SelectedTarget = { ring: 'progressed', point: item.point };
              const isPulsing = isPointPulsing(item.point);
              const isSelected = isSame(activeSelection, target) || isPulsing;

              return (
                <g
                  key={`progressed-${item.point}`}
                  className={`wheel-planet-node wheel-progressed-node ${isPulsing ? 'wheel-node-pulsing' : ''}`}
                  tabIndex={0}
                  role="button"
                  aria-label={`Progressed ${pp.name} at ${pp.formatted_position}${
                    pp.natal_house ? `, Natal House ${pp.natal_house}` : ''
                  }${pp.is_retrograde ? ', retrograde' : ''}`}
                  aria-pressed={isSame(pinned, target)}
                  onMouseEnter={() => setHovered(target)}
                  onMouseLeave={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onFocus={() => setHovered(target)}
                  onBlur={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onClick={() => togglePin(target)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      togglePin(target);
                    }
                  }}
                >
                  <line
                    x1={tickInner.x}
                    y1={tickInner.y}
                    x2={tickOuter.x}
                    y2={tickOuter.y}
                    stroke={isSelected ? '#ddd6fe' : '#a78bfa'}
                    strokeWidth={isSelected ? 2.2 : 1.5}
                  />
                  {item.shifted && (
                    <line
                      x1={tickOuter.x}
                      y1={tickOuter.y}
                      x2={glyphPos.x}
                      y2={glyphPos.y}
                      stroke={isSelected ? '#ddd6fe' : '#7c52c9'}
                      strokeWidth={1}
                      strokeDasharray="2 2"
                    />
                  )}
                  <circle
                    cx={glyphPos.x}
                    cy={glyphPos.y}
                    r={13}
                    fill={isSelected ? '#3b1d7a' : '#211347'}
                    stroke={isSelected ? '#ddd6fe' : '#a78bfa'}
                    strokeWidth={isSelected ? 2 : 1.25}
                  />
                  <text
                    x={glyphPos.x}
                    y={glyphPos.y}
                    fill="#ede9fe"
                    fontSize="14"
                    fontWeight="600"
                    textAnchor="middle"
                    dominantBaseline="central"
                  >
                    {POINT_GLYPHS[item.point]}
                  </text>
                  {pp.is_retrograde && (
                    <text
                      x={glyphPos.x + 11}
                      y={glyphPos.y - 9}
                      fill="#ff7b89"
                      fontSize="9"
                      fontWeight="700"
                      textAnchor="middle"
                    >
                      ℞
                    </text>
                  )}
                </g>
              );
            })}
          </g>
        )}
        {/* Outer Bi-Wheel Ring: Solar Return Planetary Placements */}
        {activeSr && (
          <g aria-label={`Solar Return ${activeSr.return_year} placements`}>
            {resolvedSrGlyphs.map((item) => {
              const sp = srPlacementMap.get(item.point);
              if (!sp) return null;
              const inNatalH = srNatalHouseMap.get(item.point) ?? null;

              const tickInner = eclipticToSvg(item.exactLongitude, originLon, cx, cy, R_OUTER + 6);
              const tickOuter = eclipticToSvg(
                item.exactLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_TICK_OUTER,
              );
              const glyphPos = eclipticToSvg(
                item.displayLongitude,
                originLon,
                cx,
                cy,
                R_OUTER_GLYPH,
              );
              const target: SelectedTarget = { ring: 'solar_return', point: item.point };
              const isPulsing = isPointPulsing(item.point);
              const isSelected = isSame(activeSelection, target) || isPulsing;

              return (
                <g
                  key={`sr-${item.point}`}
                  className={`wheel-planet-node wheel-sr-node ${isPulsing ? 'wheel-node-pulsing' : ''}`}
                  tabIndex={0}
                  role="button"
                  aria-label={`Solar Return ${sp.name} at ${sp.formatted_position}${
                    sp.house ? `, SR House ${sp.house}` : ''
                  }${inNatalH ? `, Natal House ${inNatalH}` : ''}${
                    sp.is_retrograde ? ', retrograde' : ''
                  }`}
                  aria-pressed={isSame(pinned, target)}
                  onMouseEnter={() => setHovered(target)}
                  onMouseLeave={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onFocus={() => setHovered(target)}
                  onBlur={() => setHovered((cur) => (isSame(cur, target) ? null : cur))}
                  onClick={() => togglePin(target)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      togglePin(target);
                    }
                  }}
                >
                  <line
                    x1={tickInner.x}
                    y1={tickInner.y}
                    x2={tickOuter.x}
                    y2={tickOuter.y}
                    stroke={isSelected ? '#fde68a' : '#f59e0b'}
                    strokeWidth={isSelected ? 2.2 : 1.5}
                  />
                  {item.shifted && (
                    <line
                      x1={tickOuter.x}
                      y1={tickOuter.y}
                      x2={glyphPos.x}
                      y2={glyphPos.y}
                      stroke={isSelected ? '#fde68a' : '#b45309'}
                      strokeWidth={1}
                      strokeDasharray="2 2"
                    />
                  )}
                  <circle
                    cx={glyphPos.x}
                    cy={glyphPos.y}
                    r={13}
                    fill={isSelected ? '#663c07' : '#2e1d06'}
                    stroke={isSelected ? '#fde68a' : '#f59e0b'}
                    strokeWidth={isSelected ? 2 : 1.25}
                  />
                  <text
                    x={glyphPos.x}
                    y={glyphPos.y}
                    fill="#fef3c7"
                    fontSize="14"
                    fontWeight="600"
                    textAnchor="middle"
                    dominantBaseline="central"
                  >
                    {POINT_GLYPHS[item.point]}
                  </text>
                  {sp.is_retrograde && (
                    <text
                      x={glyphPos.x + 11}
                      y={glyphPos.y - 9}
                      fill="#ff7b89"
                      fontSize="9"
                      fontWeight="700"
                      textAnchor="middle"
                    >
                      ℞
                    </text>
                  )}
                </g>
              );
            })}
          </g>
        )}
      </svg>

      {/* Accessible interactive planet / transit / synastry / progressed / solar return inspector */}
      {!compact && (
      <div className="wheel-inspector" role="region" aria-live="polite" aria-label="Selected body details">
        {selectedSr && activeSr ? (
          <div className="inspector-card inspector-sr">
            <div className="inspector-header">
              <span className="pill pill-sr">SR {activeSr.return_year}</span>
              <strong>
                {POINT_GLYPHS[selectedSr.point]} {selectedSr.name}
              </strong>
              <span className="mono">{selectedSr.formatted_position}</span>
              {selectedSr.house !== null && <span className="pill">SR H{selectedSr.house}</span>}
              {srNatalHouseMap.get(selectedSr.point) !== undefined && (
                <span className="pill">Natal H{srNatalHouseMap.get(selectedSr.point)}</span>
              )}
              {selectedSr.is_retrograde && <span className="pill pill-danger">Retrograde</span>}
            </div>
            <div className="inspector-aspects">
              {connectedSrAspects.length === 0 ? (
                <span className="muted">No SR-to-Natal aspects within configured orb.</span>
              ) : (
                connectedSrAspects.map((asp, i) => (
                  <span
                    key={`${asp.sr_point}-${asp.natal_point}-${asp.aspect}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    {ASPECT_GLYPHS[asp.aspect]} Natal {asp.natal_point.replace(/_/g, ' ')} (
                    {asp.orb.toFixed(2)}°{asp.is_tight ? ' · TIGHT' : ''})
                  </span>
                ))
              )}
            </div>
          </div>
        ) : selectedProgressed ? (
          <div className="inspector-card inspector-progressed">
            <div className="inspector-header">
              <span className="pill pill-progressed">Progressed</span>
              <strong>
                {POINT_GLYPHS[selectedProgressed.point]} {selectedProgressed.name}
              </strong>
              <span className="mono">{selectedProgressed.formatted_position}</span>
              {selectedProgressed.natal_house !== null && (
                <span className="pill">Natal H{selectedProgressed.natal_house}</span>
              )}
              {selectedProgressed.progressed_house !== null && (
                <span className="pill">Prog H{selectedProgressed.progressed_house}</span>
              )}
              {selectedProgressed.sign_changed && (
                <span className="pill pill-accent">Sign Shift</span>
              )}
              {selectedProgressed.motion_changed && (
                <span className="pill pill-warning">Station Reversal</span>
              )}
              {selectedProgressed.is_retrograde && (
                <span className="pill pill-danger">Retrograde</span>
              )}
            </div>
            <div className="inspector-aspects">
              {connectedProgressedAspects.length === 0 ? (
                <span className="muted">
                  No active progressed-to-natal aspects within tight progression orb.
                </span>
              ) : (
                connectedProgressedAspects.map((asp, i) => (
                  <span
                    key={`${asp.progressed_point}-${asp.natal_point}-${asp.aspect}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    {ASPECT_GLYPHS[asp.aspect]} Natal {asp.natal_point.replace(/_/g, ' ')} (
                    {asp.orb.toFixed(2)}° {asp.motion}
                    {asp.is_exact_peak ? ' · PEAK' : ''})
                  </span>
                ))
              )}
            </div>
          </div>
        ) : selectedSynastry && activeSynastry ? (
          <div className="inspector-card inspector-synastry">
            <div className="inspector-header">
              <span className="pill pill-synastry">{activeSynastry.label_b}</span>
              <strong>
                {POINT_GLYPHS[selectedSynastry.point]} {selectedSynastry.name}
              </strong>
              <span className="mono">{selectedSynastry.formatted_position}</span>
              {synastryBInAHouseMap.get(selectedSynastry.point) !== undefined && (
                <span className="pill">
                  In {activeSynastry.label_a} House {synastryBInAHouseMap.get(selectedSynastry.point)}
                </span>
              )}
              {selectedSynastry.is_retrograde && (
                <span className="pill pill-danger">Retrograde</span>
              )}
            </div>
            <div className="inspector-aspects">
              {connectedSynastryAspects.length === 0 ? (
                <span className="muted">No cross-aspects within configured synastry orbs.</span>
              ) : (
                connectedSynastryAspects.map((asp, i) => (
                  <span
                    key={`${asp.point_a}-${asp.point_b}-${asp.aspect}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    {ASPECT_GLYPHS[asp.aspect]} {activeSynastry.label_a}{' '}
                    {asp.point_a.replace(/_/g, ' ')} ({asp.orb.toFixed(2)}°
                    {asp.is_tight ? ' · TIGHT' : ''})
                  </span>
                ))
              )}
            </div>
          </div>
        ) : selectedTransit ? (
          <div className="inspector-card inspector-transit">
            <div className="inspector-header">
              <span className="pill pill-transit">Transit</span>
              <strong>
                {POINT_GLYPHS[selectedTransit.point]} {selectedTransit.name}
              </strong>
              <span className="mono">{selectedTransit.formatted_position}</span>
              {selectedTransit.natal_house !== null && (
                <span className="pill">Natal House {selectedTransit.natal_house}</span>
              )}
              {selectedTransit.is_retrograde && (
                <span className="pill pill-danger">Retrograde</span>
              )}
            </div>
            <div className="inspector-aspects">
              {connectedTransitAspects.length === 0 ? (
                <span className="muted">No active transit-to-natal aspects within configured transit orb.</span>
              ) : (
                connectedTransitAspects.map((asp, i) => (
                  <span
                    key={`${asp.transit_body}-${asp.natal_point}-${asp.aspect}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    {ASPECT_GLYPHS[asp.aspect]} Natal {asp.natal_point.replace(/_/g, ' ')} (
                    {asp.orb.toFixed(2)}° {asp.motion}
                    {asp.is_peak_intensity ? ' · PEAK' : ''})
                  </span>
                ))
              )}
            </div>
          </div>
        ) : selectedNatal ? (
          <div className="inspector-card">
            <div className="inspector-header">
              <strong>
                {POINT_GLYPHS[selectedNatal.point]} {selectedNatal.name}
              </strong>
              <span className="mono">{selectedNatal.formatted_position}</span>
              {selectedNatal.house !== null && (
                <span className="pill">House {selectedNatal.house}</span>
              )}
              {selectedNatal.is_retrograde && <span className="pill pill-danger">Retrograde</span>}
              {selectedNatal.primary_dignity &&
                selectedNatal.primary_dignity !== 'peregrine' && (
                  <span className="pill pill-accent">{selectedNatal.primary_dignity}</span>
                )}
            </div>
            <div className="inspector-aspects">
              {showOverlayAspects && activeSr && connectedSrAspects.length > 0 ? (
                connectedSrAspects.map((asp, i) => (
                  <span
                    key={`sr-${asp.sr_point}-${asp.natal_point}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    SR {asp.sr_point.replace(/_/g, ' ')} {ASPECT_GLYPHS[asp.aspect]} (
                    {asp.orb.toFixed(2)}°{asp.is_tight ? ' · TIGHT' : ''})
                  </span>
                ))
              ) : showOverlayAspects && activeProgressed && connectedProgressedAspects.length > 0 ? (
                connectedProgressedAspects.map((asp, i) => (
                  <span
                    key={`p-${asp.progressed_point}-${asp.natal_point}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    P.{asp.progressed_point.replace(/_/g, ' ')} {ASPECT_GLYPHS[asp.aspect]} (
                    {asp.orb.toFixed(2)}° {asp.motion}
                    {asp.is_exact_peak ? ' · PEAK' : ''})
                  </span>
                ))
              ) : showOverlayAspects && activeSynastry && connectedSynastryAspects.length > 0 ? (
                connectedSynastryAspects.map((asp, i) => (
                  <span
                    key={`s-${asp.point_a}-${asp.point_b}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    {ASPECT_GLYPHS[asp.aspect]} {activeSynastry.label_b}{' '}
                    {asp.point_b.replace(/_/g, ' ')} ({asp.orb.toFixed(2)}°
                    {asp.is_tight ? ' · TIGHT' : ''})
                  </span>
                ))
              ) : showOverlayAspects && activeTransits && connectedTransitAspects.length > 0 ? (
                connectedTransitAspects.map((asp, i) => (
                  <span
                    key={`t-${asp.transit_body}-${asp.natal_point}-${i}`}
                    className="aspect-chip"
                    style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                  >
                    Transit {asp.transit_body.replace(/_/g, ' ')} {ASPECT_GLYPHS[asp.aspect]} (
                    {asp.orb.toFixed(2)}° {asp.motion})
                  </span>
                ))
              ) : connectedNatalAspects.length === 0 ? (
                <span className="muted">No major aspects within configured orb.</span>
              ) : (
                connectedNatalAspects.map((asp) => {
                  const other =
                    asp.body_a === selectedNatal.point ? asp.body_b : asp.body_a;
                  return (
                    <span
                      key={`${asp.body_a}-${asp.body_b}-${asp.aspect}`}
                      className="aspect-chip"
                      style={{ borderColor: ASPECT_COLORS[asp.nature] }}
                    >
                      {ASPECT_GLYPHS[asp.aspect]} {other.replace(/_/g, ' ')} ({asp.orb.toFixed(2)}°{' '}
                      {asp.motion})
                    </span>
                  );
                })
              )}
            </div>
          </div>
        ) : (
          <p className="muted inspector-hint">
            Hover, tap, or focus any{' '}
            {activeSr
              ? `inner natal or outer Solar Return ${activeSr.return_year} `
              : activeProgressed
                ? 'inner natal or outer progressed '
                : activeSynastry
                  ? `inner natal or outer ${activeSynastry.label_b} `
                  : activeTransits
                    ? 'natal or outer transit '
                    : ''}
            glyph on the wheel to inspect exact degree, dignity, and connected aspects.
          </p>
        )}
      </div>
      )}
    </div>
  );
}
