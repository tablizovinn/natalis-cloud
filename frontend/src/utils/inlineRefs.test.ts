// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { buildSelectionFocus, parseInlineAstroRefs } from './inlineRefs';

describe('inlineRefs astrological reference parser', () => {
  it('parses glyph aspects, named aspects, and Planet in Sign placements', () => {
    const text = 'Your ☉ △ ♄ (0.03°) reinforces Moon in Scorpio and Venus square Mars.';
    const segments = parseInlineAstroRefs(text, false);
    const refs = segments.filter((s) => s.kind === 'ref');

    expect(refs).toHaveLength(3);
    expect(refs[0]?.display).toBe('☉ △ ♄ (0.03°)');
    expect(refs[0]?.highlight.aspectPair).toEqual(['sun', 'saturn']);
    expect(refs[1]?.display).toBe('Moon in Scorpio');
    expect(refs[1]?.highlight.points).toEqual(['moon']);
    expect(refs[2]?.display).toBe('Venus square Mars');
    expect(refs[2]?.highlight.aspectPair).toEqual(['venus', 'mars']);
  });

  it('omits Ascendant and Midheaven interactive pills in Unknown Birth Time mode', () => {
    const text = 'With Ascendant in Aries and Midheaven in Capricorn, Sun in Capricorn shines.';
    const known = parseInlineAstroRefs(text, false).filter((s) => s.kind === 'ref');
    const unknown = parseInlineAstroRefs(text, true).filter((s) => s.kind === 'ref');

    expect(known).toHaveLength(3);
    expect(unknown).toHaveLength(1);
    expect(unknown[0]?.display).toBe('Sun in Capricorn');
  });

  it('builds a selection Focus Pill with normalized excerpt', () => {
    const focus = buildSelectionFocus('  Saturn   builds\nlasting structure.  ', 'Core Identity');
    expect(focus.source).toBe('selection');
    expect(focus.label).toBe('Selection · Core Identity');
    expect(focus.excerpt).toBe('Saturn builds lasting structure.');
  });
});
