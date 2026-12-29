// The stand-in's duels, just enough for the page.
import type { Duel } from '../src/lib/api/Duel';
import type { DuelClock } from '../src/lib/api/DuelClock';
import type { DuelStart } from '../src/lib/api/DuelStart';
import { type Machine, Refusal } from './machine.ts';
import { randomCube } from './solver.ts';
import type { Times } from './times.ts';

const SCRAMBLE = "R2 F U' L2 D B' R U2 F' L D2 B R' U F2 L' D' B2";

export class Duels {
  private readonly machine: Machine;
  private readonly times: Times;
  private now: Duel | null = null;
  private began: (number | null)[] = [null, null];
  private cube = randomCube();

  constructor(machine: Machine, times: Times) {
    this.machine = machine;
    this.times = times;
    machine.listen((event) => {
      if (event.event !== 'run_ended' || !this.now) return;
      const { phase } = this.now;
      const next = event.data.outcome !== 'done' ? null : phase === 'scramble' ? 'swap' : phase === 'other' ? 'ready' : phase;
      this.tell({ phase: next });
    });
  }

  private tell(change: Partial<Duel>): void {
    if (!this.now) return;
    const running = this.began.map((at) => (at === null ? null : Date.now() - at));
    const sides = (change.sides ?? this.now.sides).map((s, n) => ({ ...s, running_ms: running[n]! })) as Duel['sides'];
    this.now = { ...this.now, ...change, sides };
    this.machine.setDuel(this.now);
  }

  start({ players }: DuelStart): void {
    this.cube = randomCube();
    this.machine.start({ kind: 'scramble', cube: this.cube });
    const side = (n: 0 | 1) => ({
      player: players?.[n] || this.now?.sides[n].player || `Player ${n + 1}`, wins: this.now?.sides[n].wins ?? 0,
      clock: null, running_ms: null, ms: null, unsure_ms: 0,
    });
    this.began = [null, null];
    this.now = { sides: [side(0), side(1)], phase: 'scramble', scramble: null, winner: null, note: null };
    this.tell({});
  }

  swapped(): void {
    if (this.now?.phase !== 'swap') throw new Refusal(409, 'not_now', 'There is no duel that waits for another cube.', 'Tap Duel for a new round.');
    this.machine.start({ kind: 'scramble', cube: this.cube });
    this.tell({ phase: 'other' });
  }

  leave(): void {
    this.now = null;
    this.machine.setDuel(null);
  }

  clock({ side, running, ms }: DuelClock): void {
    if (!this.now) return;
    this.began[side] = running ? Date.now() : null;
    const sides = this.now.sides.map((s, n) => (n === side ? { ...s, clock: 'Web page', ms } : s)) as Duel['sides'];
    if (ms !== null) this.times.add({ ms, source: 'page', player: sides[side]!.player });
    const [a, b] = sides.map((s) => s.ms);
    if (a == null || b == null) return this.tell({ sides });
    const winner = a === b ? null : a < b ? 0 : 1;
    if (winner !== null) sides[winner]!.wins++;
    this.tell({ sides, phase: 'done', winner, scramble: SCRAMBLE });
  }
}
