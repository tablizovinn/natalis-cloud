// SPDX-License-Identifier: AGPL-3.0-or-later

export interface PartnerBFormState {
  labelA: string;
  labelB: string;
  date: string;
  time: string;
  unknownTime: boolean;
  cityQuery: string;
  latitude: string;
  longitude: string;
  timezone: string;
}

export const DEFAULT_PARTNER_B: PartnerBFormState = {
  labelA: 'Person A',
  labelB: 'Sydney 1995',
  date: '1995-12-25',
  time: '18:00:00',
  unknownTime: false,
  cityQuery: 'Sydney, AU',
  latitude: '-33.8688',
  longitude: '151.2093',
  timezone: 'Australia/Sydney',
};
