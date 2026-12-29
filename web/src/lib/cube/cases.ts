// Works out from a cube what the small drawings of the cases show.
import type { Face } from '../api/Face';
import type { PracticeSet } from '../api/PracticeSet';
import { AXES, faceAt, type Place, PLACES, SOLVED, type Vec } from './cube.ts';

/** The two sets that are seen from above. The rest needs a look at the sides too. */
export const fromAbove = (set: PracticeSet) => set === 'pll' || set === 'oll';

export interface Tile {
  points: string;
  /** The letter of its color, or `null` for whatever doesn't matter in this case. */
  face: Face | null;
}

export interface Arrow {
  from: [number, number];
  to: [number, number];
  /** Two pieces that trade places share one arrow with two heads. */
  both: boolean;
}

export interface Drawing {
  tiles: Tile[];
  arrows: Arrow[];
}

/** The middle of a sticker in the top as seen from above, in stickers from the center. */
const spot = (p: Place): [number, number] => [p.cubie[0], p.cubie[2]];

const lettersAt = (cube: string, cubie: Vec) =>
  PLACES.flatMap((p, i) => (p.cubie.every((v, axis) => v === cubie[axis]) ? [faceAt(cube, i)] : [])).sort().join('');

const outline = (corners: [number, number][]) => corners.map((c) => c.map((v) => Number(v.toFixed(3))).join(',')).join(' ');

/** The top as squares, with a strip along each side for the stickers that face away. */
function above(cube: string, set: PracticeSet): Drawing {
  const tiles: Tile[] = [];
  for (const [i, p] of PLACES.entries()) {
    if (p.cubie[1] !== 1) continue;
    const [x, y] = spot(p);
    const face = faceAt(cube, i);
    const known = set === 'pll' || face === 'U' ? face : null;
    if (p.normal[1] === 1) {
      const h = 0.45;
      tiles.push({ points: outline([[x - h, y - h], [x + h, y - h], [x + h, y + h], [x - h, y + h]]), face: known });
    } else if (known !== null) {
      const [dx, dy] = [p.normal[0], p.normal[2]];
      const [cx, cy] = [x + dx * 0.72, y + dy * 0.72];
      const [w, h] = dx === 0 ? [0.42, 0.13] : [0.13, 0.42];
      tiles.push({ points: outline([[cx - w, cy - h], [cx + w, cy - h], [cx + w, cy + h], [cx - w, cy + h]]), face: known });
    }
  }
  return { tiles, arrows: set === 'pll' ? moves(cube) : [] };
}

/** Where each piece of the top has to go. */
function moves(cube: string): Arrow[] {
  const top = PLACES.filter((p) => p.normal[1] === 1);
  const goal = new Map(top.map((p) => [lettersAt(SOLVED, p.cubie), spot(p)]));
  const pairs = top.map((p) => ({ from: spot(p), to: goal.get(lettersAt(cube, p.cubie)) ?? spot(p) }));
  const same = (a: [number, number], b: [number, number]) => a[0] === b[0] && a[1] === b[1];
  return pairs.flatMap(({ from, to }, i) => {
    if (same(from, to)) return [];
    const back = pairs.findIndex((q) => same(q.from, to) && same(q.to, from));
    // The first of the two draws the arrow for both.
    return back >= 0 && back < i ? [] : [{ from, to, both: back >= 0 }];
  });
}

/** The front, right and top of the cube, from a corner. */
function corner(cube: string): Drawing {
  const flat = (v: Vec): [number, number] => [(v[0] - v[2]) * 0.866, (v[0] + v[2]) * 0.5 - v[1]];
  const tiles: Tile[] = [];
  for (const [i, p] of PLACES.entries()) {
    const face = faceAt(SOLVED, i);
    if (face !== 'U' && face !== 'R' && face !== 'F') continue;
    const [across, down] = AXES[face];
    const at = (a: number, d: number) => {
      const axis = (n: 0 | 1 | 2) => p.cubie[n] + p.normal[n] * 0.5 + across[n] * a + down[n] * d;
      return flat([axis(0), axis(1), axis(2)]);
    };
    const h = 0.45;
    // Pieces with the top color are for later. A center always matters.
    const matters = i % 9 === 4 || !lettersAt(cube, p.cubie).includes('U');
    tiles.push({ points: outline([at(-h, -h), at(h, -h), at(h, h), at(-h, h)]), face: matters ? faceAt(cube, i) : null });
  }
  return { tiles, arrows: [] };
}

export function drawingOf(set: PracticeSet, cube: string): Drawing {
  return fromAbove(set) ? above(cube, set) : corner(cube);
}
