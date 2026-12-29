import { expect, it } from 'vitest';
import type { RaceNow } from '../src/lib/api/RaceNow';
import { phaseText, writtenDone } from '../src/lib/state/race';

const race = (more: Partial<RaceNow>): RaceNow => ({
  against: { kind: 'machine', level: 'even' }, two_cubes: false, phase: 'done', scramble: null, rival_ms: 20_000,
  limited: false, clock_ms: null, note: null, result: null, ...more,
});

it('says who won, by the hundredths that everybody sees', () => {
  expect(phaseText(race({ result: { ms: 18_759, won: true, even_ms: 19_200 } }))).toBe('You won by 1.25 s. Even is 19.20 now.');
  expect(phaseText(race({ result: { ms: 21_500, won: false, even_ms: null } }))).toBe('1.50 s behind the machine.');
  const ada = race({ against: { kind: 'solve', name: 'Ada' }, result: { ms: 21_500, won: false, even_ms: null } });
  expect(phaseText(ada)).toBe('1.50 s behind Ada.');
  expect(phaseText(race({ note: 'Alone.', result: { ms: 21_500, won: null, even_ms: null } }))).toBe('Alone.');
});

it('finds the turn that a person wrote from the steps of the motors', () => {
  const written = [['x', 0], ['R', 1], ['M', 2], ['y', 0], ['U', 1], ['z', 0]].map(([text, steps]) => ({ text: String(text), steps: Number(steps), hold: { up: 'U', front: 'F' } as const }));
  const done = (steps: number) => written[writtenDone({ written }, steps)]?.text;
  expect([0, 1, 2, 3, 4].map(done)).toEqual(['R', 'M', 'M', 'U', undefined]);
});
