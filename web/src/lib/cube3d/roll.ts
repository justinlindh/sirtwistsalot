// How the whole cube turns along, when a person makes a wide turn, a middle turn, or turns all of it.
import { Matrix4, Quaternion, Vector3 } from 'three';
import { NORMALS, type Turn } from '../cube/cube.ts';
import type { Held } from '../cube/scheme.ts';

export interface Roll {
  before: Quaternion;
  /** It belongs to the cube. Zero if the cube stays. */
  axis: Vector3;
  angle: number;
}

/** Brings these two sides to the top and the front. */
function holding({ up, front }: Held): Quaternion {
  const [y, z] = [new Vector3(...NORMALS[up]), new Vector3(...NORMALS[front])];
  return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(y.clone().cross(z), y, z)).invert();
}

/** From one way to hold it to another, the short way. */
export function rollOf([from, to]: readonly [Held, Held]): Roll {
  const before = holding(from);
  const { x, y, z, w } = before.clone().invert().multiply(holding(to));
  const axis = new Vector3(x, y, z).multiplyScalar(w < 0 ? -1 : 1);
  const angle = 2 * Math.atan2(axis.length(), Math.abs(w));
  return { before, axis: axis.normalize(), angle };
}

/** How the cube is held after a part of the way. */
export const rolled = ({ before, axis, angle }: Roll, progress: number): Quaternion =>
  before.clone().multiply(new Quaternion().setFromAxisAngle(axis, angle * progress));

/** How far a side turns about its outward axis, on a cube that rolls. */
export function angleOf(turn: Turn, roll: Roll): number {
  // Clockwise from outside is a negative angle. A half turn could go either way, and goes against the roll, so
  // that the layer stays where it is.
  const against = turn.quarters === 2 && roll.axis.dot(new Vector3(...NORMALS[turn.face])) < -0.5;
  return (-Math.PI / 2) * (turn.quarters === 3 ? -1 : against ? -2 : turn.quarters);
}
