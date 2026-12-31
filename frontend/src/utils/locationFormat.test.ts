// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import type { LocationRecord } from '../types/chart';
import { formatLocationLabel, formatLocationSubline } from './locationFormat';

function makeLoc(overrides: Partial<LocationRecord>): LocationRecord {
  return {
    geoname_id: 1,
    name: 'Testville',
    asciiname: 'Testville',
    country_code: 'US',
    admin1_code: '',
    latitude: 0,
    longitude: 0,
    timezone: 'UTC',
    population: 1000,
    ...overrides,
  };
}

describe('locationFormat', () => {
  it('formats Manila, Philippines without redundant Metro Manila', () => {
    const loc = makeLoc({
      name: 'Manila',
      asciiname: 'Manila',
      country_code: 'PH',
      admin1_code: 'NCR',
    });
    expect(formatLocationLabel(loc)).toBe('Manila, Philippines');
    expect(formatLocationSubline(loc)).toBe('Philippines');
  });

  it('expands US state abbreviations', () => {
    const loc = makeLoc({
      name: 'Manila',
      asciiname: 'Manila',
      country_code: 'US',
      admin1_code: 'AR',
    });
    expect(formatLocationLabel(loc)).toBe('Manila, Arkansas, United States');
    expect(formatLocationSubline(loc)).toBe('Arkansas, United States');
  });

  it('expands Philippine GeoNames region codes', () => {
    const loc = makeLoc({
      name: 'Virac',
      asciiname: 'Virac',
      country_code: 'PH',
      admin1_code: '05',
    });
    expect(formatLocationLabel(loc)).toBe('Virac, Bicol, Philippines');
    expect(formatLocationSubline(loc)).toBe('Bicol, Philippines');
  });

  it('uses explicit OSM fallback region_name and country_name', () => {
    const loc = makeLoc({
      geoname_id: -41759455,
      name: 'Manambrag',
      asciiname: 'Manambrag',
      country_code: 'PH',
      admin1_code: '',
      region_name: 'San Andres, Catanduanes',
      country_name: 'Philippines',
      source: 'osm',
    });
    expect(formatLocationLabel(loc)).toBe('Manambrag, San Andres, Catanduanes, Philippines');
    expect(formatLocationSubline(loc)).toBe('San Andres, Catanduanes, Philippines');
  });

  it('expands GB constituent country codes', () => {
    const loc = makeLoc({
      name: 'London',
      asciiname: 'London',
      country_code: 'GB',
      admin1_code: 'ENG',
    });
    expect(formatLocationLabel(loc)).toBe('London, England, United Kingdom');
    expect(formatLocationSubline(loc)).toBe('England, United Kingdom');
  });

  it('hides opaque numeric admin1 codes for unmapped countries', () => {
    const loc = makeLoc({
      name: 'Paris',
      asciiname: 'Paris',
      country_code: 'FR',
      admin1_code: '11',
    });
    expect(formatLocationLabel(loc)).toBe('Paris, France');
    expect(formatLocationSubline(loc)).toBe('France');
  });

  it('deduplicates city-state names like Singapore', () => {
    const loc = makeLoc({
      name: 'Singapore',
      asciiname: 'Singapore',
      country_code: 'SG',
      admin1_code: '00',
    });
    expect(formatLocationLabel(loc)).toBe('Singapore');
    expect(formatLocationSubline(loc)).toBe('');
  });
});
