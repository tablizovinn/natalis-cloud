// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import {
  formatDecimalCoord,
  isPlainDecimal,
  parseCoordinate,
  parseCoordinatePair,
} from './coordinates';

describe('coordinate parsing utilities', () => {
  it('parses exact user DMS coordinates and formats decimal strings cleanly', () => {
    const lat = parseCoordinate(`13°44'12.7"N`, 'lat');
    const lon = parseCoordinate(`124°06'21.6"E`, 'lon');

    expect(lat).not.toBeNull();
    expect(lon).not.toBeNull();
    expect(lat!).toBeCloseTo(13.73686111, 6);
    expect(lon!).toBeCloseTo(124.106, 6);
    expect(formatDecimalCoord(lat!)).toBe('13.736861');
    expect(formatDecimalCoord(lon!)).toBe('124.106');
  });

  it('parses full Google Maps coordinate pairs in forward and reversed orders', () => {
    const pairSpace = parseCoordinatePair(`13°44'12.7"N 124°06'21.6"E`);
    expect(pairSpace).not.toBeNull();
    expect(pairSpace!.latitude).toBeCloseTo(13.73686111, 6);
    expect(pairSpace!.longitude).toBeCloseTo(124.106, 6);

    const pairComma = parseCoordinatePair(`13°44'12.7"N, 124°06'21.6"E`);
    expect(pairComma).not.toBeNull();
    expect(pairComma!.latitude).toBeCloseTo(13.73686111, 6);
    expect(pairComma!.longitude).toBeCloseTo(124.106, 6);

    const pairReversed = parseCoordinatePair(`124°06'21.6"E 13°44'12.7"N`);
    expect(pairReversed).not.toBeNull();
    expect(pairReversed!.latitude).toBeCloseTo(13.73686111, 6);
    expect(pairReversed!.longitude).toBeCloseTo(124.106, 6);

    const pairLeadingHemi = parseCoordinatePair(`N 13°44'12.7" E 124°06'21.6"`);
    expect(pairLeadingHemi).not.toBeNull();
    expect(pairLeadingHemi!.latitude).toBeCloseTo(13.73686111, 6);
    expect(pairLeadingHemi!.longitude).toBeCloseTo(124.106, 6);

    const pairDecimalComma = parseCoordinatePair('13.736861, 124.106');
    expect(pairDecimalComma).toEqual({ latitude: 13.736861, longitude: 124.106 });

    const pairDecimalSpace = parseCoordinatePair('13.736861 124.106');
    expect(pairDecimalSpace).toEqual({ latitude: 13.736861, longitude: 124.106 });
  });

  it('supports S/W hemispheres, leading hemispheres, DM, Unicode primes, and d/m/s', () => {
    expect(parseCoordinate(`S 33°52'07.7"`, 'lat')).toBeCloseTo(-33.868806, 5);
    expect(parseCoordinate(`74°00'21.6"W`, 'lon')).toBeCloseTo(-74.006, 5);
    expect(parseCoordinate(`51°30.444'N`, 'lat')).toBeCloseTo(51.5074, 5);
    expect(parseCoordinate(`13° 44′ 12.7″ N`, 'lat')).toBeCloseTo(13.736861, 5);
    expect(parseCoordinate(`13d 44m 12.7s N`, 'lat')).toBeCloseTo(13.736861, 5);
    expect(parseCoordinate(`−13°44'12.7"`, 'lat')).toBeCloseTo(-13.736861, 5);
    expect(parseCoordinate(`13.7369° N`, 'lat')).toBeCloseTo(13.7369, 4);
    expect(parseCoordinate(`74.006W`, 'lon')).toBeCloseTo(-74.006, 4);
    expect(isPlainDecimal('-0.1278')).toBe(true);
    expect(isPlainDecimal(`13°44'12.7"N`)).toBe(false);
    expect(formatDecimalCoord(-0)).toBe('0');
  });

  it('rejects out-of-range values, wrong axes, invalid min/sec, signed+hemi, and city names', () => {
    expect(parseCoordinate('95°N', 'lat')).toBeNull();
    expect(parseCoordinate('185°E', 'lon')).toBeNull();
    expect(parseCoordinate(`124°06'21.6"E`, 'lat')).toBeNull();
    expect(parseCoordinate(`13°44'12.7"N`, 'lon')).toBeNull();
    expect(parseCoordinate(`13°60'00"N`, 'lat')).toBeNull();
    expect(parseCoordinate(`13°44'60"N`, 'lat')).toBeNull();
    expect(parseCoordinate(`-13°44'12.7"N`, 'lat')).toBeNull();
    expect(parseCoordinate('', 'lat')).toBeNull();

    expect(parseCoordinatePair('New York')).toBeNull();
    expect(parseCoordinatePair('29 Palms')).toBeNull();
    expect(parseCoordinatePair('London, GB')).toBeNull();
  });
});
