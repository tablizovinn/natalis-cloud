// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import {
  angularDistance,
  eclipticToSvg,
  resolveGlyphAngles,
  type GlyphInput,
} from './geometry';

describe('SVG Natal Wheel Polar Geometry', () => {
  it('places ASC at 9 o-clock and advances counter-clockwise', () => {
    const cx = 340;
    const cy = 340;
    const r = 200;
    const asc = 24.0;

    // ASC -> left (9 o'clock)
    const pAsc = eclipticToSvg(asc, asc, cx, cy, r);
    expect(pAsc.x).toBeCloseTo(cx - r, 6);
    expect(pAsc.y).toBeCloseTo(cy, 6);

    // ASC + 90° -> bottom (6 o'clock)
    const pBottom = eclipticToSvg(asc + 90, asc, cx, cy, r);
    expect(pBottom.x).toBeCloseTo(cx, 6);
    expect(pBottom.y).toBeCloseTo(cy + r, 6);

    // DSC (ASC + 180°) -> right (3 o'clock)
    const pDsc = eclipticToSvg(asc + 180, asc, cx, cy, r);
    expect(pDsc.x).toBeCloseTo(cx + r, 6);
    expect(pDsc.y).toBeCloseTo(cy, 6);

    // ASC + 270° -> top (12 o'clock)
    const pTop = eclipticToSvg(asc + 270, asc, cx, cy, r);
    expect(pTop.x).toBeCloseTo(cx, 6);
    expect(pTop.y).toBeCloseTo(cy - r, 6);
  });
});

describe('Stellium Glyph Collision Avoidance (FR-007)', () => {
  it('separates all 13 points in the 1962 Aquarius 7-planet stellium with zero overlap', () => {
    // Exact ecliptic longitudes from C21-newdelhi-1962-stellium (5 planets inside 3.0°!)
    const c21Bodies: GlyphInput[] = [
      { point: 'sun', longitude: 315.7063 },
      { point: 'moon', longitude: 315.6098 },
      { point: 'mercury', longitude: 316.9343 },
      { point: 'venus', longitude: 317.7666 },
      { point: 'mars', longitude: 302.3596 },
      { point: 'jupiter', longitude: 318.6133 },
      { point: 'saturn', longitude: 303.8051 },
      { point: 'uranus', longitude: 149.0476 },
      { point: 'neptune', longitude: 223.4697 },
      { point: 'pluto', longitude: 159.4245 },
      { point: 'north_node', longitude: 138.0303 },
      { point: 'chiron', longitude: 335.0197 },
      { point: 'part_of_fortune', longitude: 287.5753 },
    ];

    const minSep = 9.0;
    const resolved = resolveGlyphAngles(c21Bodies, minSep);
    expect(resolved).toHaveLength(13);

    // Assert zero pairwise overlap across the entire circle.
    for (let i = 0; i < resolved.length; i += 1) {
      for (let j = i + 1; j < resolved.length; j += 1) {
        const sep = angularDistance(
          resolved[i]!.displayLongitude,
          resolved[j]!.displayLongitude,
        );
        expect(sep).toBeGreaterThanOrEqual(minSep - 0.1);
      }
    }

    // Exact longitudes for tick marks must remain completely unaltered.
    const sun = resolved.find((r) => r.point === 'sun');
    expect(sun?.exactLongitude).toBeCloseTo(315.7063, 4);
    expect(sun?.shifted).toBe(true);
  });

  it('resolves tight stellium straddling 0° Aries wraparound without overlap', () => {
    const cuspCluster: GlyphInput[] = [
      { point: 'sun', longitude: 358.2 },
      { point: 'moon', longitude: 359.6 },
      { point: 'mercury', longitude: 0.4 },
      { point: 'venus', longitude: 1.8 },
    ];

    const minSep = 8.5;
    const resolved = resolveGlyphAngles(cuspCluster, minSep);

    for (let i = 0; i < resolved.length; i += 1) {
      for (let j = i + 1; j < resolved.length; j += 1) {
        const sep = angularDistance(
          resolved[i]!.displayLongitude,
          resolved[j]!.displayLongitude,
        );
        expect(sep).toBeGreaterThanOrEqual(minSep - 0.1);
      }
    }
  });
});
