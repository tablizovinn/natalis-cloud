// SPDX-License-Identifier: AGPL-3.0-or-later

import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { TimezoneSelect } from './TimezoneSelect';

describe('TimezoneSelect', () => {
  it('renders region optgroups including UTC and Asia/Manila and fires onChange', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();

    render(<TimezoneSelect id="tz-test" value="UTC" onChange={onChange} />);

    const select = screen.getByRole('combobox');
    expect(select).toHaveValue('UTC');

    const utcOption = screen.getByRole('option', { name: /UTC \(UTC\+00:00\)/i });
    expect(utcOption).toBeInTheDocument();
    const manilaOption = screen.getByRole('option', { name: /Asia\/Manila \(UTC\+08:00\)/i });
    expect(manilaOption).toBeInTheDocument();

    expect(select.querySelector('optgroup[label="Common / UTC"]')).not.toBeNull();
    expect(select.querySelector('optgroup[label="Asia"]')).not.toBeNull();

    await user.selectOptions(select, 'Asia/Manila');
    expect(onChange).toHaveBeenCalledWith('Asia/Manila');
  });

  it('preserves a custom or legacy IANA timezone value under Current optgroup', () => {
    render(<TimezoneSelect id="tz-legacy" value="Legacy/Custom_Zone" onChange={vi.fn()} />);

    const select = screen.getByRole('combobox');
    expect(select).toHaveValue('Legacy/Custom_Zone');
    expect(
      select.querySelector('optgroup[label="Current"] option[value="Legacy/Custom_Zone"]'),
    ).not.toBeNull();
  });
});
