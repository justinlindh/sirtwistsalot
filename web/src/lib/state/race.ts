// Puts a race into words, and sorts the turns of a repeated solve. No drawing and no guessing.
import type { Plan } from '../api/Plan';
import type { RaceLevel } from '../api/RaceLevel';
import type { RaceNow } from '../api/RaceNow';
import { digits } from './times.ts';

export const LEVELS: Readonly<Record<RaceLevel, string>> = { even: 'Even', easy: 'Easy', hard: 'Hard', full: 'Full speed' };

/** Whom the person races, for the middle of a sentence. */
export const rival = (race: RaceNow): string => (race.against.kind === 'machine' ? 'the machine' : race.against.name);

/** One line about where a race stands. */
export function phaseText(race: RaceNow): string {
  switch (race.phase) {
    case 'scramble':
      return race.two_cubes ? 'It scrambles your cube.' : 'It scrambles the cube.';
    case 'machine':
      return 'The machine goes first.';
    case 'again':
      return 'The same scramble, for you.';
    case 'swap':
      return race.note ?? 'This one is yours. Take it out, and put your other cube in.';
    case 'other':
      return 'The other cube gets the same scramble.';
    case 'ready':
      return race.two_cubes ? 'Both start with your clock.' : 'Your turn. Take the cube out.';
    case 'going':
      return race.note ?? (race.two_cubes ? `The machine takes ${digits(race.rival_ms)}.` : `${digits(race.rival_ms)} to beat.`);
    case 'done':
      return outcome(race);
  }
}

function outcome(race: RaceNow): string {
  const { result } = race;
  if (!result) return '';
  if (result.won === null) return race.note ?? 'You were alone this time.';
  // Times count in hundredths, so the difference does too.
  const apart = digits(Math.abs(Math.floor(result.ms / 10) - Math.floor(race.rival_ms / 10)) * 10);
  const next = result.even_ms === null ? '' : ` Even is ${digits(result.even_ms)} now.`;
  if (result.won) return `You won by ${apart} s.${next}`;
  return `${apart} s behind ${rival(race)}.${next}`;
}

/** How many of the turns that a person wrote are finished after so many steps. */
export function writtenDone(plan: Pick<Plan, 'written'>, stepsDone: number): number {
  let left = stepsDone;
  let done = 0;
  for (const turn of plan.written) {
    // One of the whole cube is over as soon as the next one that moves something is due.
    if (turn.steps > left) break;
    left -= turn.steps;
    done++;
  }
  return done;
}
