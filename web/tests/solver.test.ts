import { expect, it } from 'vitest';
import { between, randomCube, solve } from '../dev/solver';
import { applyTurns, SOLVED } from '../src/lib/cube/cube';

it('finds short turns between any two cubes', () => {
  for (let n = 0; n < 15; n++) {
    const [a, b] = [randomCube(), randomCube()];
    const toSolved = solve(a, 5);
    expect(applyTurns(a, toSolved)).toBe(SOLVED);
    const steps = between(a, b, 5);
    expect(applyTurns(a, steps)).toBe(b);
    expect(steps.length).toBeLessThanOrEqual(24);
  }
  expect(between(SOLVED, SOLVED)).toEqual([]);
  // Thirty searches take a while on a busy computer.
}, 60_000);
