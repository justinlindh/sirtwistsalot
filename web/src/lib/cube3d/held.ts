// How a smart cube is held, as rotations x, y, z, w. The cube's red side points along x, white along y and
// green along z, which are also the directions of the picture: x to the right, y up and z to the viewer.

export type Rotation = readonly [number, number, number, number];
type Vec = readonly [number, number, number];

export const UPRIGHT: Rotation = [0, 0, 0, 1];

/** First `b`, then `a`. */
export function after(a: Rotation, b: Rotation): Rotation {
  const [ax, ay, az, aw] = a;
  const [bx, by, bz, bw] = b;
  return [
    aw * bx + ax * bw + ay * bz - az * by,
    aw * by - ax * bz + ay * bw + az * bx,
    aw * bz + ax * by - ay * bx + az * bw,
    aw * bw - ax * bx - ay * by - az * bz,
  ];
}

export function turn([x, y, z, w]: Rotation, v: Vec): Vec {
  // Twice the cross product of the axis with the vector.
  const t: Vec = [2 * (y * v[2] - z * v[1]), 2 * (z * v[0] - x * v[2]), 2 * (x * v[1] - y * v[0])];
  return [
    v[0] + w * t[0] + y * t[2] - z * t[1],
    v[1] + w * t[1] + z * t[0] - x * t[2],
    v[2] + w * t[2] + x * t[1] - y * t[0],
  ];
}

const about = (angle: number): Rotation => [0, Math.sin(angle / 2), 0, Math.cos(angle / 2)];

/**
 * A cube knows which way is down, but not where the viewer is. So whichever way it's held now counts as
 * straight ahead, with green in front, or red to the right if green points up or down.
 */
export function ahead(way: Rotation): Rotation {
  const green = turn(way, [0, 0, 1]);
  if (Math.hypot(green[0], green[2]) > 0.5) return about(-Math.atan2(green[0], green[2]));
  const red = turn(way, [1, 0, 0]);
  return about(Math.atan2(red[2], red[0]));
}

/** Goes part of the way from one to the other. Close enough to even for small steps. */
export function towards(from: Rotation, to: Rotation, part: number): Rotation {
  const sign = from.reduce((sum, v, i) => sum + v * to[i]!, 0) < 0 ? -1 : 1;
  const mixed = from.map((v, i) => v * (1 - part) + sign * to[i]! * part);
  const length = Math.hypot(...mixed);
  return length < 1e-6 ? to : (mixed.map((v) => v / length) as unknown as Rotation);
}

export function same(a: Rotation, b: Rotation): boolean {
  return Math.abs(a.reduce((sum, v, i) => sum + v * b[i]!, 0)) > 0.99999;
}
