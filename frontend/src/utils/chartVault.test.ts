// SPDX-License-Identifier: AGPL-3.0-or-later

import { beforeEach, describe, expect, it } from 'vitest';
import {
  clearSavedCharts,
  deleteSavedChart,
  exportSavedChartsJson,
  importSavedChartsJson,
  listSavedCharts,
  saveChartEntry,
} from './chartVault';

describe('client-side Chart Vault (IndexedDB / memory fallback)', () => {
  beforeEach(async () => {
    await clearSavedCharts();
  });

  it('saves, lists newest-first, and deletes chart entries', async () => {
    const first = await saveChartEntry({
      name: 'London J2000',
      cityLabel: 'London, GB',
      date: '2000-01-01',
      time: '12:00:00',
      unknownTime: false,
      timezone: 'Europe/London',
      latitude: 51.5074,
      longitude: -0.1278,
      zodiacMode: 'tropical',
      houseSystem: 'placidus',
      polarFallback: 'porphyry',
      nodeMode: 'true',
      includeMinor: false,
      savedAt: 1000,
    });

    const second = await saveChartEntry({
      name: 'Manila Birth',
      cityLabel: 'Manila, PH',
      date: '2001-08-18',
      time: '16:00:00',
      unknownTime: false,
      timezone: 'Asia/Manila',
      latitude: 13.736861,
      longitude: 124.106,
      zodiacMode: 'tropical',
      houseSystem: 'placidus',
      polarFallback: 'porphyry',
      nodeMode: 'true',
      includeMinor: false,
      savedAt: 2000,
    });

    const listed = await listSavedCharts();
    expect(listed).toHaveLength(2);
    expect(listed[0]?.id).toBe(second.id);
    expect(listed[1]?.id).toBe(first.id);

    await deleteSavedChart(second.id);
    const afterDelete = await listSavedCharts();
    expect(afterDelete).toHaveLength(1);
    expect(afterDelete[0]?.name).toBe('London J2000');
  });

  it('round-trips JSON export and import including DMS coordinates', async () => {
    await saveChartEntry({
      name: 'Primary Chart',
      cityLabel: 'Virac, PH',
      date: '2001-08-18',
      time: '16:00:00',
      unknownTime: false,
      timezone: 'Asia/Manila',
      latitude: 13.736861,
      longitude: 124.106,
      zodiacMode: 'sidereal_lahiri',
      houseSystem: 'whole_sign',
      polarFallback: 'whole_sign',
      nodeMode: 'mean',
      includeMinor: true,
    });

    const exported = exportSavedChartsJson(await listSavedCharts());
    await clearSavedCharts();
    expect(await listSavedCharts()).toHaveLength(0);

    const res = await importSavedChartsJson(exported);
    expect(res.imported).toBe(1);
    expect(res.entries[0]?.name).toBe('Primary Chart');
    expect(res.entries[0]?.zodiacMode).toBe('sidereal_lahiri');
    expect(res.entries[0]?.includeMinor).toBe(true);

    // Also accepts a raw array with DMS coordinate strings.
    const dmsRes = await importSavedChartsJson(
      JSON.stringify([
        {
          name: 'DMS Import',
          date: '1999-05-12',
          time: '09:30',
          timezone: 'Asia/Manila',
          latitude: `13°44'12.7"N`,
          longitude: `124°06'21.6"E`,
        },
      ]),
    );
    expect(dmsRes.imported).toBe(1);
    const imported = dmsRes.entries.find((e) => e.name === 'DMS Import');
    expect(imported?.latitude).toBeCloseTo(13.736861, 5);
    expect(imported?.longitude).toBeCloseTo(124.106, 5);
    expect(imported?.time).toBe('09:30:00');
  });

  it('rejects malformed JSON, missing envelopes, and invalid coordinates', async () => {
    await expect(importSavedChartsJson('{not-json')).rejects.toThrow(/Invalid JSON/i);
    await expect(importSavedChartsJson('{"foo": 123}')).rejects.toThrow(/Invalid vault format/i);
    await expect(
      importSavedChartsJson(
        JSON.stringify([
          { name: 'Bad Lat', date: '2000-01-01', timezone: 'UTC', latitude: 95, longitude: 0 },
        ]),
      ),
    ).rejects.toThrow(/invalid latitude\/longitude/i);
    await expect(
      importSavedChartsJson(
        JSON.stringify([
          { name: 'Bad Date', date: '01/01/2000', timezone: 'UTC', latitude: 10, longitude: 20 },
        ]),
      ),
    ).rejects.toThrow(/invalid date/i);
  });
});
