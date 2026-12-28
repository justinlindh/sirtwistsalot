// Tells possible cubes from impossible ones, with a reason. Follows `crates/cube`.
import type { Face } from '../api/Face';
import { faceAt, FACES, isFace, PLACES, SOLVED, type Vec } from './cube.ts';
import { COLOR_NAMES } from './colors.ts';

export interface Impossible {
  code: 'length' | 'letter' | 'color_count' | 'centers' | 'unknown_piece' | 'repeated_piece' | 'twisted_corner' | 'flipped_edge' | 'swapped_pieces';
  message: string;
  /** Stickers to point at, if any. */
  stickers: number[];
}

const key = (v: Vec) => v.join();

/** Sticker positions of each piece, the U or D one first, then clockwise as seen from outside. */
function pieces(count: 2 | 3): number[][] {
  const byCubie = new Map<string, number[]>();
  PLACES.forEach((p, i) => {
    if (p.cubie.filter((v) => v !== 0).length !== count) return;
    byCubie.set(key(p.cubie), [...(byCubie.get(key(p.cubie)) ?? []), i]);
  });
  // U and D first, then F and B, then R and L.
  const rank = (s: number) => [1, 0, 2][PLACES[s]!.normal.findIndex((v) => v !== 0)]!;
  return [...byCubie.values()].map((stickers) => {
    stickers.sort((a, b) => rank(a) - rank(b));
    if (count === 3) {
      const [a, b, c] = stickers.map((s) => PLACES[s]!.normal) as [Vec, Vec, Vec];
      const turn =
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
      if (turn > 0) stickers.push(...stickers.splice(1, 2).reverse());
    }
    return stickers;
  });
}

export const CORNERS: readonly number[][] = pieces(3);
export const EDGES: readonly number[][] = pieces(2);

const colorsAt = (cube: string, piece: readonly number[]) => piece.map((s) => cube[s]!);
const sorted = (letters: readonly string[]) => [...letters].sort().join('');

interface Found {
  /** Which piece sits in each slot. */
  order: number[];
  /** How far each is turned within its slot. */
  turned: number[];
}

function identify(cube: string, slots: readonly number[][]): Found | Impossible {
  const home = slots.map((s) => colorsAt(SOLVED, s));
  const names = home.map(sorted);
  const order: number[] = [];
  const turned: number[] = [];
  for (const slot of slots) {
    const colors = colorsAt(cube, slot);
    const piece = names.indexOf(sorted(colors));
    const first = piece < 0 ? -1 : colors.indexOf(home[piece]![0]!);
    // A mirrored corner has the right colors in the wrong direction.
    const real = first >= 0 && home[piece]!.every((c, i) => colors[(first + i) % colors.length] === c);
    if (!real) {
      const list = colors.map((c) => COLOR_NAMES[c as Face].toLowerCase());
      return {
        code: 'unknown_piece',
        message: `No real ${slot.length === 3 ? 'corner' : 'edge'} has ${list.slice(0, -1).join(', ')} and ${list.at(-1)} like this.`,
        stickers: slot,
      };
    }
    if (order.includes(piece)) {
      return {
        code: 'repeated_piece',
        message: `The same ${slot.length === 3 ? 'corner' : 'edge'} appears twice.`,
        stickers: [...slots[order.indexOf(piece)]!, ...slot],
      };
    }
    order.push(piece);
    turned.push(first);
  }
  return { order, turned };
}

function isOdd(order: readonly number[]): boolean {
  let odd = false;
  for (let i = 0; i < order.length; i++) {
    for (let j = i + 1; j < order.length; j++) if (order[i]! > order[j]!) odd = !odd;
  }
  return odd;
}

/** `null` if the state can be reached by turning a real cube. */
export function checkCube(cube: string): Impossible | null {
  if (cube.length !== 54) {
    return { code: 'length', message: `A cube has 54 stickers. This has ${cube.length}.`, stickers: [] };
  }
  const bad = [...cube].findIndex((c) => !isFace(c));
  if (bad >= 0) {
    return { code: 'letter', message: `“${cube[bad]}” at place ${bad + 1} isn't one of U R F D L B.`, stickers: [bad] };
  }
  const wrong = FACES.map((f) => ({ f, n: [...cube].filter((c) => c === f).length })).filter(({ n }) => n !== 9);
  if (wrong.length > 0) {
    const list = wrong.map(({ f, n }) => `${n} ${COLOR_NAMES[f].toLowerCase()}`).join(', ');
    return { code: 'color_count', message: `Each color needs nine stickers. Now there are ${list}.`, stickers: [] };
  }
  const centers = FACES.flatMap((f, i) => (faceAt(cube, i * 9 + 4) === f ? [] : [i * 9 + 4]));
  if (centers.length > 0) {
    return { code: 'centers', message: 'The centers are out of place. White goes up and green in front.', stickers: centers };
  }
  const corners = identify(cube, CORNERS);
  if ('code' in corners) return corners;
  const edges = identify(cube, EDGES);
  if ('code' in edges) return edges;
  if (corners.turned.reduce((a, b) => a + b, 0) % 3 !== 0) {
    return { code: 'twisted_corner', message: 'One corner is twisted in place.', stickers: [] };
  }
  if (edges.turned.reduce((a, b) => a + b, 0) % 2 !== 0) {
    return { code: 'flipped_edge', message: 'One edge is flipped.', stickers: [] };
  }
  if (isOdd(corners.order) !== isOdd(edges.order)) {
    return { code: 'swapped_pieces', message: 'Two pieces are swapped.', stickers: [] };
  }
  return null;
}
