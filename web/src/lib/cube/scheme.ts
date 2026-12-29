// A cube can sit in the machine any way round.
//
// Colors have usual letters: U white, R red, F green, D yellow, L orange, B blue. A cube relative to
// the machine uses the letters for its sides instead: there, U is whatever color points up.
import type { Face } from '../api/Face';
import { faceAt, FACES, NORMALS, OPPOSITE, PLACES, type Vec } from './cube.ts';

/** The usual letters of the colors that point up and to the front. */
export interface Held {
  up: Face;
  front: Face;
}

/** The usual letter of the color on each side of the machine. */
export type Scheme = Readonly<Record<Face, Face>>;

export const USUAL: Scheme = { U: 'U', R: 'R', F: 'F', D: 'D', L: 'L', B: 'B' };

/** Nothing tipped over. */
export const UPRIGHT: Held = { up: 'U', front: 'F' };

/** All 24 ways to hold a cube, the usual one first. */
export const WAYS: readonly Held[] = (['U', 'D', 'F', 'B', 'R', 'L'] as const).flatMap((up) =>
  (['F', 'R', 'B', 'L', 'U', 'D'] as const).filter((f) => f !== up && f !== OPPOSITE[up]).map((front) => ({ up, front })),
);

/** The colors on each side. The usual way if nobody knows how the cube is held. */
export function schemeOf(held: Held | null | undefined): Scheme {
  if (!held || held.up === held.front || OPPOSITE[held.up] === held.front) return USUAL;
  if (held.up === 'U' && held.front === 'F') return USUAL;
  const [a, b] = [NORMALS[held.up], NORMALS[held.front]];
  const right: Vec = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const r = FACES.find((f) => NORMALS[f].every((v, i) => v === right[i]))!;
  return { U: held.up, F: held.front, R: r, D: OPPOSITE[held.up], B: OPPOSITE[held.front], L: OPPOSITE[r] };
}

/** For each sticker of the machine, where it is once the cube is held the usual way. */
function moves(scheme: Scheme): number[] {
  const [x, y, z] = [NORMALS[scheme.R], NORMALS[scheme.U], NORMALS[scheme.F]];
  const turn = (v: Vec): Vec => {
    const axis = (i: 0 | 1 | 2) => v[0] * x[i] + v[1] * y[i] + v[2] * z[i];
    return [axis(0), axis(1), axis(2)];
  };
  const same = (a: Vec, b: Vec) => a.every((v, i) => v === b[i]);
  return PLACES.map((p) => {
    const [cubie, normal] = [turn(p.cubie), turn(p.normal)];
    return PLACES.findIndex((q) => same(q.cubie, cubie) && same(q.normal, normal));
  });
}

/** Takes a cube relative to the machine, and holds it with white up and green in front. */
export function toUsual(cube: string, scheme: Scheme): string {
  const out = new Array<string>(54);
  moves(scheme).forEach((to, from) => (out[to] = scheme[faceAt(cube, from)]));
  return out.join('');
}

/** Takes a cube held the usual way, and says how it looks from the machine. */
export function toMachine(cube: string, scheme: Scheme): string {
  const side = Object.fromEntries(FACES.map((f) => [scheme[f], f])) as Record<Face, Face>;
  return moves(scheme)
    .map((to) => side[faceAt(cube, to)])
    .join('');
}

/** The side of the machine that shows each color. */
export function sideOf(scheme: Scheme, color: Face): Face {
  return FACES.find((f) => scheme[f] === color)!;
}
