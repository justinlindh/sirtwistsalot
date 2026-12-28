// Which color each face has, for cubes loaded another way than white up and green in front.
import type { Face } from '../api/Face';
import { FACES, isFace, NORMALS, OPPOSITE, type Vec } from './cube.ts';
import { COLOR_NAMES } from './colors.ts';

/** For each face of the machine, the face that has its color in the usual orientation. */
export type Scheme = Readonly<Record<Face, Face>>;

export const USUAL: Scheme = { U: 'U', R: 'R', F: 'F', D: 'D', L: 'L', B: 'B' };

export function scheme(up: Face, front: Face): Scheme {
  if (up === front || OPPOSITE[up] === front) return USUAL;
  const [a, b] = [NORMALS[up], NORMALS[front]];
  const right: Vec = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const r = FACES.find((f) => NORMALS[f].every((v, i) => v === right[i]))!;
  return { U: up, F: front, R: r, D: OPPOSITE[up], B: OPPOSITE[front], L: OPPOSITE[r] };
}

/** Reads the `load_orientation` setting: two color names or two face letters, up first. */
export function readScheme(value: unknown): Scheme {
  if (typeof value !== 'string') return USUAL;
  const named = [...value.matchAll(/white|red|green|yellow|orange|blue/gi)].map(
    ([name]) => FACES.find((f) => COLOR_NAMES[f].toLowerCase() === name.toLowerCase())!,
  );
  const letters = named.length === 2 ? named : [...value].filter(isFace);
  return letters.length === 2 ? scheme(letters[0]!, letters[1]!) : USUAL;
}
