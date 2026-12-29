import { describe, expect, it } from 'vitest';
import { after, ahead, type Rotation, same, towards, turn, UPRIGHT } from '../src/lib/cube3d/held';

const HALF = Math.SQRT1_2;
const about = (axis: 0 | 1 | 2, degrees: number): Rotation => {
  const a = (degrees * Math.PI) / 360;
  const v = [0, 0, 0].map((_, i) => (i === axis ? Math.sin(a) : 0));
  return [v[0]!, v[1]!, v[2]!, Math.cos(a)];
};
const close = (a: readonly number[], b: readonly number[]) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 5));

describe('how a smart cube is held', () => {
  it('turns the way that right-handed axes do', () => {
    // A quarter turn to the right about the upright axis brings green to the right.
    close(turn([0, HALF, 0, HALF], [0, 0, 1]), [1, 0, 0]);
    close(turn(after(about(0, 90), about(1, 90)), [0, 0, 1]), turn(about(0, 90), turn(about(1, 90), [0, 0, 1])));
  });

  it('shows green in front at first, wherever the cube thinks that ahead is', () => {
    for (const degrees of [-170, -90, 0, 35, 120]) {
      const way = about(1, degrees);
      close(turn(after(ahead(way), way), [0, 0, 1]), [0, 0, 1]);
      close(turn(after(ahead(way), way), [0, 1, 0]), [0, 1, 0]);
    }
  });

  it('keeps the cube tilted as it really is', () => {
    const way = after(about(1, 80), about(0, 30));
    const shown = after(ahead(way), way);
    close(turn(shown, [0, 1, 0]), turn(about(0, 30), [0, 1, 0]));
    // Upside down stays upside down.
    const over = after(about(1, 50), about(2, 180));
    close(turn(after(ahead(over), over), [0, 1, 0]), [0, -1, 0]);
  });

  it('puts red to the right if green points up', () => {
    const way = after(about(1, 200), about(0, -90));
    const shown = after(ahead(way), way);
    close(turn(shown, [0, 0, 1]), [0, 1, 0]);
    close(turn(shown, [1, 0, 0]), [1, 0, 0]);
  });

  it('swings there the short way', () => {
    const to = about(1, 60);
    const minus = to.map((v) => -v) as unknown as Rotation;
    let shown: Rotation = UPRIGHT;
    for (let i = 0; i < 30 && !same(shown, to); i++) shown = towards(shown, minus, 0.4);
    expect(same(shown, to)).toBe(true);
    expect(same(UPRIGHT, to)).toBe(false);
  });
});
