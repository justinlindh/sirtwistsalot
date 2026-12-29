// Puts a duel into words.
import type { Duel } from '../api/Duel';
import { digits } from './times.ts';

/** One line about where it stands. */
export function duelText(duel: Duel): string {
  const [first, second] = duel.sides;
  switch (duel.phase) {
    case null:
      return 'That round came to nothing. The score stays.';
    case 'scramble':
      return `It scrambles the cube for ${first.player}.`;
    case 'swap':
      return duel.note ?? `This one is for ${first.player}. Take it out without looking, and put in the one for ${second.player}.`;
    case 'other':
      return `${second.player} gets the same scramble.`;
    case 'ready':
      return `The one inside is for ${second.player}. Ready when you both are.`;
    case 'done': {
      const winner = duel.winner === null ? null : duel.sides[duel.winner];
      if (!winner || first.ms === null || second.ms === null) return 'A draw.';
      // Times count in hundredths, so the difference does too.
      const apart = Math.abs(Math.floor(first.ms / 10) - Math.floor(second.ms / 10)) * 10;
      return `${winner.player} wins by ${digits(apart)} s.`;
    }
  }
}

/** While it goes on, nobody may see the cubes or their scramble. */
export const isSecret = (duel: Duel | null): boolean => duel !== null && duel.phase !== null && duel.phase !== 'done';
