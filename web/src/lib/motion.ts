// How a turn speeds up and slows down. Follows `crates/motion`, for drawing the graph.
import type { Profile } from './api/Profile';

export interface Curve {
  /** Corners of the speed graph: seconds, and degrees per second. */
  points: [number, number][];
  /** Without the wait afterwards. */
  seconds: number;
}

export function curve(profile: Pick<Profile, 'speed' | 'accel'>, degrees: number): Curve {
  const { speed, accel } = profile;
  if (!(speed > 0) || !(accel > 0)) return { points: [[0, 0]], seconds: 0 };
  if ((speed * speed) / accel <= degrees) {
    const ramp = speed / accel;
    const seconds = degrees / speed + ramp;
    return { points: [[0, 0], [ramp, speed], [seconds - ramp, speed], [seconds, 0]], seconds };
  }
  const half = Math.sqrt(degrees / accel);
  return { points: [[0, 0], [half, half * accel], [2 * half, 0]], seconds: 2 * half };
}

/** Speed at a moment, between the corners. */
export function speedAt(c: Curve, t: number): number {
  for (let i = 1; i < c.points.length; i++) {
    const [t0, v0] = c.points[i - 1]!;
    const [t1, v1] = c.points[i]!;
    if (t <= t1) return v0 + ((v1 - v0) * (t - t0)) / (t1 - t0 || 1);
  }
  return 0;
}

/** Round steps for an axis from 0 to at least `max`. */
export function ticks(max: number, count = 4): number[] {
  if (!(max > 0)) return [0, 1];
  const rough = max / count;
  const size = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * size).find((s) => s >= rough - 1e-12)!;
  const out = [0];
  while (out.at(-1)! < max - step * 1e-6) out.push(Number((out.length * step).toPrecision(12)));
  return out;
}
