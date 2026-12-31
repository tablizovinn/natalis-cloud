// SPDX-License-Identifier: AGPL-3.0-or-later

//! Human-readable formatting for GeoNames and OpenStreetMap fallback location records.

import type { LocationRecord } from '../types/chart';

const REGION_DISPLAY_NAMES: Intl.DisplayNames | null = (() => {
  try {
    if (typeof Intl !== 'undefined' && typeof Intl.DisplayNames === 'function') {
      return new Intl.DisplayNames(['en'], { type: 'region' });
    }
  } catch {
    // Fallback to raw ISO code below.
  }
  return null;
})();

const COUNTRY_OVERRIDES: Readonly<Record<string, string>> = {
  XK: 'Kosovo',
};

const US_STATES: Readonly<Record<string, string>> = {
  AL: 'Alabama',
  AK: 'Alaska',
  AZ: 'Arizona',
  AR: 'Arkansas',
  CA: 'California',
  CO: 'Colorado',
  CT: 'Connecticut',
  DE: 'Delaware',
  DC: 'District of Columbia',
  FL: 'Florida',
  GA: 'Georgia',
  HI: 'Hawaii',
  ID: 'Idaho',
  IL: 'Illinois',
  IN: 'Indiana',
  IA: 'Iowa',
  KS: 'Kansas',
  KY: 'Kentucky',
  LA: 'Louisiana',
  ME: 'Maine',
  MD: 'Maryland',
  MA: 'Massachusetts',
  MI: 'Michigan',
  MN: 'Minnesota',
  MS: 'Mississippi',
  MO: 'Missouri',
  MT: 'Montana',
  NE: 'Nebraska',
  NV: 'Nevada',
  NH: 'New Hampshire',
  NJ: 'New Jersey',
  NM: 'New Mexico',
  NY: 'New York',
  NC: 'North Carolina',
  ND: 'North Dakota',
  OH: 'Ohio',
  OK: 'Oklahoma',
  OR: 'Oregon',
  PA: 'Pennsylvania',
  RI: 'Rhode Island',
  SC: 'South Carolina',
  SD: 'South Dakota',
  TN: 'Tennessee',
  TX: 'Texas',
  UT: 'Utah',
  VT: 'Vermont',
  VA: 'Virginia',
  WA: 'Washington',
  WV: 'West Virginia',
  WI: 'Wisconsin',
  WY: 'Wyoming',
};

const PH_REGIONS: Readonly<Record<string, string>> = {
  NCR: 'Metro Manila',
  '01': 'Ilocos',
  '02': 'Cagayan Valley',
  '03': 'Central Luzon',
  '05': 'Bicol',
  '06': 'Western Visayas',
  '07': 'Central Visayas',
  '08': 'Eastern Visayas',
  '09': 'Zamboanga Peninsula',
  '10': 'Northern Mindanao',
  '11': 'Davao',
  '12': 'Soccsksargen',
  '13': 'Caraga',
  '14': 'Cordillera',
  '15': 'Bangsamoro',
  '40': 'Calabarzon',
  '41': 'Mimaropa',
  '66': 'Bangsamoro',
};

const GB_COUNTRIES: Readonly<Record<string, string>> = {
  ENG: 'England',
  SCT: 'Scotland',
  WLS: 'Wales',
  NIR: 'Northern Ireland',
};

const CA_PROVINCES: Readonly<Record<string, string>> = {
  '01': 'Alberta',
  '02': 'British Columbia',
  '03': 'Manitoba',
  '04': 'New Brunswick',
  '05': 'Newfoundland and Labrador',
  '07': 'Nova Scotia',
  '08': 'Ontario',
  '09': 'Prince Edward Island',
  '10': 'Quebec',
  '11': 'Saskatchewan',
  '12': 'Yukon',
  '13': 'Northwest Territories',
  '14': 'Nunavut',
};

const AU_STATES: Readonly<Record<string, string>> = {
  '01': 'Australian Capital Territory',
  '02': 'New South Wales',
  '03': 'Northern Territory',
  '04': 'Queensland',
  '05': 'South Australia',
  '06': 'Tasmania',
  '07': 'Victoria',
  '08': 'Western Australia',
};

const ADMIN1_BY_COUNTRY: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  US: US_STATES,
  PH: PH_REGIONS,
  GB: GB_COUNTRIES,
  CA: CA_PROVINCES,
  AU: AU_STATES,
};

export function formatCountryName(countryCode: string, explicitCountry?: string): string {
  const explicit = explicitCountry?.trim();
  if (explicit) return explicit;
  const code = countryCode.trim().toUpperCase();
  if (!code) return '';
  const override = COUNTRY_OVERRIDES[code];
  if (override) return override;
  if (REGION_DISPLAY_NAMES) {
    try {
      const resolved = REGION_DISPLAY_NAMES.of(code);
      if (resolved && resolved.trim().length > 0 && resolved !== code) {
        return resolved;
      }
    } catch {
      // Ignore invalid region code and return raw code.
    }
  }
  return code;
}

export function formatRegionName(loc: LocationRecord): string | null {
  const explicit = loc.region_name?.trim();
  if (explicit) return explicit;

  const admin1 = loc.admin1_code.trim();
  if (!admin1) return null;

  const cc = loc.country_code.trim().toUpperCase();
  const mapped = ADMIN1_BY_COUNTRY[cc]?.[admin1.toUpperCase()] ?? ADMIN1_BY_COUNTRY[cc]?.[admin1];
  if (mapped) return mapped;

  // Hide opaque numeric GeoNames admin1 codes for countries without a static lookup table.
  if (/^\d+$/.test(admin1)) return null;
  return admin1;
}

export function formatLocationLabel(loc: LocationRecord): string {
  const name = loc.name.trim();
  const nameLower = name.toLowerCase();
  const country = formatCountryName(loc.country_code, loc.country_name);
  const countryLower = country.toLowerCase();
  const region = formatRegionName(loc);

  const parts: string[] = [];
  if (name) parts.push(name);

  if (region) {
    const regionLower = region.toLowerCase();
    const skipMetroManila = nameLower === 'manila' && regionLower === 'metro manila';
    if (!skipMetroManila && regionLower !== nameLower && regionLower !== countryLower) {
      parts.push(region);
    }
  }

  if (country && countryLower !== nameLower) {
    parts.push(country);
  }

  return parts.join(', ');
}

export function formatLocationSubline(loc: LocationRecord): string {
  const nameLower = loc.name.trim().toLowerCase();
  const country = formatCountryName(loc.country_code, loc.country_name);
  const countryLower = country.toLowerCase();
  const region = formatRegionName(loc);

  const parts: string[] = [];
  if (region) {
    const regionLower = region.toLowerCase();
    const skipMetroManila = nameLower === 'manila' && regionLower === 'metro manila';
    if (!skipMetroManila && regionLower !== nameLower && regionLower !== countryLower) {
      parts.push(region);
    }
  }

  if (country && countryLower !== nameLower) {
    parts.push(country);
  }

  return parts.join(', ');
}
