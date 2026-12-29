import { expect, it } from 'vitest';
import type { Face } from '../src/lib/api/Face';
import { schemeOf, USUAL } from '../src/lib/cube/scheme';
import { holdAtStart, holdsAfter } from '../src/lib/cube3d/hands';
import { takes } from '../src/lib/state/famous';

const turn = (text: string, steps: number, way: string) => ({ text, steps, hold: { up: way[0] as Face, front: way[1] as Face } });
/** x2 R M y U z, where the middle turn takes two steps. */
const plan = { written: [turn('x2', 0, 'DB'), turn('R', 1, 'DB'), turn('M', 2, 'BU'), turn('y', 0, 'BR'), turn('U', 1, 'BR'), turn('z', 0, 'LR')] };
const ways = (step: number, scheme = USUAL) => holdsAfter(plan, step, scheme).map((h) => h.up + h.front);

it('holds the cube as the person did, and turns all of it where they did', () => {
  const start = holdAtStart(plan, USUAL);
  expect(start.up + start.front).toBe('DB');
  // The whole cube turns along with the second half of the middle turn.
  expect([1, 2, 3, 4].map((step) => ways(step))).toEqual([['DB'], ['DB'], ['BU', 'BR'], ['BR', 'LR']]);
});

it('goes by color, however the cube lies in the machine', () => {
  // With yellow up and green in front, white is below and blue behind.
  expect(ways(1, schemeOf({ up: 'D', front: 'F' }))).toEqual(['UB']);
});

it('says how long it takes only if that is longer than the person needed', () => {
  const play = (watch: number, limited: boolean, slow = false) => ({ watch: { ms: watch, limited }, slow: { ms: 4 * watch, limited: slow } });
  expect(takes(play(9_800, false), 'corner', 'Standard tips')).toBeNull();
  expect(takes(play(39_830, true, true), 'corner', 'Standard tips')).toBe('Takes about 40 s with Standard tips, in slow motion too.');
  expect(takes(play(79_740, true), 'claw', 'First run')).toBe('Takes about 1 min 20 s at the speed First run.');
});
