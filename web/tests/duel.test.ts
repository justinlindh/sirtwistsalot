import { describe, expect, it } from 'vitest';
import type { Duel } from '../src/lib/api/Duel';
import { duelText, isSecret } from '../src/lib/state/duel';

const side = (player: string, ms: number | null) => ({ player, wins: 0, clock: null, running_ms: null, ms, unsure_ms: 0 });
const duel = (change: Partial<Duel>): Duel => ({
  sides: [side('Ada', null), side('Ben', null)], phase: 'ready', scramble: null, winner: null, note: null, ...change,
});

describe('a duel', () => {
  it('says who won, and by how much in hundredths', () => {
    const done = (a: number, b: number, winner: number | null) => duelText(duel({ phase: 'done', winner, sides: [side('Ada', a), side('Ben', b)] }));
    expect(done(12_349, 13_550, 0)).toBe('Ada wins by 1.21 s.');
    expect(done(13_550, 12_349, 1)).toBe('Ben wins by 1.21 s.');
    expect(done(12_341, 12_349, null)).toBe('A draw.');
  });
  it('says what it waits for', () => {
    expect(duelText(duel({ phase: 'swap' }))).toBe('This one is for Ada. Take it out without looking, and put in the one for Ben.');
    expect(duelText(duel({ phase: 'swap', note: 'That is still the first cube.' }))).toBe('That is still the first cube.');
  });
  it('is secret from the first turn of the scramble until both are done', () => {
    expect([null, duel({ phase: null }), duel({ phase: 'done' })].map(isSecret)).toEqual([false, false, false]);
    expect((['scramble', 'swap', 'other', 'ready'] as const).map((phase) => isSecret(duel({ phase })))).toEqual([true, true, true, true]);
  });
});
