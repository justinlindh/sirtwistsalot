// The stand-in's library of famous solves. All of them are made up, by turning scrambles back.
import type { FamousSolve } from '../src/lib/api/FamousSolve';
import type { Library } from '../src/lib/api/Library';
import type { SolveCheck } from '../src/lib/api/SolveCheck';
import type { SolveSummary } from '../src/lib/api/SolveSummary';
import type { WrittenTurn } from '../src/lib/api/WrittenTurn';
import type { TypedSolve } from '../src/lib/client.ts';
import { applyTurns, FACES, SOLVED, type Turn, writeTurn } from '../src/lib/cube/cube.ts';
import { parseNotation } from '../src/lib/cube/notation.ts';

type Kept = FamousSolve & { deleted: boolean };

const PLAYERS = [
  'Boris the Unhurried', 'Granny Lightning', 'Kid Quickturn', 'Pip Squeakley', 'Dizzy Pretzel', 'Zoë Ångström-Łukasiewicz',
  // As long as a name can be.
  'Archibald Bartholomew Montgomery Wigglesworth-Spoon of Lower Upper Middlewich Jr',
];
const PLACES = [
  'Kitchen Table Open', 'Garden Shed Classic', 'Bus 42, back row', 'Puddle Island Cup',
  'Great Northern Biscuit and Marmalade Championship for People Who Would Rather Be Asleep at This Hour, Second Edition 20',
];
/** Turning the cube over changes what the sides are called. */
const OVER = { U: 'D', D: 'U', F: 'B', B: 'F', R: 'R', L: 'L' } as const;
const NOTICE = 'All of these solves are made up. With real ones, the notice of the World Cube Association stands here.';

const back = (t: Turn): Turn => ({ ...t, quarters: (4 - t.quarters) as Turn['quarters'] });

/** The scramble backwards, by somebody who turns the cube over first and tries a middle turn on the way. */
function solution(scramble: Turn[]): WrittenTurn[] {
  const over = { up: 'D', front: 'B' } as const;
  const turns = scramble.toReversed().map(back).map((t): WrittenTurn => ({
    name: writeTurn({ ...t, face: OVER[t.face] }), turns: [writeTurn(t)], hold: over, ms: null,
  }));
  return [
    { name: 'x2', turns: [], hold: over, ms: null },
    { name: "M'", turns: ['L', "R'"], hold: { up: 'B', front: 'U' }, ms: null },
    { name: 'M', turns: ["L'", 'R'], hold: over, ms: null },
    ...turns,
  ];
}

const summary = (id: string, more: Partial<SolveSummary>): SolveSummary => ({
  id, source: 'famous', player: '', ms: 0, competition: null, date: null, until: null, at: null, one_handed: false,
  average: false, record: null, first_under: null, turns: null, has_scramble: true, is_new: false, ...more,
});
const bare = { why: null, round: null, attempt: null, average_of: [], part_of_average_ms: null, results: null, link: null, turns_by: null };

export class Famous {
  private readonly solves: Kept[] = [];
  private readonly changed: () => void;
  private seed = 5;

  constructor(changed: () => void, count: number) {
    this.changed = changed;
    for (let i = 0; i < count; i++) this.solves.push(this.make(i));
  }

  private random(below: number): number {
    this.seed = (this.seed * 16_807) % 2_147_483_647;
    return this.seed % below;
  }

  /** Every third one has no turns, every ninth no scramble either, and every tenth is an average. */
  private make(i: number): Kept {
    const scramble: Turn[] = [];
    while (scramble.length < 18) {
      const face = FACES[this.random(6)]!;
      if (scramble.at(-1)?.face !== face) scramble.push({ face, quarters: (1 + this.random(3)) as Turn['quarters'] });
    }
    const average = i % 10 === 9;
    const has = !average && i % 9 !== 8;
    const turns = has && i % 3 !== 2 ? solution(scramble) : [];
    const ms = 24_610 - Math.min(i, 200) * 100 + this.random(9) * 10;
    const year = 2005 + (i % 20);
    const day = 1 + this.random(27);
    const date = (d: number) => `${year}-${String(1 + this.random(9)).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
    const first = date(day);
    return {
      ...bare,
      summary: summary(`made-up-${i}`, {
        player: PLAYERS[i % PLAYERS.length]!, ms, competition: PLACES[i % PLACES.length]!, date: first,
        until: i % 4 === 0 ? `${first.slice(0, 8)}${String(day + 1).padStart(2, '0')}` : null,
        one_handed: i % 7 === 6, average, record: i % 2 === 0 ? (i % 8 === 2 ? 'south_american' : 'world') : null,
        first_under: i % 12 === 0 ? Math.ceil(ms / 1000) : null, turns: turns.length > 0 ? turns.length - 1 : null, has_scramble: has,
      }),
      why: i % 2 === 0 ? 'Set the world record for a single solve.' : null,
      round: 'Semi-final', attempt: average ? null : 3,
      average_of: average ? [ms, ms - 400, ms + 1200, ms + 30, ms - 30] : [],
      results: 'https://example.com/results', link: i % 3 === 0 ? 'https://www.example.org/a-solve' : null,
      scramble: has ? scramble.map(writeTurn).join(' ') : null,
      start: has ? applyTurns(SOLVED, scramble) : null,
      turns, turns_by: turns.length > 0 ? 'Rewind Rita' : null, deleted: false,
    };
  }

  library(): Library {
    const solves = this.solves.filter((s) => !s.deleted).map((s) => s.summary);
    return { solves, new: solves.filter((s) => s.is_new).length, notice: NOTICE };
  }

  one(id: string): FamousSolve | undefined {
    const found = this.solves.find((s) => s.summary.id === id && !s.deleted);
    if (!found) return undefined;
    const { deleted: _, ...solve } = found;
    return solve;
  }

  /** As if the list had been fetched, with one more in it. */
  more(): void {
    const solve = this.make(this.solves.length * 90);
    solve.summary.is_new = true;
    this.solves.push(solve);
    this.changed();
  }

  check({ scramble, turns, ms }: TypedSolve): SolveCheck {
    const [first, second] = [parseNotation(scramble), parseNotation(turns)];
    const no = (message: string, in_scramble = false, at: number | null = null) => ({ solved: false, message, at, in_scramble });
    if (!first.ok) return no(`In the scramble: ${first.mistake.message}`, true, first.mistake.at);
    if (first.turns.length === 0) return no('Paste a scramble to begin.', true);
    if (!second.ok) return no(`In the turns: ${second.mistake.message}`, false, second.mistake.at);
    if (second.turns.length === 0) return no('Now the turns.');
    const both = parseNotation(`${scramble} ${turns}`);
    if (!both.ok || applyTurns(SOLVED, both.turns) !== SOLVED) return no('Not solved: 8 pieces are wrong at the end. A turn may be missing.');
    const count = second.turns.length;
    const message = ms === null ? 'It solves the cube. How long did it take?' : `Solved! ${count} turns, ${((count * 1000) / ms).toFixed(1)} a second.`;
    return { solved: true, message, at: null, in_scramble: false };
  }

  /** Its turns have to be plain ones of the outer sides. */
  add(typed: TypedSolve): string {
    const scramble = parseNotation(typed.scramble);
    const turns = parseNotation(typed.turns);
    if (!scramble.ok || !turns.ok) throw new Error('that should have been checked');
    const id = `yours-${this.solves.length}`;
    const hold = { up: 'U', front: 'F' } as const;
    this.solves.push({
      ...bare,
      summary: summary(id, { source: 'own', player: typed.player || 'You', ms: typed.ms!, at: Date.now(), turns: turns.turns.length }),
      scramble: typed.scramble, start: applyTurns(SOLVED, scramble.turns), turns_by: typed.turns_by || null,
      turns: turns.turns.map((t) => ({ name: writeTurn(t), turns: [writeTurn(t)], hold, ms: null })), deleted: false,
    });
    this.changed();
    return id;
  }

  keep(id: string, keep: boolean): boolean {
    const solve = this.solves.find((s) => s.summary.id === id && s.summary.source === 'own');
    if (solve) solve.deleted = !keep;
    this.changed();
    return solve !== undefined;
  }
}
