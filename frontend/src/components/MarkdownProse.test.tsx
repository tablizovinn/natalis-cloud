// SPDX-License-Identifier: AGPL-3.0-or-later

import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { MarkdownProse } from './MarkdownProse';

describe('MarkdownProse', () => {
  it('renders H1-H4 headings, horizontal rules, bullets, inline bold/code, and pipe tables safely', () => {
    const sample = [
      '# Synastry Overview',
      '## Core Theme',
      '### Emotional Bond',
      '#### Subtle Note',
      '---',
      '- **Sun** in Leo with `0.5°` orb',
      '* Moon trine Venus',
      '*All placements below are treated as supplied.*',
      '',
      '| Aspect | Strength | Notes |',
      '| --- | :---: | ---: |',
      '| **Sun Trine Moon** | High | Natural warmth |',
      '| Mars Square Pluto | Intense | Power tension |',
    ].join('\n');

    const { container } = render(<MarkdownProse text={sample} />);

    expect(screen.getByRole('heading', { level: 2, name: 'Synastry Overview' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 3, name: 'Core Theme' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 4, name: 'Emotional Bond' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 5, name: 'Subtle Note' })).toBeInTheDocument();
    expect(container.querySelector('hr.md-hr')).not.toBeNull();

    const listItems = screen.getAllByRole('listitem');
    expect(listItems).toHaveLength(2);
    expect(listItems[0]).toHaveTextContent('Sun in Leo with 0.5° orb');
    expect(container.querySelector('code')?.textContent).toBe('0.5°');
    expect(container.querySelector('em')?.textContent).toBe(
      'All placements below are treated as supplied.',
    );

    const table = screen.getByRole('table');
    expect(table).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Aspect' })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Strength' })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Notes' })).toBeInTheDocument();
    expect(screen.getByRole('cell', { name: 'Sun Trine Moon' })).toBeInTheDocument();
    expect(screen.getByRole('cell', { name: 'Power tension' })).toBeInTheDocument();

    // Verify no raw Markdown tokens leaked into rendered text.
    const rendered = container.textContent ?? '';
    expect(rendered).not.toContain('###');
    expect(rendered).not.toContain('**');
    expect(rendered).not.toContain('| ---');
  });

  it('does not interpret single pipes in prose as tables', () => {
    render(<MarkdownProse text="Day chart | Sect light: Sun" />);
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(screen.getByText('Day chart | Sect light: Sun')).toBeInTheDocument();
  });
});
