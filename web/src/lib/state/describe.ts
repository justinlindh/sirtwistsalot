// Puts the machine's state into words. No drawing and no guessing.
import type { Action } from '../api/Action';
import type { Handover } from '../api/Handover';
import type { Outcome } from '../api/Outcome';
import type { Problem } from '../api/Problem';
import type { Ring } from '../api/Ring';
import type { RunProgress } from '../api/RunProgress';
import type { RunSummary } from '../api/RunSummary';
import type { Stage } from '../api/Stage';
import type { State } from '../api/State';
import type { Tips } from '../api/Tips';
import type { Link } from './connection.ts';

export interface Status {
  label: string;
  /** Colors the mark like the ring on the Start button. `null` when the ring isn't known. */
  ring: Ring | null;
}

export const STAGES: Readonly<Record<Stage, string>> = {
  read: 'Reading',
  plan: 'Planning',
  countdown: 'Get ready',
  turn: 'Turning',
  check: 'Checking',
  rest: 'Resting',
};

/** In the mock the page goes on while the machine is off or starts. */
export function asleep(state: State | null): 'Off' | 'Starting' | null {
  switch (state?.machine.blocked?.code) {
    case 'switched_off':
    case 'shut_down':
      return 'Off';
    case 'starting':
      return 'Starting';
    default:
      return null;
  }
}

export function describe(state: State | null, link: Link): Status {
  if (state === null || link === 'connecting') return { label: 'Connecting', ring: null };
  if (link === 'lost') return { label: 'Not connected', ring: null };
  const { machine, run } = state;
  const { safety, ring } = machine;
  const label = () => {
    const sleeping = asleep(state);
    if (sleeping) return sleeping;
    if (!machine.link_up) return 'Pico not answering';
    if (safety === 'switch_stuck') return 'Unplug the machine';
    if (run?.countdown) return `Starts in ${run.countdown}`;
    if (run) return STAGES[run.stage];
    if (machine.blocked?.code === 'off_briefly') return 'Not ready';
    if (typeof safety === 'object') return 'Stopped';
    switch (safety) {
      case 'open':
        return 'Open';
      case 'no_power':
        return 'No motor power';
      case 'moving':
        return 'Moving';
      default:
        if (machine.blocked) return 'Not ready';
        if (ring === 'red') return 'Failed';
        return ring === 'green' ? 'Solved' : 'Ready';
    }
  };
  return { label: label(), ring };
}

/** Why nothing can start now, or `null` if it can. */
export function whyNot(state: State | null, link: Link): Problem | null {
  if (state === null || link === 'connecting') {
    return { code: 'connecting', message: 'Connecting to the machine.', fix: null };
  }
  if (link === 'lost') {
    return { code: 'lost', message: 'No connection to the machine.', fix: 'If you need to stop it, press Start on it or lift the lid.' };
  }
  if (state.run) return { code: 'running', message: `${actionTitle(state.run.action)} is running.`, fix: 'Wait for it, or press Stop.' };
  if (state.calibration.active) {
    return { code: 'calibrating', message: 'A calibration step is open.', fix: 'Finish or cancel it first.' };
  }
  return state.machine.blocked;
}

/** Whether the steps that everything but the first run needs are done. */
export function isCalibrated(state: State): boolean {
  return state.calibration.steps.every((s) => s.done_at !== null || !['cutoffs', 'directions', 'square'].includes(s.step));
}

export function actionTitle(action: Action): string {
  switch (action.kind) {
    case 'solve':
      return 'Solve';
    case 'scramble':
      return 'Scramble';
    case 'set_scramble':
      return 'Set to scramble';
    case 'set_state':
      return 'Set to painted cube';
    case 'pattern':
      return 'Pattern';
    case 'turns':
      return 'Turns';
    case 'endurance':
      return 'Endurance';
    case 'solve_in':
      return action.total_ms === null ? 'Solve at full speed' : `Solve in ${seconds(action.total_ms)}`;
    case 'repeat':
      return action.turns === null ? "The machine's way" : `Repeat: ${action.name}`;
    case 'puppet':
      return 'Puppet';
    case 'practice':
      return 'Practice';
    case 'solve_up_to':
      return 'Solve up to here';
  }
}

/** What a run left for a person to go on with. */
export const handoverOf = (action: Action): Handover | null =>
  action.kind === 'practice' || action.kind === 'solve_up_to' ? action.handover : null;

/** For the history, where the case is no secret any more. */
export function actionInFull(action: Action): string {
  const left = handoverOf(action);
  if (left === null) return actionTitle(action);
  return action.kind === 'practice' ? `Practice: ${left.case}` : left.case;
}

export const OUTCOMES: Readonly<Record<Outcome, string>> = {
  done: 'Done',
  wrong: 'Wrong result',
  stopped: 'Stopped',
  failed: 'Failed',
};

/** The fitted tips, in words for someone who has never seen them. */
export const TIPS: Readonly<Record<Tips, { name: string; use: string }>> = {
  claw: { name: 'Robot tips', use: 'for cubes with robot caps' },
  corner: { name: 'Standard tips', use: 'for ordinary cubes' },
};

/**
 * What is still true of a run's problem. What to do after a stop depends on how the machine stands
 * now, and it says that itself.
 */
export const lasting = (problem: Problem, outcome: Outcome): Problem =>
  outcome === 'stopped' ? { ...problem, fix: null } : problem;

/** One line for a run that has ended. */
export function verdict(run: RunSummary): string {
  if (run.outcome === 'done') {
    const time = run.times.total_ms === null ? '' : ` in ${seconds(run.times.total_ms)}`;
    const turns = `${run.turns} ${run.turns === 1 ? 'turn' : 'turns'}`;
    const { clock } = run.times;
    if (clock) {
      const limited = clock.limited ? ', as fast as it goes' : '';
      return `${run.action.kind === 'repeat' ? actionTitle(run.action) : 'Solved'} in ${seconds(clock.ms)}${limited}, ${turns}`;
    }
    switch (run.action.kind) {
      case 'solve':
        return `Solved${time}, ${turns}`;
      case 'scramble':
        return `Scrambled${time}, ${turns}`;
      case 'endurance':
        return `Endurance finished${time}`;
      // Most of the time went by without a turn.
      case 'puppet':
        return `Puppet, ${turns}`;
      default:
        return `Done${time}, ${turns}`;
    }
  }
  return `${actionTitle(run.action)}: ${OUTCOMES[run.outcome].toLowerCase()}`;
}

export function runTitle(run: RunProgress): string {
  const again = run.attempt > 1 ? `, try ${run.attempt}` : '';
  const round = run.round !== null ? `, round ${run.round}` : '';
  return actionTitle(run.action) + round + again;
}

/** With a space that doesn't break, such as `0.24 s` or `2 min 5 s`. */
export function seconds(ms: number): string {
  if (ms < 60_000) return `${(ms / 1000).toFixed(2)}\u00a0s`;
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)} min ${s % 60} s`;
}

/** The same, for the middle of a sentence. */
export const whenInText = (at: number): string => when(at).replace(/^Today/, 'today');

export const volts = (mv: number): string => `${(mv / 1000).toFixed(1)} V`;

export function when(at: number, now = Date.now()): string {
  const d = new Date(at);
  // The parts stay whole, so a narrow column breaks between day and time.
  const whole = (text: string) => text.replaceAll(/\s/g, '\u00a0');
  const time = whole(d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }));
  if (d.toDateString() === new Date(now).toDateString()) return `Today ${time}`;
  return `${whole(d.toLocaleDateString([], { day: 'numeric', month: 'short' }))} ${time}`;
}
