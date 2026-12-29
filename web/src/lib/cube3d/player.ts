// Decides what the 3D cube shows while turns are reported, apart from any drawing.
import { SOLVED, type Turn } from '../cube/cube.ts';
import type { Held } from '../cube/scheme.ts';

interface Step {
  turns: Turn[];
  /** The cube when the step is done. */
  cube: string;
  /** How it's held then. */
  held: Held;
}

export interface Shown {
  /** The cube before the turn in progress. `null` is a cube nobody has read. */
  cube: string | null;
  turns: readonly Turn[];
  /** How far the turn has come, 0 to 1. */
  progress: number;
}

const SLOWEST_MS = 280;
const FASTEST_MS = 35;
const USUAL: Held = { up: 'U', front: 'F' };
const same = (a: Held, b: Held) => a.up === b.up && a.front === b.front;
/** With more steps than this in the queue, the oldest ones are skipped. */
const MAX_BEHIND = 4;

/**
 * Plays reported steps in order. The time for each comes from how quickly they arrive, and shrinks
 * as the queue grows, so the picture is never more than a few steps behind the machine.
 */
export class TurnPlayer {
  private cube: string | null = null;
  private held = USUAL;
  private queue: Step[] = [];
  /** How far the first step in the queue has come, and when that was. */
  private progress = 0;
  private seenAt = 0;
  private lastPush = -Infinity;
  private pace = SLOWEST_MS;
  /** Shows results without movement. */
  still = false;
  private readonly slowest: number;

  constructor(slowest = SLOWEST_MS) {
    this.slowest = slowest;
    this.pace = slowest;
  }

  get moving(): boolean {
    return this.queue.length > 0;
  }

  /** The newest cube known, whether or not it's on screen yet. */
  get latest(): string | null {
    return this.queue.at(-1)?.cube ?? this.cube;
  }

  /** How the cube is held before the step in progress, and after it. */
  get holds(): readonly [Held, Held] {
    return [this.held, this.queue[0]?.held ?? this.held];
  }

  /** Shows a cube at once and forgets the queue. */
  set(cube: string | null, held = USUAL): void {
    this.cube = cube;
    this.held = held;
    this.queue = [];
  }

  /** `held` is for turns that somebody made who turned the whole cube along with them, or on its own. */
  push(turns: Turn[], cube: string, now: number, held = USUAL): void {
    const gap = now - this.lastPush;
    this.lastPush = now;
    if (this.still || (turns.length === 0 && same(held, this.queue.at(-1)?.held ?? this.held))) {
      this.set(cube, held);
      return;
    }
    this.pace = Math.min(this.slowest, Math.max(FASTEST_MS, gap * 0.85));
    this.at(now);
    if (this.queue.length === 0) this.begin(now);
    this.queue.push({ turns, cube, held });
    while (this.queue.length > MAX_BEHIND) {
      ({ cube: this.cube, held: this.held } = this.queue.shift()!);
      this.begin(now);
    }
  }

  private begin(now: number): void {
    this.progress = 0;
    this.seenAt = now;
  }

  /** Jumps to the end. For when nobody was watching. */
  finish(): void {
    this.set(this.latest, this.queue.at(-1)?.held ?? this.held);
  }

  /** Call with rising times. A turn only ever moves forward, even when the pace changes. */
  at(now: number): Shown {
    for (;;) {
      const step = this.queue[0];
      if (!step) return { cube: this.cube, turns: [], progress: 0 };
      const longest = Math.max(1, ...step.turns.map((t) => (t.quarters === 2 ? 1.4 : 1)));
      const time = (this.pace * longest) / this.queue.length;
      const left = (1 - this.progress) * time;
      const passed = Math.max(0, now - this.seenAt);
      if (passed < left) {
        this.progress += passed / time;
        this.seenAt = Math.max(this.seenAt, now);
        return { cube: this.cube ?? SOLVED, turns: step.turns, progress: ease(this.progress) };
      }
      ({ cube: this.cube, held: this.held } = step);
      this.queue.shift();
      this.begin(this.seenAt + left);
    }
  }
}

const ease = (t: number) => (t < 0.5 ? 2 * t * t : 1 - (2 - 2 * t) ** 2 / 2);
