// SPDX-License-Identifier: AGPL-3.0-or-later

const MIN_EPHE_DATE = '1800-01-01';
const MAX_EPHE_DATE = '2399-12-31';

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function nowLocalParts(): { date: string; time: string; tz: string } {
  const now = new Date();
  return {
    date: `${now.getFullYear()}-${pad2(now.getMonth() + 1)}-${pad2(now.getDate())}`,
    time: `${pad2(now.getHours())}:${pad2(now.getMinutes())}:00`,
    tz: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
  };
}

function parseIsoDateUtc(dateStr: string): Date {
  const parts = dateStr.split('-').map(Number);
  const y = parts[0] && Number.isFinite(parts[0]) ? parts[0] : 2000;
  const m = parts[1] && Number.isFinite(parts[1]) ? parts[1] : 1;
  const d = parts[2] && Number.isFinite(parts[2]) ? parts[2] : 1;
  return new Date(Date.UTC(y, m - 1, d));
}

function formatIsoDateUtc(d: Date): string {
  return `${String(d.getUTCFullYear()).padStart(4, '0')}-${pad2(d.getUTCMonth() + 1)}-${pad2(d.getUTCDate())}`;
}

export function shiftDateString(
  dateStr: string,
  delta: { years?: number; months?: number; days?: number },
  minDate?: string,
): string {
  const base = parseIsoDateUtc(dateStr);
  if (delta.years) {
    base.setUTCFullYear(base.getUTCFullYear() + delta.years);
  }
  if (delta.months) {
    base.setUTCMonth(base.getUTCMonth() + delta.months);
  }
  if (delta.days) {
    base.setUTCDate(base.getUTCDate() + delta.days);
  }
  let result = formatIsoDateUtc(base);
  const lower = minDate && minDate > MIN_EPHE_DATE ? minDate : MIN_EPHE_DATE;
  if (result < lower) result = lower;
  if (result > MAX_EPHE_DATE) result = MAX_EPHE_DATE;
  return result;
}
