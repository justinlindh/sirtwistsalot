// Connects the machine's reports to the 3D cube.
import type { Event } from '../api/Event';
import type { State } from '../api/State';
import { applyTurns, between, readSteps } from '../cube/cube.ts';
import { type Held, type Scheme, USUAL } from '../cube/scheme.ts';
import { holdsAfter } from './hands.ts';
import type { TurnPlayer } from './player.ts';

/**
 * Passes one event on. `state` already includes the event. A turn is animated only if it explains
 * the reported cube. Otherwise something was missed, and the cube is shown as reported. Returns
 * whether there is anything new to draw.
 */
export function feed(player: TurnPlayer, event: Event, state: State | null, now: number, hidden: boolean, scheme: Scheme = USUAL): boolean {
  switch (event.event) {
    case 'state':
      if ((state?.cube ?? null) === player.latest) return false;
      player.set(state?.cube ?? null);
      return true;
    case 'cube':
      if (event.data === player.latest) return false;
      player.set(event.data);
      return true;
    case 'step_done': {
      const { run, step, cube } = event.data;
      if (cube === '') {
        // Nobody has read the cube yet, so it stays gray.
        if (player.latest === null) return false;
        player.set(null);
        return true;
      }
      const plan = state?.run?.id === run ? state.run.plan : null;
      const names = plan?.steps[step - 1];
      // Turns that a person wrote show the cube the way they would hold it.
      const held: Held | undefined = plan && plan.written.length > 0 ? holdsAfter(plan, step, scheme)[0] : undefined;
      const before = player.latest;
      // Without a plan, such as in Puppet, the two cubes say what was turned.
      const turns = names ? (readSteps([names])[0] ?? []) : before === null ? [] : (between(before, cube) ?? []);
      if (!hidden && before !== null && applyTurns(before, turns) === cube) player.push(turns, cube, now, held);
      else player.set(cube, held);
      return true;
    }
    default:
      return false;
  }
}
