// The stand-in's races, just enough for the page. It keeps no history, and Even follows the last race.
import type { BeatStart } from '../src/lib/api/BeatStart';
import type { PageClock } from '../src/lib/api/PageClock';
import type { Race } from '../src/lib/api/Race';
import type { RaceLevel } from '../src/lib/api/RaceLevel';
import type { RaceNow } from '../src/lib/api/RaceNow';
import type { RaceStart } from '../src/lib/api/RaceStart';
import { type Machine, Refusal } from './machine.ts';
import { randomCube } from './solver.ts';
import type { Times } from './times.ts';

const FULL = 6500;
const SHARE: Record<RaceLevel, number> = { even: 1, easy: 1.2, hard: 0.8, full: 0 };

export class Races {
  private readonly machine: Machine;
  private readonly times: Times;
  private even: number;
  private won: boolean[] = [];
  private now: RaceNow | null = null;
  private cube: string | null = null;
  private skipped = false;

  constructor(machine: Machine, times: Times) {
    this.machine = machine;
    this.times = times;
    this.even = times.overview(0).averages[1]?.now_ms ?? 60_000;
    this.tell();
    machine.listen((event) => {
      if (event.event === 'run_ended' && this.now && event.data.part_of === null) {
        const { outcome, problem } = event.data;
        // The machine is free again only after everybody has heard this.
        setTimeout(() => this.next(outcome === 'done' || problem === null), 0);
      }
    });
  }

  private goal(level: RaceLevel): number {
    return Math.max(FULL, Math.round((this.even * SHARE[level]) / 100) * 100);
  }

  private tell(change: Partial<RaceNow> = {}): void {
    if (this.now) this.now = { ...this.now, ...change };
    const race: Race = {
      levels: (['even', 'easy', 'hard', 'full'] as const).map((level) => ({ level, ms: this.goal(level) })),
      knows_you: this.won.length > 0 || this.times.overview(0).solves > 0,
      won: this.won.slice(-10),
      now: this.now,
    };
    this.machine.setRace(race);
  }

  private begin(against: RaceNow['against'], two_cubes: boolean, rival_ms: number, scramble: string | null): void {
    this.skipped = false;
    this.now = { against, two_cubes, phase: 'scramble', scramble, rival_ms, limited: false, clock_ms: null, note: null, result: null };
    this.tell();
  }

  start({ level, two_cubes }: RaceStart): void {
    this.cube = randomCube();
    this.machine.start({ kind: 'scramble', cube: this.cube });
    this.begin({ kind: 'machine', level }, two_cubes, this.goal(level), null);
  }

  beat({ name, scramble, ms }: BeatStart): void {
    this.machine.start({ kind: 'set_scramble', text: scramble });
    this.begin({ kind: 'solve', name }, false, ms, scramble);
  }

  private next(well: boolean): void {
    if (!this.now) return;
    if (!well) {
      this.now = null;
      return this.tell();
    }
    const { phase, two_cubes, against, rival_ms } = this.now;
    if (phase === 'scramble' && two_cubes) this.tell({ phase: 'swap' });
    else if (phase === 'scramble' && against.kind === 'machine' && !this.skipped) {
      this.machine.start({ kind: 'solve_in', total_ms: rival_ms });
      this.tell({ phase: 'machine' });
    } else if (phase === 'machine') {
      this.machine.start({ kind: 'scramble', cube: this.cube });
      this.tell({ phase: 'again' });
    } else if (phase === 'scramble' || phase === 'again' || phase === 'other') this.tell({ phase: 'ready' });
  }

  swapped(): void {
    if (this.now?.phase !== 'swap') throw new Refusal(409, 'not_now', 'There is no race that waits for another cube.', 'Tap Race for a new one.');
    this.machine.start({ kind: 'scramble', cube: this.cube });
    this.tell({ phase: 'other', note: null });
  }

  skip(): void {
    this.skipped = true;
    if (this.now?.phase === 'machine') this.machine.skip();
  }

  clock({ running, ms }: PageClock): void {
    if (!this.now) return;
    if (running) {
      if (this.now.two_cubes) this.machine.start({ kind: 'solve_in', total_ms: this.now.rival_ms });
      this.tell({ phase: 'going', clock_ms: 0 });
    } else if (ms !== null && this.now.phase === 'going') {
      this.times.add({ ms, source: 'page', machine_ms: this.now.rival_ms });
      const won = ms < this.now.rival_ms;
      const even = this.now.against.kind === 'machine' && this.now.against.level === 'even';
      if (even) this.even = Math.round(won ? this.even * 0.96 : this.even / 0.96);
      if (this.now.against.kind === 'machine') this.won.push(won);
      this.tell({ phase: 'done', clock_ms: null, result: { ms, won, even_ms: even ? this.even : null } });
    }
  }
}
