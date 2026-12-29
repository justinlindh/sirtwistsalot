// How a person would hold the cube while the machine repeats their solve.
import type { Plan } from '../api/Plan';
import { type Held, type Scheme, sideOf, UPRIGHT } from '../cube/scheme.ts';

type Written = Pick<Plan, 'written'>;

/** The live cube is relative to the machine, so these are the machine's sides that go on top and in front. */
const inMachine = ({ up, front }: Held, scheme: Scheme): Held => ({ up: sideOf(scheme, up), front: sideOf(scheme, front) });

/** Before the first turn of a side. Whoever turns the whole cube before that does it off the clock. */
export function holdAtStart({ written }: Written, scheme: Scheme): Held {
  const first = written.findIndex((t) => t.steps > 0);
  return inMachine(written[first - 1]?.hold ?? UPRIGHT, scheme);
}

/** With so many steps done, one at least: how it's held then, and how after each turn of the whole cube that follows. */
export function holdsAfter({ written }: Written, step: number, scheme: Scheme): [Held, ...Held[]] {
  let left = step;
  const at = written.findIndex((t) => (left -= t.steps) <= 0 && t.steps > 0);
  // A middle turn may take two steps, and the whole cube only turns along with the last one.
  const now = left === 0 ? written[at] : written[at - 1];
  const then = [];
  for (let i = at + 1; left === 0 && at >= 0 && written[i]?.steps === 0; i++) then.push(inMachine(written[i]!.hold, scheme));
  return [inMachine(now?.hold ?? UPRIGHT, scheme), ...then];
}
