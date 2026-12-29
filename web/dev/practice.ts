// The stand-in's side of the Practice page. The real cases, but less of the rest is random.
import type { Action } from '../src/lib/api/Action';
import type { Handover } from '../src/lib/api/Handover';
import type { Practice } from '../src/lib/api/Practice';
import type { PracticeChoice } from '../src/lib/api/PracticeChoice';
import { applyTurns, FACES, OPPOSITE } from '../src/lib/cube/cube.ts';
import { type Scheme, schemeOf, sideOf, toUsual } from '../src/lib/cube/scheme.ts';
import cases from './cases.json' with { type: 'json' };
import { randomCube } from './solver.ts';

export const FIRST_CHOICE: PracticeChoice = { set: 'pll', pll: [], oll: [], f2l: [], color: 'U' };

export const practice = (choice: PracticeChoice): Practice => ({ ...cases, choice });

const any = <T>(list: readonly T[]): T => list[Math.floor(Math.random() * list.length)]!;

const NAMES = { pll: 'PLL', oll: 'OLL', last_layer: 'Last layer', f2l: 'F2L', cross: 'Cross' };

/** Tips the cube over at most once from how it lies, so that this color is on top. */
function tippedUp(scheme: Scheme, color: (typeof FACES)[number]) {
  const side = sideOf(scheme, color);
  return { up: color, front: scheme[side === 'F' ? 'D' : side === 'B' ? 'U' : 'F'] };
}

export function deal(action: Extract<Action, { kind: 'practice' }>, scheme: Scheme): Handover {
  const hold = tippedUp(scheme, OPPOSITE[action.color ?? any(FACES)]);
  const name = NAMES[action.set];
  if (action.set === 'cross') return { case: name, cube: randomCube(), hold };
  const set = action.set === 'last_layer' ? 'oll' : action.set;
  const one = any(cases[set].filter((c) => action.cases.length === 0 || action.cases.includes(c.id)));
  const held = applyTurns(one.cube, [{ face: 'U', quarters: any([1, 2, 3] as const) }]);
  return { case: action.set === 'last_layer' ? name : `${name} ${one.id}`, cube: toUsual(held, schemeOf(hold)), hold };
}
