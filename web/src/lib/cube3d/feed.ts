// Connects the machine's reports to the 3D cube.
import type { Event } from '../api/Event';
import type { State } from '../api/State';
import { applyTurns, readSteps } from '../cube/cube.ts';
import type { TurnPlayer } from './player.ts';

/**
 * Passes one event on. `state` already includes the event. A turn is animated only if it explains
 * the reported cube. Otherwise something was missed, and the cube is shown as reported. Returns
 * whether there is anything new to draw.
 */
export function feed(player: TurnPlayer, event: Event, state: State | null, now: number, hidden: boolean): boolean {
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
      const names = state?.run?.id === run ? state.run.plan?.steps[step - 1] : undefined;
      const turns = names ? (readSteps([names])[0] ?? []) : [];
      const before = player.latest;
      if (!hidden && before !== null && applyTurns(before, turns) === cube) player.push(turns, cube, now);
      else player.set(cube);
      return true;
    }
    default:
      return false;
  }
}
