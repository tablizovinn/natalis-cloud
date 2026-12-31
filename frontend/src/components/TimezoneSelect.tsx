// SPDX-License-Identifier: AGPL-3.0-or-later

import { useMemo } from 'react';
import { getTimezoneGroups, isKnownTimezone } from '../utils/timezones';

interface TimezoneSelectProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  required?: boolean;
  disabled?: boolean;
}

export function TimezoneSelect({
  id,
  value,
  onChange,
  required,
  disabled,
}: TimezoneSelectProps) {
  const groups = useMemo(() => getTimezoneGroups(), []);
  const trimmed = value.trim();
  const showCustom = trimmed.length > 0 && !isKnownTimezone(trimmed);

  return (
    <select
      id={id}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      required={required}
      disabled={disabled}
    >
      {showCustom && (
        <optgroup label="Current">
          <option value={value}>{value}</option>
        </optgroup>
      )}
      {groups.map((group) => (
        <optgroup key={group.region} label={group.region}>
          {group.options.map((opt) => (
            <option key={opt.value} value={opt.value}>
              {opt.label}
            </option>
          ))}
        </optgroup>
      ))}
    </select>
  );
}
