import { describe, expect, it } from 'vitest';
import { Quaternion, Vector3 } from 'three';
import type { SolveSummary } from '../src/lib/api/SolveSummary';
import type { WrittenTurn } from '../src/lib/api/WrittenTurn';
import { NORMALS, type Turn } from '../src/lib/cube/cube';
import type { Held } from '../src/lib/cube/scheme';
import { TurnPlayer } from '../src/lib/cube3d/player';
import { angleOf, rolled, rollOf } from '../src/lib/cube3d/roll';
import { days, firstOf, marks, shelfOf, spread, surprise } from '../src/lib/state/famous';

/** Made up, like every solve here. */
const solve = (id: string, more: Partial<SolveSummary> = {}): SolveSummary => ({
  id, source: 'famous', player: 'Molly', ms: 9000, competition: 'Kitchen Table Open', date: '2012-05-05', until: null,
  at: null, one_handed: false, average: false, record: null, first_under: null, turns: null, has_scramble: false,
  is_new: false, ...more,
});
const ids = (solves: SolveSummary[]) => solves.map((s) => s.id).join(' ');

describe('ways to look at the library', () => {
  const all = [
    solve('a', { ms: 8000, record: 'world' }),
    solve('b', { player: 'Bo', date: '2020-01-01', record: 'national', is_new: true }),
    solve('c', { ms: 7000, competition: 'Bus 10', date: '2012-07-01' }),
    solve('d', { competition: 'Bus 9' }),
    solve('own', { source: 'own', competition: null, date: null, at: 5 }),
    solve('best', { source: 'smart_cube', competition: null, date: null, at: 1 }),
  ];
  it('sorts each one in its own way', () => {
    expect(ids(shelfOf(all, 'records', null).solves)).toBe('b a');
    expect(shelfOf(all, 'players', 'Molly')).toMatchObject({
      groups: [{ name: 'Bo', count: 1, isNew: true }, { name: 'Molly', count: 3, isNew: false }],
      group: 'Molly',
    });
    expect(ids(shelfOf(all, 'players', 'Molly').solves)).toBe('c a d');
    expect(shelfOf(all, 'competitions', null).groups.map((g) => g.name)).toEqual(['Bus 9', 'Bus 10', 'Kitchen Table Open']);
    expect(shelfOf(all, 'years', 'gone')).toMatchObject({ group: '2020', groups: [{ name: '2020' }, { name: '2012' }] });
    expect(ids(shelfOf(all, 'yours', null).solves)).toBe('best own');
  });
  it('copes with an empty library', () => {
    for (const way of ['records', 'players', 'competitions', 'years', 'yours'] as const) {
      expect(shelfOf([], way, 'x')).toEqual({ groups: [], group: null, solves: [] });
    }
    expect(firstOf([])).toBeUndefined();
    expect(surprise(all, null)).toBeUndefined();
  });
  it('begins at the newest record, and picks surprises with turns', () => {
    expect(firstOf(all)?.id).toBe('b');
    const some = [solve('x', { turns: 40 }), solve('y', { turns: 50 }), solve('z')];
    expect(surprise(some, 'x', () => 0.99)?.id).toBe('y');
    expect(surprise(some.slice(0, 1), 'x')?.id).toBe('x');
  });
});

it('names what is special', () => {
  const s = solve('a', { record: 'world', first_under: 5, one_handed: true, average: true });
  expect(marks(s)).toEqual(['First under 5 seconds', 'World record', 'Average of 5', 'One-handed']);
  expect(marks(s, true)).toEqual(['First under 5', 'Average of 5', 'One-handed']);
  expect(days(solve('a', { date: '2018-11-24' }))).toMatch(/24/);
  expect(days(solve('a', { date: '2026-10-05', until: '2026-10-06' }))).toMatch(/5.*6/);
});

const turn = (name: string, turns: string[], ms: number | null = null): WrittenTurn => ({ name, turns, hold: { up: 'U', front: 'F' }, ms });

it('spreads the turns evenly over the real time', () => {
  const [x, r, m] = [turn('x', []), turn('R', ['R']), turn('M', ["L'", 'R'])];
  expect(spread([x, x, r, m, x, r, x], 1000)).toEqual([0, 0, 250, 500, 750, 1000, 1000]);
  expect(spread([r, m, r], 1000)).toEqual([333, 667, 1000]);
  expect(spread([turn('R', ['R'], 0), turn('U', ['U'], 700)], 1000)).toEqual([0, 700]);
  expect(spread([], 1000)).toEqual([]);
});

describe('a cube that turns along', () => {
  const start: Held = { up: 'U', front: 'F' };
  const both: Turn['quarters'][] = [1, 2, 3];
  const after: Record<string, Held[]> = {
    // Turned like R, once, twice and three times. The same like U and F.
    R: [{ up: 'F', front: 'D' }, { up: 'D', front: 'B' }, { up: 'B', front: 'U' }],
    U: [{ up: 'U', front: 'R' }, { up: 'U', front: 'B' }, { up: 'U', front: 'L' }],
    F: [{ up: 'L', front: 'F' }, { up: 'D', front: 'F' }, { up: 'R', front: 'F' }],
  };
  const opposite = { R: 'L', U: 'D', F: 'B' } as const;
  /** Where a layer has come after a part of the way, seen from outside of the cube. */
  const seen = (t: Turn, held: Held, progress: number) => {
    const roll = rollOf([start, held]);
    const own = new Quaternion().setFromAxisAngle(new Vector3(...NORMALS[t.face]), angleOf(t, roll) * progress);
    return rolled(roll, progress).multiply(own);
  };
  it.each(['R', 'U', 'F'] as const)('leaves the far layer of a wide turn like %s where it is', (face) => {
    for (const quarters of both) {
      const held = after[face]![quarters - 1]!;
      for (const progress of [0, 0.3, 0.7, 1]) {
        expect(seen({ face: opposite[face], quarters }, held, progress).angleTo(new Quaternion())).toBeCloseTo(0, 5);
        // For a middle turn, the near layer turns back.
        const back = (4 - quarters) as Turn['quarters'];
        expect(seen({ face, quarters: back }, held, progress).angleTo(new Quaternion())).toBeCloseTo(0, 5);
      }
    }
  });
  it('is held as told once the turns are done', () => {
    const p = new TurnPlayer();
    p.set('x');
    p.push([], 'x', 0, after['R']![0]);
    expect(p.moving).toBe(true);
    expect(p.holds).toEqual([start, after['R']![0]]);
    p.at(1000);
    expect(p.holds).toEqual([after['R']![0], after['R']![0]]);
    p.set('y');
    expect(p.holds).toEqual([start, start]);
  });
});
