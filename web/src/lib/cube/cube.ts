// The cube as 54 letters, and how turns move them. Follows `crates/cube`.
import type { Face } from '../api/Face';

export const FACES: readonly Face[] = ['U', 'R', 'F', 'D', 'L', 'B'];

export const SOLVED = FACES.map((f) => f.repeat(9)).join('');

/** Quarter turns clockwise, seen from outside. 3 is counterclockwise. */
export interface Turn {
  face: Face;
  quarters: 1 | 2 | 3;
}

export type Vec = readonly [number, number, number];

/** A sticker's small cube, each axis -1, 0 or 1, and the way it faces. X points to R, Y to U, Z to F. */
export interface Place {
  cubie: Vec;
  normal: Vec;
}

export const NORMALS: Readonly<Record<Face, Vec>> = {
  U: [0, 1, 0],
  R: [1, 0, 0],
  F: [0, 0, 1],
  D: [0, -1, 0],
  L: [-1, 0, 0],
  B: [0, 0, -1],
};

/** Across and down each face, as seen from outside. */
export const AXES: Readonly<Record<Face, readonly [Vec, Vec]>> = {
  U: [[1, 0, 0], [0, 0, 1]],
  R: [[0, 0, -1], [0, -1, 0]],
  F: [[1, 0, 0], [0, -1, 0]],
  D: [[1, 0, 0], [0, 0, -1]],
  L: [[0, 0, 1], [0, -1, 0]],
  B: [[-1, 0, 0], [0, -1, 0]],
};

const vec = (f: (i: 0 | 1 | 2) => number): Vec => [f(0), f(1), f(2)];
const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const same = (a: Vec, b: Vec) => a[0] === b[0] && a[1] === b[1] && a[2] === b[2];

export function isFace(letter: string | undefined): letter is Face {
  return letter !== undefined && letter.length === 1 && 'URFDLB'.includes(letter);
}

export function faceAt(cube: string, sticker: number): Face {
  const letter = cube[sticker];
  if (!isFace(letter)) throw new RangeError(`no face at sticker ${sticker}`);
  return letter;
}

/** The face that a sticker position belongs to. */
export const faceOf = (sticker: number): Face => faceAt(SOLVED, sticker);

export function place(sticker: number): Place {
  const face = faceOf(sticker);
  const row = Math.floor((sticker % 9) / 3) - 1;
  const col = (sticker % 3) - 1;
  const normal = NORMALS[face];
  const [right, down] = AXES[face];
  return { normal, cubie: vec((i) => normal[i] + right[i] * col + down[i] * row) };
}

export const PLACES: readonly Place[] = Array.from({ length: 54 }, (_, i) => place(i));

/** For each face, the sticker that lands on each position after a clockwise quarter turn. */
const TURN_MAPS = Object.fromEntries(
  FACES.map((face) => {
    const axis = NORMALS[face];
    const rotate = (v: Vec): Vec => {
      const along = dot(v, axis);
      const cross: Vec = [
        v[1] * axis[2] - v[2] * axis[1],
        v[2] * axis[0] - v[0] * axis[2],
        v[0] * axis[1] - v[1] * axis[0],
      ];
      return vec((i) => cross[i] + axis[i] * along);
    };
    const map = Array.from({ length: 54 }, (_, i) => i);
    PLACES.forEach((p, from) => {
      if (dot(p.cubie, axis) !== 1) return;
      const cubie = rotate(p.cubie);
      const normal = rotate(p.normal);
      map[PLACES.findIndex((q) => same(q.cubie, cubie) && same(q.normal, normal))] = from;
    });
    return [face, map];
  }),
) as Record<Face, number[]>;

export function applyTurn(cube: string, turn: Turn): string {
  let out = cube;
  for (let n = 0; n < turn.quarters; n++) {
    const old = out;
    out = TURN_MAPS[turn.face].map((from) => old[from]).join('');
  }
  return out;
}

export function applyTurns(cube: string, turns: Iterable<Turn>): string {
  let out = cube;
  for (const t of turns) out = applyTurn(out, t);
  return out;
}

/** Reads one face turn as the server writes it, such as `R2`. */
export function readTurn(text: string): Turn | null {
  const face = text[0];
  if (!isFace(face)) return null;
  switch (text.slice(1)) {
    case '':
      return { face, quarters: 1 };
    case '2':
      return { face, quarters: 2 };
    case "'":
      return { face, quarters: 3 };
    default:
      return null;
  }
}

export function writeTurn(turn: Turn): string {
  return turn.face + ['', '', '2', "'"][turn.quarters];
}

export function readSteps(steps: readonly (readonly string[])[]): Turn[][] {
  return steps.map((step) => step.flatMap((t) => readTurn(t) ?? []));
}

export function inverse(turn: Turn): Turn {
  return { face: turn.face, quarters: turn.quarters === 2 ? 2 : turn.quarters === 1 ? 3 : 1 };
}

const AMOUNTS = [1, 2, 3] as const;

/** The turn that makes one cube of the other, or the two of opposite sides. `null` if it takes more. */
export function between(from: string, to: string): Turn[] | null {
  for (const face of FACES) {
    for (const quarters of AMOUNTS) {
      const one: Turn = { face, quarters };
      const turned = applyTurn(from, one);
      if (turned === to) return [one];
      if (FACES.indexOf(face) > 2) continue;
      for (const more of AMOUNTS) {
        const other: Turn = { face: OPPOSITE[face], quarters: more };
        if (applyTurn(turned, other) === to) return [one, other];
      }
    }
  }
  return null;
}

export const OPPOSITE: Readonly<Record<Face, Face>> = { U: 'D', D: 'U', R: 'L', L: 'R', F: 'B', B: 'F' };
