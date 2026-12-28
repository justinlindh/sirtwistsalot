import type { State } from '../api/State';

/**
 * What a refusal can be about: how the machine stands, and what hands have done to it. A message about
 * one situation is out of date in another.
 *
 * It leaves out what changes by itself while the situation stays the same, such as the stickers during
 * a run or the time left.
 */
export function situation(state: State | null): string {
  if (state === null) return '';
  const { machine, mock, waiting, calibration } = state;
  return JSON.stringify([
    machine.safety,
    machine.link_up,
    machine.top_camera_up,
    machine.lower_camera_up,
    machine.inputs.loop_closed,
    waiting !== null,
    calibration.active?.step,
    mock && [
      mock.lid_closed, mock.lever_closed, mock.heat_tripped, mock.stop_pressed, mock.power_on,
      mock.tips, mock.cube !== null, mock.up, mock.front,
    ],
  ]);
}
