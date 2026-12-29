import type { Event } from '../api/Event';
import type { State } from '../api/State';

/** Applies one event. The server decides everything, and this only files it in the right place. */
export function reduce(state: State | null, event: Event): State | null {
  if (event.event === 'state') return event.data;
  // Anything before the first full state has nothing to apply to.
  if (state === null) return null;
  switch (event.event) {
    case 'machine':
      return { ...state, machine: event.data };
    case 'run':
      return { ...state, run: event.data };
    case 'step_done': {
      const { run, step } = event.data;
      // Empty while nobody has read the cube.
      const cube = event.data.cube || null;
      if (state.run?.id !== run) return { ...state, cube };
      return { ...state, cube, run: { ...state.run, steps_done: step } };
    }
    case 'run_ended':
      return { ...state, last_run: event.data, run: state.run?.id === event.data.id ? null : state.run };
    case 'cube':
      return { ...state, cube: event.data };
    case 'orientation':
      // What was read before belongs to a cube held another way.
      return { ...state, orientation: event.data, reading: null };
    case 'reading':
      return { ...state, reading: event.data };
    case 'settings':
      return { ...state, settings: event.data };
    case 'calibration':
      return { ...state, calibration: event.data };
    case 'mats':
      return { ...state, mats: event.data };
    case 'smart_cubes':
      return { ...state, smart_cubes: event.data };
    case 'smart_clocks':
      return { ...state, smart_clocks: event.data };
    case 'smart_turn': {
      const { id, cube } = event.data;
      const connected = state.smart_cubes.connected.map((c) => (c.id === id ? { ...c, cube } : c));
      return { ...state, smart_cubes: { ...state.smart_cubes, connected } };
    }
    case 'mock':
      return { ...state, mock: event.data };
    case 'duel':
      return { ...state, duel: event.data };
    case 'race':
      return { ...state, race: event.data };
    // For whoever draws the cube.
    case 'smart_held':
    case 'log':
    case 'times_changed':
    case 'famous_changed':
    case 'practice_changed':
      return state;
  }
}
