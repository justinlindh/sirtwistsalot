// Two-phase search, so that the stand-in finds real turns between any two cubes.
import { applyTurn, applyTurns, FACES, inverse, OPPOSITE, SOLVED, type Turn } from '../src/lib/cube/cube.ts';
import { CORNERS, EDGES } from '../src/lib/cube/check.ts';

// The four edges between U and D go last.
const isMiddle = (slot: readonly number[]) => slot.every((s) => s >= 9 && !(s >= 27 && s < 36));
const EDGE_SLOTS = [...EDGES.filter((e) => !isMiddle(e)), ...EDGES.filter(isMiddle)];

interface Pieces {
  corners: number[];
  twists: number[];
  edges: number[];
  flips: number[];
}

function find(cube: string, slots: readonly number[][]): [number[], number[]] {
  const sort = (s: string[]) => [...s].sort().join('');
  const home = slots.map((slot) => slot.map((i) => SOLVED[i]!));
  const names = home.map(sort);
  const order: number[] = [];
  const turned: number[] = [];
  for (const slot of slots) {
    const colors = slot.map((i) => cube[i]!);
    const piece = names.indexOf(sort(colors));
    order.push(piece);
    turned.push(colors.indexOf(home[piece]![0]!));
  }
  return [order, turned];
}

function pieces(cube: string): Pieces {
  const [corners, twists] = find(cube, CORNERS);
  const [edges, flips] = find(cube, EDGE_SLOTS);
  return { corners, twists, edges, flips };
}

const TURNS: Turn[] = FACES.flatMap((face) => ([1, 2, 3] as const).map((quarters) => ({ face, quarters })));
const EFFECTS = TURNS.map((t) => pieces(applyTurn(SOLVED, t)));
/** Turns that keep a cube in the second phase. */
const PHASE_2 = TURNS.flatMap((t, i) => (t.face === 'U' || t.face === 'D' || t.quarters === 2 ? [i] : []));

const digits = (v: number[], base: number, n: number) => v.slice(0, n).reduce((a, b) => a * base + b, 0);

function fromDigits(value: number, base: number, n: number): number[] {
  const out = new Array<number>(n);
  let sum = 0;
  for (let i = n - 2; i >= 0; i--) {
    out[i] = value % base;
    sum += out[i]!;
    value = Math.floor(value / base);
  }
  out[n - 1] = (base - (sum % base)) % base;
  return out;
}

function rank(p: readonly number[]): number {
  let r = 0;
  for (let i = 0; i < p.length; i++) {
    let smaller = 0;
    for (let j = i + 1; j < p.length; j++) if (p[j]! < p[i]!) smaller++;
    r = r * (p.length - i) + smaller;
  }
  return r;
}

function unrank(r: number, n: number): number[] {
  const code = new Array<number>(n);
  for (let i = n - 1; i >= 0; i--) {
    code[i] = r % (n - i);
    r = Math.floor(r / (n - i));
  }
  const left = Array.from({ length: n }, (_, i) => i);
  return code.map((c) => left.splice(c, 1)[0]!);
}

/** Which four of the twelve slots hold the middle edges. */
const PLACINGS: number[] = [];
for (let bits = 0; bits < 4096; bits++) {
  let n = 0;
  for (let b = bits; b; b &= b - 1) n++;
  if (n === 4) PLACINGS.push(bits);
}
const HOME_PLACING = PLACINGS.indexOf(0b1111_0000_0000);
const placing = (edges: readonly number[]) =>
  PLACINGS.indexOf(edges.reduce((bits, e, slot) => (e >= 8 ? bits | (1 << slot) : bits), 0));

function table(size: number, step: (value: number, turn: number) => number): Uint16Array {
  const out = new Uint16Array(size * 18);
  for (let v = 0; v < size; v++) for (let t = 0; t < 18; t++) out[v * 18 + t] = step(v, t);
  return out;
}

/** Fewest turns to bring both values home, for every pair. */
function distances(a: Uint16Array, b: Uint16Array, sizeB: number, startA: number, startB: number, turns: number[]): Int8Array {
  const out = new Int8Array((a.length / 18) * sizeB).fill(-1);
  let edge = [startA * sizeB + startB];
  out[edge[0]!] = 0;
  for (let depth = 1; edge.length > 0; depth++) {
    const next: number[] = [];
    for (const at of edge) {
      const va = Math.floor(at / sizeB);
      const vb = at % sizeB;
      for (const t of turns) {
        const to = a[va * 18 + t]! * sizeB + b[vb * 18 + t]!;
        if (out[to] === -1) {
          out[to] = depth;
          next.push(to);
        }
      }
    }
    edge = next;
  }
  return out;
}

function build() {
  const all = TURNS.map((_, i) => i);
  const twist = table(2187, (v, t) => {
    const d = fromDigits(v, 3, 8);
    const e = EFFECTS[t]!;
    return digits(e.corners.map((from, i) => (d[from]! + e.twists[i]!) % 3), 3, 7);
  });
  const flip = table(2048, (v, t) => {
    const d = fromDigits(v, 2, 12);
    const e = EFFECTS[t]!;
    return digits(e.edges.map((from, i) => (d[from]! + e.flips[i]!) % 2), 2, 11);
  });
  const slice = table(495, (v, t) => {
    const e = EFFECTS[t]!;
    return PLACINGS.indexOf(e.edges.reduce((bits, from, i) => (PLACINGS[v]! & (1 << from) ? bits | (1 << i) : bits), 0));
  });
  const second = (size: number, n: number, order: (t: number) => number[]) => {
    const orders = TURNS.map((_, t) => order(t));
    return table(size, (v, t) => {
      if (!PHASE_2.includes(t)) return 0;
      const p = unrank(v, n);
      return rank(orders[t]!.map((from) => p[from]!));
    });
  };
  const corner = second(40320, 8, (t) => EFFECTS[t]!.corners);
  const outer = second(40320, 8, (t) => EFFECTS[t]!.edges.slice(0, 8));
  const middle = second(24, 4, (t) => EFFECTS[t]!.edges.slice(8).map((e) => e - 8));
  return {
    twist, flip, slice, corner, outer, middle,
    twistSlice: distances(twist, slice, 495, 0, HOME_PLACING, all),
    flipSlice: distances(flip, slice, 495, 0, HOME_PLACING, all),
    cornerMiddle: distances(corner, middle, 24, 0, 0, PHASE_2),
    outerMiddle: distances(outer, middle, 24, 0, 0, PHASE_2),
  };
}

let tables: ReturnType<typeof build> | null = null;

/** Turns that solve `cube`. Keeps looking for a shorter answer until the time is up. */
export function solve(cube: string, budgetMs = 40): Turn[] {
  if (cube === SOLVED) return [];
  const t = (tables ??= build());
  const start = pieces(cube);
  const deadline = performance.now() + budgetMs;
  let best: number[] | null = null;
  const path: number[] = [];

  // Never the same face twice, and opposite faces in one order only.
  const allowed = (turn: number) => {
    const last = path.at(-1);
    if (last === undefined) return true;
    const [a, b] = [TURNS[last]!.face, TURNS[turn]!.face];
    return a !== b && !(OPPOSITE[a] === b && FACES.indexOf(a) > FACES.indexOf(b));
  };
  const late = () => best !== null && performance.now() > deadline;

  const phase2 = (corner: number, outer: number, middle: number, left: number): boolean => {
    const need = Math.max(t.cornerMiddle[corner * 24 + middle]!, t.outerMiddle[outer * 24 + middle]!);
    if (need === 0) {
      best = [...path];
      return true;
    }
    if (need > left) return false;
    for (const turn of PHASE_2) {
      if (!allowed(turn)) continue;
      path.push(turn);
      const done = phase2(t.corner[corner * 18 + turn]!, t.outer[outer * 18 + turn]!, t.middle[middle * 18 + turn]!, left - 1);
      path.pop();
      if (done) return true;
    }
    return false;
  };

  const between = () => {
    const now = pieces(applyTurns(cube, path.map((i) => TURNS[i]!)));
    const limit = Math.min(10, (best?.length ?? 24) - path.length - 1);
    const values = [rank(now.corners), rank(now.edges.slice(0, 8)), rank(now.edges.slice(8).map((e) => e - 8))] as const;
    for (let depth = 0; depth <= limit; depth++) if (phase2(...values, depth)) return;
  };

  const phase1 = (twist: number, flip: number, slice: number, left: number): void => {
    if (late()) return;
    const need = Math.max(t.twistSlice[twist * 495 + slice]!, t.flipSlice[flip * 495 + slice]!);
    if (need > left) return;
    if (left === 0) {
      between();
      return;
    }
    for (let turn = 0; turn < 18; turn++) {
      if (!allowed(turn)) continue;
      path.push(turn);
      phase1(t.twist[twist * 18 + turn]!, t.flip[flip * 18 + turn]!, t.slice[slice * 18 + turn]!, left - 1);
      path.pop();
      if (late()) return;
    }
  };

  const coords = [digits(start.twists, 3, 7), digits(start.flips, 2, 11), placing(start.edges)] as const;
  for (let depth = 0; depth <= 20 && !late(); depth++) {
    if (best !== null && depth >= (best as number[]).length) break;
    phase1(...coords, depth);
  }
  if (best === null) throw new Error('no solution, so the cube is impossible');
  return (best as number[]).map((i) => TURNS[i]!);
}

/** Turns that lead from one cube to another. */
export function between(start: string, goal: string, budgetMs?: number): Turn[] {
  if (start === goal) return [];
  const toStart = [...solve(start, 5)].reverse().map(inverse);
  // Undoing the goal and then making the start is one state. Its solution leads from start to goal.
  return solve(applyTurns(SOLVED, [...solve(goal, 5), ...toStart]), budgetMs);
}

export function randomCube(random: () => number = Math.random): string {
  const turns: Turn[] = [];
  while (turns.length < 40) {
    const t = TURNS[Math.floor(random() * 18)]!;
    if (turns.at(-1)?.face !== t.face) turns.push(t);
  }
  return applyTurns(SOLVED, turns);
}
