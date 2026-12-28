import { describe, expect, it } from 'vitest';
import { applyTurn, SOLVED, type Turn } from '../src/lib/cube/cube';
import { TurnPlayer } from '../src/lib/cube3d/player';

const R: Turn = { face: 'R', quarters: 1 };

describe('turn player', () => {
  it('shows a turn from start to finish', () => {
    const p = new TurnPlayer();
    p.set(SOLVED);
    const done = applyTurn(SOLVED, R);
    p.push([R], done, 1000);
    expect(p.at(1000)).toMatchObject({ cube: SOLVED, turns: [R], progress: 0 });
    const middle = p.at(1140).progress;
    expect(middle).toBeGreaterThan(0.3);
    expect(middle).toBeLessThan(0.7);
    expect(p.at(1300)).toEqual({ cube: done, turns: [], progress: 0 });
    expect(p.moving).toBe(false);
  });

  it('never falls behind a fast run', () => {
    for (const every of [10, 40, 80, 220]) {
      const p = new TurnPlayer();
      p.set(SOLVED);
      let cube = SOLVED;
      const cubes = [cube];
      let now = 0;
      for (let n = 0; n < 60; n++) {
        now = n * every;
        cube = applyTurn(cube, { face: n % 2 ? 'U' : 'R', quarters: 1 });
        cubes.push(cube);
        p.push([R], cube, now);
        const shown = cubes.lastIndexOf(p.at(now).cube!);
        expect(cubes.length - 1 - shown, `every ${every} ms, step ${n}`).toBeLessThanOrEqual(4);
      }
      expect(p.at(now + 300).cube).toBe(cube);
    }
  });

  it('catches up in one frame after a long wait', () => {
    const p = new TurnPlayer();
    p.set(SOLVED);
    let cube = SOLVED;
    for (let n = 0; n < 3; n++) p.push([R], (cube = applyTurn(cube, R)), n);
    expect(p.at(60_000)).toEqual({ cube, turns: [], progress: 0 });
  });

  it('skips the movement when asked to keep still, and can jump to the end', () => {
    const p = new TurnPlayer();
    const done = applyTurn(SOLVED, R);
    p.still = true;
    p.push([R], done, 0);
    expect(p.moving).toBe(false);
    expect(p.at(0).cube).toBe(done);
    p.still = false;
    p.push([R], applyTurn(done, R), 10);
    p.finish();
    expect(p.at(10).cube).toBe(applyTurn(done, R));
  });
});
