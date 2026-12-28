// Where each sticker sits on the unfolded cube, on a grid of 12 by 9.
import { FACES } from '../cube/cube.ts';

const CORNER = { U: [3, 0], L: [0, 3], F: [3, 3], R: [6, 3], B: [9, 3], D: [3, 6] } as const;

export const SPOTS: readonly { column: number; row: number }[] = FACES.flatMap((f) =>
  Array.from({ length: 9 }, (_, i) => ({ column: CORNER[f][0] + (i % 3), row: CORNER[f][1] + Math.floor(i / 3) })),
);

const STEPS: Record<string, readonly [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

/** The sticker that an arrow key leads to, or `null` for another key or at the edge. */
export function neighbor(from: number, key: string): number | null {
  const step = STEPS[key];
  const at = SPOTS[from];
  if (!step || !at) return null;
  const to = SPOTS.findIndex((s) => s.column === at.column + step[0] && s.row === at.row + step[1]);
  return to < 0 ? null : to;
}
