import { describe, expect, it } from 'vitest';
import cases from '../dev/cases.json' with { type: 'json' };
import { drawingOf } from '../src/lib/cube/cases.ts';

const drawn = (set: 'pll' | 'oll' | 'f2l', id: string) => drawingOf(set, cases[set].find((c) => c.id === id)!.cube);

describe('drawings of the cases', () => {
  it('are all different', () => {
    for (const set of ['pll', 'oll', 'f2l'] as const) {
      const all = cases[set].map((c) => JSON.stringify(drawingOf(set, c.cube)));
      expect(new Set(all).size).toBe(all.length);
    }
  });
  it('show who trades places in a PLL', () => {
    const t = drawn('pll', 'T').arrows;
    expect(t.map((a) => a.both)).toEqual([true, true]);
    expect(drawn('pll', 'Ua').arrows.map((a) => a.both)).toEqual([false, false, false]);
    expect(drawn('pll', 'H').arrows).toHaveLength(2);
    expect(drawn('pll', 'Ga').arrows).toHaveLength(6);
  });
  it('show each piece of the top once in an OLL', () => {
    for (const c of cases.oll) {
      const { tiles, arrows } = drawingOf('oll', c.cube);
      // Every sticker of the top color is either in the top or on a side, and the squares without it are gray.
      expect(tiles.filter((t) => t.face === 'U')).toHaveLength(9);
      expect(tiles.filter((t) => t.face === null)).toHaveLength(tiles.length - 9);
      expect(arrows).toEqual([]);
    }
  });
  it('show the pair, and what is done already, in an F2L', () => {
    // The corner and the edge of one pair show five stickers in all, and up to all of them are in view.
    const { tiles } = drawn('f2l', '4');
    expect(tiles).toHaveLength(27);
    expect(tiles.some((t) => t.face === 'D')).toBe(true);
    expect(tiles.filter((t) => t.face === null).length).toBeGreaterThan(5);
  });
});
