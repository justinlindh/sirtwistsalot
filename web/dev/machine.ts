// A stand-in for the machine and its server logic, for developing and testing the page.
// It imitates behavior that the page depends on. It is not a model of the hardware.
import type { Action } from '../src/lib/api/Action';
import type { CalibrationInput } from '../src/lib/api/CalibrationInput';
import type { CalibrationSession } from '../src/lib/api/CalibrationSession';
import type { CalibrationStatus } from '../src/lib/api/CalibrationStatus';
import type { CalibrationStep } from '../src/lib/api/CalibrationStep';
import type { Event } from '../src/lib/api/Event';
import type { Face } from '../src/lib/api/Face';
import type { LogLine } from '../src/lib/api/LogLine';
import type { MachineStatus } from '../src/lib/api/MachineStatus';
import type { Mat } from '../src/lib/api/Mat';
import type { MockAction } from '../src/lib/api/MockAction';
import type { MockFault } from '../src/lib/api/MockFault';
import type { MockScenario } from '../src/lib/api/MockScenario';
import type { MockMat } from '../src/lib/api/MockMat';
import type { MockMatAction } from '../src/lib/api/MockMatAction';
import type { MockState } from '../src/lib/api/MockState';
import type { Orientation } from '../src/lib/api/Orientation';
import type { Pattern } from '../src/lib/api/Pattern';
import type { Plan } from '../src/lib/api/Plan';
import type { Problem } from '../src/lib/api/Problem';
import type { Profile } from '../src/lib/api/Profile';
import type { Race } from '../src/lib/api/Race';
import type { Reading } from '../src/lib/api/Reading';
import type { RepeatedTurn } from '../src/lib/api/RepeatedTurn';
import type { Ring } from '../src/lib/api/Ring';
import type { RunDetail } from '../src/lib/api/RunDetail';
import type { RunProgress } from '../src/lib/api/RunProgress';
import type { RunSummary } from '../src/lib/api/RunSummary';
import type { SafetyState } from '../src/lib/api/SafetyState';
import type { Settings } from '../src/lib/api/Settings';
import type { SettingsVersion } from '../src/lib/api/SettingsVersion';
import type { Duel } from '../src/lib/api/Duel';
import type { SmartClock } from '../src/lib/api/SmartClock';
import type { SmartCubes } from '../src/lib/api/SmartCubes';
import type { State } from '../src/lib/api/State';
import type { Tips } from '../src/lib/api/Tips';
import type { StickerCorrection } from '../src/lib/api/StickerCorrection';
import type { StopReason } from '../src/lib/api/StopReason';
import { checkCube } from '../src/lib/cube/check.ts';
import { type Held, schemeOf, toMachine, toUsual, WAYS } from '../src/lib/cube/scheme.ts';
import { COLOR_NAMES } from '../src/lib/cube/colors.ts';
import { applyTurn, applyTurns, faceOf, FACES, inverse, isFace, OPPOSITE, SOLVED, writeTurn, type Turn } from '../src/lib/cube/cube.ts';
import { parseNotation, writeTurns } from '../src/lib/cube/notation.ts';
import { deal, FIRST_CHOICE, solvedUpTo } from './practice.ts';
import { cameraOf, faceCorners, HIDDEN, outline, STICKER_RGB } from './picture.ts';
import { CORNER, defaults, PROFILES, schema, SCHEMA, SLACK, turnMs } from './schema.ts';
import { between, randomCube, solve } from './solver.ts';
import { StandInWifi } from './wifi.ts';

export class Refusal extends Error {
  readonly status: number;
  readonly problem: Problem & { at?: number };
  constructor(status: number, code: string, message: string, fix: string | null = null, at?: number) {
    super(message);
    this.status = status;
    this.problem = at === undefined ? { code, message, fix } : { code, message, fix, at };
  }
}

const pick = <T>(list: readonly T[]): T => list[Math.floor(Math.random() * list.length)]!;

const problem = (code: string, message: string, fix: string | null = null): Problem => ({ code, message, fix });

/** Ends a run from the inside. */
class RunEnd extends Error {
  readonly outcome: 'stopped' | 'failed' | 'wrong';
  readonly problem: Problem | null;
  constructor(outcome: 'stopped' | 'failed' | 'wrong', why: Problem | null) {
    super(why?.message ?? 'Skipped');
    this.outcome = outcome;
    this.problem = why;
  }
}

const STOPS: Record<StopReason, Problem> = {
  loop_opened: problem('loop_opened', 'The lid or lever was opened, so the motors went off.', 'Close both, then press Start to go again.'),
  power_lost: problem('power_lost', 'The motors lost power.', 'Unplug the machine and check the MOTORS fuse. Then open and close the lid.'),
  driver_fault: problem('driver_fault', 'A motor driver shut itself off.', 'Let it cool for a minute, then open and close the lid.'),
  requested: problem('stop_requested', 'You stopped the run.', 'Press Start or choose something to go on.'),
  start_pressed: problem('stopped', 'You stopped the machine.', 'Press Start or choose something to go on.'),
  link_lost: problem('link_lost', "The Pico stopped hearing from the program, so it stopped the run.", 'Restart the program from the System page.'),
};

export const PATTERNS: Pattern[] = (
  [
    ['checkerboard', 'Checkerboard', 'U2 D2 F2 B2 L2 R2'],
    ['six_spots', 'Six spots', "U D' R L' F B' U D'"],
    ['cube_in_cube', 'Cube in a cube', "F L F U' R U F2 L2 U' L' B D' B' L2 U"],
    ['cube_cube_cube', 'Cube in a cube in a cube', "U' L' U' F' R2 B' R F U B2 U B' L U' F U R F'"],
    ['superflip', 'Superflip', "U R2 F B R B2 R U2 L B2 R U' D' R2 F R' L B2 U2 F2"],
    ['cross', 'Crosses', "R2 L' D F2 R' D' R' L U' D R D B2 R' U D2"],
    ['stripes', 'Stripes', "F U F R L2 B D' R D2 L D' B R2 L F U F"],
    ['anaconda', 'Snake', "L U B' U' R L' B R' F B' D R D' F'"],
  ] as const
).map(([id, name, text]) => ({ id, name, cube: applyTurns(SOLVED, notation(text)) }));

export const SCENARIOS: MockScenario[] = [
  { id: 'first_power_up', name: 'First power-up', about: 'Empty and open, with nothing calibrated.' },
  { id: 'interrupted', name: 'Lid opened during a solve', about: 'Starts a solve and opens the lid after a few turns.' },
  { id: 'motor_fuse', name: 'MOTORS fuse blows', about: 'Starts a solve and blows the fuse.' },
  { id: 'misread', name: 'Misread sticker', about: 'Starts a solve with a sticker that reads as the wrong color.' },
];

function notation(text: string): Turn[] {
  const p = parseNotation(text);
  if (!p.ok) throw new Error(p.mistake.message);
  return p.turns;
}

interface Active {
  progress: RunProgress;
  abort: AbortController;
  startedAt: number;
}

export interface Options {
  /** Scales machine time. Presses of the button stay in real time. */
  speed?: number;
  /** Past runs to begin with. */
  history?: number;
  /** Solves by hand to begin with. */
  times?: number;
  /** Famous solves to begin with, all of them made up. */
  famous?: number;
  /** Begins open and empty, with nothing calibrated. */
  fresh?: boolean;
  profile?: string;
  /** How the first cube sits in the machine. White up and green in front if left out. */
  held?: Held;
  notice?: Problem;
}

export class Machine {
  readonly startedAt = Date.now();
  readonly log: LogLine[] = [];
  readonly runs: RunDetail[] = [];
  readonly versions: (SettingsVersion & { settings: Settings })[] = [];

  private readonly listeners = new Set<(event: Event) => void>();
  private readonly timers = new Set<ReturnType<typeof setTimeout>>();
  private mockState: MockState;
  private settings: Settings;
  private steps: CalibrationStatus[];
  private session: CalibrationSession | null = null;
  private sessionData = 0;
  private cube: string | null = null;
  private reading: Reading | null = null;
  private active: Active | null = null;
  private stopped: { reason: StopReason; needs_lid: boolean } | null = null;
  private shown: 'solved' | 'failed' | null = null;
  private lightsUntil = 0;
  private startDownAt = 0;
  private holdReached = false;
  /** How the cube really sits in the machine, and what the cameras made of it. */
  private get held(): Held {
    return { up: this.mockState.up, front: this.mockState.front };
  }
  private hold({ up, front }: Held): void {
    this.mockState = { ...this.mockState, up, front };
  }
  /** What the server would say about smart cubes. Tests set it as they need it. */
  private smartClocks: SmartClock[] = [];
  private duel: Duel | null = null;
  /** What the hand has done that the machine has yet to do. */
  private toFollow: Turn[] = [];
  private smartCubes: SmartCubes = { radio: true, connected: [], known: [], nearby: [] };
  private seen: Orientation | null = null;
  /** Looked after by `Races`. */
  race: Race = { levels: [], knows_you: false, won: [], now: null };
  /** What the last reading's pictures show. */
  private photo: { cube: string; held: Held } | null = null;
  private readonly lastProfile: Record<Tips, string> = { claw: 'Careful', corner: CORNER };
  private readonly notice: Problem | null;
  readonly wifi = new StandInWifi((ms, f) => this.later(ms, f));
  private nextId = 1;
  private sentStatus = '';

  constructor(options: Options = {}) {
    const fresh = options.fresh ?? false;
    this.mockState = {
      lid_closed: !fresh,
      lever_closed: !fresh,
      heat_tripped: false,
      power_on: true,
      cube: fresh ? null : randomCube(),
      ...(options.held ?? WAYS[0]!),
      tips: 'claw',
      filament: 'as_drawn',
      faults: [],
      speed: options.speed ?? 1,
      scenario: null,
      pi_on: true,
      start_trouble: null,
      away: false,
      mat: { plugged: false, kind: 'start_stop', thousandths: true, noisy: false, hands: [false, false], ready: false, running: false, ms: 0 },
      smart: [],
    };
    this.seen = fresh ? null : this.held;
    this.notice = options.notice ?? null;
    this.settings = {
      version: 1,
      values: { ...defaults(), 'motion.profile': options.profile ?? (fresh ? 'First run' : 'Careful') },
      profiles: structuredClone(PROFILES),
    };
    const day = 86_400_000;
    const results = ['All three seen', 'No motor flipped', 'All six square', 'Sharp', 'Six colors stored', 'Suggested 1900 °/s'];
    this.steps = (['cutoffs', 'directions', 'square', 'cameras', 'colors', 'speed'] as const).map((step, i) => ({
      step,
      done_at: fresh || step === 'speed' ? null : Date.now() - 4 * day + i * 600_000,
      result: fresh || step === 'speed' ? null : results[i]!,
      blocked: null,
    }));
    this.saveVersion([], Date.now() - 6 * day);
    if (!fresh) {
      this.settings = { ...this.settings, version: 2, values: { ...this.settings.values, 'solver.budget_ms': 120 } };
      this.saveVersion(['solver.budget_ms'], Date.now() - 2 * day);
    }
    this.seedHistory(options.history ?? (fresh ? 0 : 34));
    this.say('info', 'server', 'Started with the stand-in machine');
    this.say('info', 'pico', 'Hello from firmware 0.1.0');
    this.update();
  }

  close(): void {
    this.active?.abort.abort();
    for (const t of this.timers) clearTimeout(t);
    this.listeners.clear();
  }

  listen(f: (event: Event) => void): () => void {
    this.listeners.add(f);
    return () => this.listeners.delete(f);
  }

  private emit(event: Event): void {
    for (const f of this.listeners) f(event);
  }

  private say(level: string, source: string, text: string): void {
    const line = { at: Date.now(), level, source, text };
    this.log.push(line);
    if (this.log.length > 500) this.log.shift();
    this.emit({ event: 'log', data: line });
  }

  private later(ms: number, f: () => void): ReturnType<typeof setTimeout> {
    const t = setTimeout(() => {
      this.timers.delete(t);
      f();
    }, ms);
    this.timers.add(t);
    return t;
  }

  // ---- State -------------------------------------------------------------------------------

  state(): State {
    return {
      mode: { mock_motion: true, mock_cameras: true, mock_screen: true, mock_smart_cubes: true, version: '0.1.0' },
      machine: this.status(),
      cube: this.cube,
      orientation: this.seen,
      run: this.active?.progress ?? null,
      last_run: this.runs.find((r) => r.summary.part_of === null)?.summary ?? null,
      reading: this.reading,
      settings: this.settings,
      calibration: this.calibration(),
      race: this.race,
      duel: this.duel,
      mats: this.mats,
      smart_cubes: this.smartCubes,
      smart_clocks: this.smartClocks,
      mock: this.mockState,
    };
  }

  /** The cube as it really is, for pictures and tests. */
  get trueCube(): string | null {
    return this.mockState.cube;
  }

  /** The colors on the machine's sides, as they really are. */
  get trueScheme() {
    return schemeOf(this.held);
  }

  get lastPhoto() {
    return this.reading && this.photo;
  }

  get lightsOn(): boolean {
    return this.lightsUntil > Date.now() || this.active !== null || this.session !== null;
  }

  has(kind: MockFault['kind']): boolean {
    return this.mockState.faults.some((f) => f.kind === kind);
  }

  cameraUp(camera: 'top' | 'lower'): boolean {
    return !this.mockState.faults.some((f) => f.kind === 'camera_unplugged' && f.camera === camera);
  }

  private get loop(): boolean {
    const m = this.mockState;
    return m.lid_closed && m.lever_closed && !m.heat_tripped;
  }

  private get motorMv(): number {
    const m = this.mockState;
    return m.power_on && !this.has('motor_fuse') && (this.loop || this.has('switch_stuck')) ? 24_120 : 0;
  }

  private safety(): SafetyState {
    if (!this.loop) return this.has('switch_stuck') ? 'switch_stuck' : 'open';
    if (this.stopped) return { stopped: this.stopped };
    if (this.motorMv < 22_000) return 'no_power';
    if (this.active) return 'moving';
    return 'ready';
  }

  private ring(): Ring {
    if (this.has('switch_stuck') && !this.loop) return 'red';
    if (!this.loop) return 'dark';
    if (this.stopped || this.shown === 'failed' || this.has('link_frozen')) return 'red';
    if (this.holdReached) return 'purple';
    if (this.active) return 'white';
    if (this.shown === 'solved') return 'green';
    return this.blocked() ? 'dark' : 'blue';
  }

  private pico: Problem | null = null;

  /** Why the Pico can't be used, as only the real machine knows it. */
  setPico(why: Problem | null): void {
    this.pico = why;
    this.update();
  }

  private blocked(): Problem | null {
    const m = this.mockState;
    if (this.pico) return this.pico;
    if (this.has('link_frozen')) return problem('link_down', "The Pico isn't answering.", 'Restart the program from the System page.');
    if (this.has('switch_stuck') && !this.loop) {
      return problem('switch_stuck', 'The motors still have power with the lid open.', 'Unplug the machine and check the motor switch.');
    }
    for (const camera of ['top', 'lower'] as const) {
      if (!this.cameraUp(camera)) return problem('camera_down', `The ${camera} camera isn't answering.`, 'Check its cable.');
    }
    if (m.cube === null && !this.loop) return problem('empty', 'The machine is empty.', 'Put a cube in, then close the lever and the lid.');
    if (!this.loop) return problem('loop_open', 'The lid or lever is open.', 'Close both to start.');
    if (m.cube === null) return problem('empty', 'No cube was seen going in.', 'Open the lid and put one in.');
    if (this.stopped?.needs_lid) {
      const why = STOPS[this.stopped.reason];
      if (this.stopped.reason === 'power_lost' && this.motorMv === 0) return problem('no_power', 'The motors have no power.', 'Unplug the machine and check the MOTORS fuse.');
      return why;
    }
    if (this.motorMv === 0) return problem('no_power', 'The motors have no power.', 'Unplug the machine and check the MOTORS fuse.');
    return null;
  }

  private status(): MachineStatus {
    return {
      link_up: !this.has('link_frozen'),
      top_camera_up: this.cameraUp('top'),
      lower_camera_up: this.cameraUp('lower'),
      inputs: {
        loop_closed: this.loop,
        motor_mv: this.motorMv,
        fault: !this.loop || this.has('driver_fault'),
        start_pressed: this.startDownAt > 0,
      },
      safety: this.safety(),
      ring: this.ring(),
      motors_on: this.active?.progress.stage === 'turn',
      lights_on: this.lightsOn,
      square_known: true,
      tips: this.mockState.tips,
      blocked: this.blocked(),
      notice: this.notice,
    };
  }

  private update(): void {
    const status = this.status();
    const key = JSON.stringify(status);
    if (key === this.sentStatus) return;
    this.sentStatus = key;
    this.emit({ event: 'machine', data: status });
  }

  private mockChanged(): void {
    this.lookAtCaps();
    this.emit({ event: 'mock', data: this.mockState });
    this.update();
    this.watchCutoffs();
  }

  // ---- Starting and stopping -----------------------------------------------------------------

  puppet(): void {
    const hand = this.smartCubes.connected.find((c) => !c.in_machine);
    if (!hand) throw new Refusal(409, 'no_smart_cube', 'There is no cube to follow.', 'Turn a side of your smart cube, and it connects.');
    this.start({ kind: 'puppet' });
  }

  start(action: Action): void {
    this.validate(action);
    if (this.active) throw new Refusal(409, 'running', 'A run is already going.', 'Wait for it, or press Stop.');
    if (this.session) throw new Refusal(409, 'calibrating', 'A calibration step is open.', 'Finish or cancel it first.');
    const blocked = this.blocked();
    if (blocked) throw new Refusal(409, blocked.code, blocked.message, blocked.fix);
    void this.run(action);
  }

  setRace(race: Race): void {
    this.race = race;
    this.emit({ event: 'race', data: race });
  }

  /** Ends the present run without a stop. */
  skip(): void {
    this.active?.abort.abort(new RunEnd('stopped', null));
  }

  stop(reason: StopReason = 'requested'): void {
    const wasRunning = this.active !== null;
    if (reason !== 'requested' || wasRunning) {
      this.stopped = { reason, needs_lid: reason === 'power_lost' || reason === 'driver_fault' };
      this.shown = null;
    }
    this.active?.abort.abort(new RunEnd('stopped', STOPS[reason]));
    this.update();
  }

  private press(pressed: boolean): void {
    if (pressed) {
      if (this.startDownAt > 0) return;
      if (this.active) {
        this.stop('start_pressed');
        return;
      }
      this.startDownAt = Date.now();
      const at = this.startDownAt;
      this.later(Number(this.settings.values['button.hold_ms']), () => {
        if (this.startDownAt !== at || this.active || this.blocked()) return;
        this.holdReached = true;
        this.update();
      });
      this.update();
      return;
    }
    if (this.startDownAt === 0) return;
    const held = Date.now() - this.startDownAt;
    this.startDownAt = 0;
    this.holdReached = false;
    const stuck = held > Number(this.settings.values['button.stuck_ms']);
    if (this.active || this.session || this.blocked() || stuck) {
      if (stuck) this.say('warn', 'pico', 'Start was held for too long and ignored');
      this.update();
      return;
    }
    const long = held >= Number(this.settings.values['button.hold_ms']);
    void this.run(long ? { kind: 'scramble', cube: null } : { kind: 'solve' });
  }

  choice = FIRST_CHOICE;

  // ---- Runs ----------------------------------------------------------------------------------

  private validate(action: Action): void {
    if (action.kind === 'set_scramble' || action.kind === 'turns') {
      const p = parseNotation(action.text);
      if (!p.ok) throw new Refusal(422, 'bad_notation', p.mistake.message, null, p.mistake.at);
      if (p.turns.length === 0 && action.kind === 'turns') throw new Refusal(422, 'nothing', 'There are no turns to do.');
    }
    if (action.kind === 'repeat') {
      for (const [name, text] of [['Scramble', action.scramble], ['Turns', action.turns ?? '']] as const) {
        const p = parseNotation(text);
        if (!p.ok) throw new Refusal(422, 'bad_notation', `${name}: ${p.mistake.message}`, null, p.mistake.at);
      }
    }
    const cube = action.kind === 'set_state' || action.kind === 'scramble' ? action.cube : null;
    if (cube !== null) {
      const wrong = checkCube(cube);
      if (wrong) throw new Refusal(422, wrong.code, wrong.message, 'Check the stickers.');
    }
    if (action.kind === 'pattern' && !PATTERNS.some((p) => p.id === action.id)) {
      throw new Refusal(404, 'no_pattern', "That pattern doesn't exist.");
    }
  }

  /** The result, the usual way. `start` is relative to the machine. */
  private goal(action: Action, start: string | null): string | null {
    switch (action.kind) {
      case 'solve':
      case 'solve_in':
      case 'endurance':
        return SOLVED;
      case 'repeat':
        return applyTurns(SOLVED, notation(`${action.scramble}\n${action.turns ?? ''}`));
      case 'scramble':
        return action.cube ?? randomCube();
      case 'solve_up_to':
        return action.handover?.cube ?? solvedUpTo(action, this.scheme).cube;
      case 'practice':
        return action.handover?.cube ?? deal(action, this.scheme).cube;
      case 'set_scramble':
        return applyTurns(SOLVED, notation(action.text));
      case 'set_state':
        return action.cube;
      case 'pattern':
        return PATTERNS.find((p) => p.id === action.id)!.cube;
      case 'puppet':
        return null;
      case 'turns':
        return start && toUsual(applyTurns(start, notation(action.text)), this.scheme);
    }
  }

  private profile(): Profile {
    return this.settings.profiles.find((p) => p.name === this.settings.values['motion.profile']) ?? PROFILES[0]!;
  }

  private group(turns: Turn[]): Turn[][] {
    const steps: Turn[][] = [];
    for (const t of turns) {
      const last = steps.at(-1);
      const pairs = this.settings.values['motion.pair_opposite'] === true && this.mockState.tips === 'claw';
      if (pairs && last?.length === 1 && last[0]!.face === OPPOSITE[t.face]) last.push(t);
      else steps.push([t]);
    }
    return steps;
  }

  private stepMs(step: readonly Turn[], slower = 1): number {
    return Math.max(...step.map((t) => turnMs(this.profile(), t.quarters, slower, this.slack)));
  }

  /** The colors on the machine's sides, as far as the cameras have seen them. */
  private get scheme() {
    return schemeOf(this.seen);
  }

  /** `start` is relative to the machine, and `goal` the usual way. */
  private plan(action: Action, start: string | null, goal = this.goal(action, start)): Plan {
    let steps: Turn[][] = [];
    const written: RepeatedTurn[] = [];
    if (action.kind === 'repeat' && action.turns !== null) {
      const all = notation(`${action.scramble}\n${action.turns}`).slice(notation(action.scramble).length);
      const words = action.turns.trim().split(/\s+/);
      for (const [i, text] of words.entries()) {
        const own = all.splice(0, notation(text).length);
        const grouped = this.mockState.tips === 'claw' && own.length === 2 ? [own] : own.map((t) => [t]);
        steps.push(...grouped);
        const upTo = parseNotation(`${action.scramble}\n${words.slice(0, i + 1).join(' ')}`);
        written.push({ text, steps: grouped.length, hold: (upTo.ok && upTo.hold) || { up: 'U', front: 'F' } });
      }
    } else if (action.kind === 'turns') steps = this.group(notation(action.text));
    else if (start !== null && goal !== null) steps = this.group(between(start, toMachine(goal, this.scheme)));
    const scrambled = action.kind === 'scramble' || action.kind === 'set_state' || action.kind === 'pattern';
    let note: string | null = null;
    if (action.kind === 'set_scramble' || action.kind === 'turns') {
      const p = parseNotation(action.text);
      if (p.ok && p.hold) note = `Hold it with ${COLOR_NAMES[p.hold.up].toLowerCase()} up and ${COLOR_NAMES[p.hold.front].toLowerCase()} in front to see what you typed.`;
    }
    const natural = Math.round(steps.reduce((ms, s) => ms + this.stepMs(s), 0));
    const wanted = this.wanted(action);
    const total = Math.max(natural, wanted ?? 0);
    return {
      action: action.kind === 'scramble' ? { kind: 'scramble', cube: goal } : action,
      start: start && toUsual(start, this.scheme),
      goal,
      steps: steps.map((s) => s.map(writeTurn)),
      scramble: scrambled && goal ? writeTurns(solve(goal).reverse().map(inverse)) : null,
      estimated_ms: steps.length > 0 ? Math.round(steps.reduce((ms, s) => ms + this.stepMs(s), 0)) : null,
      note,
      timing: wanted === undefined ? null : {
        wanted_ms: wanted,
        total_ms: total,
        starts_ms: steps.map((_, i) => Math.round((i * total) / steps.length)),
        limited: wanted !== null && natural > wanted,
      },
      written,
    };
  }

  /** The time that a run was given. `null` is as fast as it goes, and `undefined` a run without a clock. */
  private wanted(action: Action): number | null | undefined {
    if (action.kind === 'solve_in') return action.total_ms;
    if (action.kind !== 'repeat') return undefined;
    return action.total_ms === null ? null : action.total_ms * { real: 1, quarter: 4, double: 0.5 }[action.pace];
  }

  preview(action: Action): Plan {
    this.validate(action);
    return this.plan(action, this.cube);
  }

  private async pause(ms: number, abort: AbortController): Promise<void> {
    abort.signal.throwIfAborted();
    await new Promise<void>((resolve, reject) => {
      const t = this.later(ms / this.mockState.speed, resolve);
      abort.signal.addEventListener('abort', () => {
        clearTimeout(t);
        this.timers.delete(t);
        reject(abort.signal.reason as Error);
      }, { once: true });
    });
  }

  private async run(asked: Action): Promise<void> {
    const action =
      asked.kind === 'practice' ? { ...asked, handover: deal(asked, this.scheme) }
      : asked.kind === 'solve_up_to' ? { ...asked, handover: solvedUpTo(asked, this.scheme) }
      : asked;
    const abort = new AbortController();
    const progress: RunProgress = {
      id: this.nextId++,
      action,
      stage: 'read',
      attempt: 1,
      round: action.kind === 'endurance' ? 1 : null,
      plan: null,
      steps_done: 0,
      times: { read_ms: null, plan_ms: null, turn_ms: null, check_ms: null, total_ms: null, clock: null },
      preparing: false,
      countdown: null,
      puppet: null,
    };
    this.active = { progress, abort, startedAt: Date.now() };
    this.shown = null;
    this.stopped = null;
    this.emit({ event: 'run', data: progress });
    this.update();
    this.say('info', 'machine', `Run ${progress.id} started: ${action.kind}`);
    const started = Date.now();
    const total = { turns: 0, steps: [] as string[][], step_ms: [] as number[], start: null as string | null, goal: null as string | null };
    let outcome: RunSummary['outcome'] = 'done';
    let why: Problem | null = null;
    try {
        this.update();
      if (action.kind === 'endurance') await this.endurance(action, abort, total);
      else if (action.kind === 'repeat') await this.repeat(action, abort, total);
      else if (action.kind === 'puppet') await this.follow(abort, total);
      else await this.once(action, abort, total);
      this.shown = this.mockState.cube === SOLVED && action.kind !== 'scramble' ? 'solved' : null;
      if (action.kind === 'endurance') why = problem('heat_check', 'The motors have worked for a while.', 'Feel each one now. None should be too hot to touch.');
    } catch (e) {
      if (!(e instanceof RunEnd)) {
        if (abort.signal.aborted) return;
        throw e;
      }
      outcome = e.outcome;
      why = e.problem;
      if (outcome !== 'stopped') this.shown = 'failed';
      this.say('error', 'machine', e.message);
    }
    this.active = null;
    const summary = this.record(action, outcome, why, progress, total, started, null);
    this.emit({ event: 'run_ended', data: summary });
    this.update();
  }

  private record(
    action: Action, outcome: RunSummary['outcome'], why: Problem | null, progress: RunProgress,
    total: { turns: number; steps: string[][]; step_ms: number[]; start: string | null; goal: string | null },
    started: number, partOf: number | null, id = progress.id,
  ): RunSummary {
    const summary: RunSummary = {
      id,
      started_at: started,
      action,
      outcome,
      turns: total.turns,
      times: { ...progress.times },
      profile: this.profile().name,
      problem: why,
      part_of: partOf,
    };
    this.runs.unshift({
      summary,
      orientation: this.seen,
      start: total.start,
      goal: total.goal,
      steps: total.steps,
      step_ms: total.step_ms,
      reading: this.reading,
      pictures: ['top', 'lower'].flatMap((c) => ['short', 'long'].map((x) => `/api/runs/${id}/pictures/${c}-${x}.jpg`)),
      settings: { ...this.settings.values },
      log: this.log.filter((l) => l.at >= started),
    });
    return summary;
  }

  private async endurance(action: Extract<Action, { kind: 'endurance' }>, abort: AbortController, total: { turns: number }): Promise<void> {
    const progress = this.active!.progress;
    const until = action.minutes === null ? Infinity : Date.now() + (action.minutes * 60_000) / this.mockState.speed;
    for (let round = 1; round <= (action.rounds ?? Infinity) && Date.now() < until; round++) {
      progress.round = round;
      for (const part of [{ kind: 'scramble', cube: null }, { kind: 'solve' }] as const) {
        const own = { turns: 0, steps: [], step_ms: [], start: null, goal: null };
        const started = Date.now();
        await this.once(part, abort, own);
        total.turns += own.turns;
        this.record(part, 'done', null, progress, own, started, progress.id, this.nextId++);
      }
      progress.stage = 'rest';
      this.emit({ event: 'run', data: { ...progress } });
      await this.pause(Number(this.settings.values['endurance.rest_s']) * 1000, abort);
    }
  }

  private async repeat(
    action: Extract<Action, { kind: 'repeat' }>, abort: AbortController, total: Parameters<Machine['once']>[2],
  ): Promise<void> {
    const progress = this.active!.progress;
    const own = { turns: 0, steps: [], step_ms: [], start: null, goal: null };
    const started = Date.now();
    progress.preparing = true;
    await this.once({ kind: 'set_scramble', text: action.scramble }, abort, own);
    this.record({ kind: 'set_scramble', text: action.scramble }, 'done', null, progress, own, started, progress.id, this.nextId++);
    progress.preparing = false;
    await this.once(action, abort, total);
  }

  /** Follows the first smart cube, until half a minute without a turn. */
  private async follow(abort: AbortController, total: { turns: number }): Promise<void> {
    const progress = this.active!.progress;
    await this.pause(250, abort);
    const inHand = () => toMachine(this.smartCubes.connected[0]?.cube ?? SOLVED, this.scheme);
    this.toFollow = [];
    this.mockState = { ...this.mockState, cube: inHand() };
    this.setCube(inHand());
    progress.stage = 'turn';
    const tell = (cube: string, moving: number) => {
      progress.puppet = { cube: toUsual(cube, this.scheme), behind: this.toFollow.length + moving };
      this.emit({ event: 'run', data: { ...progress } });
    };
    tell(this.cube!, 0);
    this.update();
    for (let idle = 0; idle < 30_000; idle += 20) {
      await this.pause(20, abort);
      const turn = this.toFollow.shift();
      if (!turn) {
        if (progress.puppet!.behind !== 0) tell(this.cube!, 0);
        continue;
      }
      idle = 0;
      const mine = { ...turn, face: FACES.find((f) => this.scheme[f] === turn.face)! };
      tell(applyTurns(this.cube!, [mine]), 1);
      await this.pause(600, abort);
      this.turnTrue([mine]);
      this.cube = this.mockState.cube;
      total.turns = ++progress.steps_done;
      this.emit({ event: 'step_done', data: { run: progress.id, step: progress.steps_done, cube: this.cube! } });
    }
  }

  private async once(
    action: Action, abort: AbortController,
    total: { turns: number; steps: string[][]; step_ms: number[]; start: string | null; goal: string | null },
  ): Promise<void> {
    const p = this.active!.progress;
    const stage = (s: RunProgress['stage']) => {
      p.stage = s;
      this.emit({ event: 'run', data: { ...p, times: { ...p.times } } });
      this.update();
    };
    const real = () => performance.now() * this.mockState.speed;
    const begin = real();
    p.times = { read_ms: null, plan_ms: null, turn_ms: null, check_ms: null, total_ms: null, clock: null };
    let goal: string | null = null;
    for (let attempt = 1; ; attempt++) {
      p.attempt = attempt;
      p.steps_done = 0;
      p.plan = null;
      stage('read');
      let t = real();
      await this.pause(230 + Math.random() * 40, abort);
      this.takeReading();
      p.times.read_ms = Math.round(real() - t);
      const known = this.reading!.cube;
      if (known === null) throw new RunEnd('failed', this.reading!.problem!);

      stage('plan');
      goal ??= this.goal(action, known);
      total.start ??= toUsual(known, this.scheme);
      total.goal = goal;
      // After a wrong result, literal turns can't be repeated. The goal is what counts then.
      const plan = attempt === 1 ? this.plan(action, known, goal) : { ...this.plan({ kind: 'set_state', cube: goal! }, known, goal), action };
      const planning = Math.round(70 + Math.random() * 30);
      await this.pause(planning, abort);
      p.plan = plan;
      p.times.plan_ms = planning;

      if (action.kind === 'repeat' && attempt === 1) {
        for (const left of [3, 2, 1]) {
          p.countdown = left;
          stage('countdown');
          await this.pause(1000, abort);
        }
        p.countdown = null;
      }
      stage('turn');
      t = real();
      for (const [i, step] of plan.steps.entries()) {
        const turns = notation(step.join(' '));
        const { timing } = plan;
        await this.pause(timing ? timing.total_ms / plan.steps.length : this.stepMs(turns, attempt > 1 ? 2 : 1), abort);
        this.turnTrue(turns);
        this.cube = applyTurns(this.cube!, turns);
        p.steps_done = i + 1;
        total.turns += turns.length;
        total.steps.push(step);
        total.step_ms.push(Math.round(real() - t));
        this.emit({ event: 'step_done', data: { run: p.id, step: i + 1, cube: this.cube } });
      }
      p.times.turn_ms = Math.round(real() - t);
      p.times.total_ms = Math.round(real() - begin);
      if (plan.timing) p.times.clock = { ms: plan.timing.total_ms, wanted_ms: plan.timing.wanted_ms, limited: plan.timing.limited };

      stage('check');
      t = real();
      await this.pause(260, abort);
      this.takeReading();
      p.times.check_ms = Math.round(real() - t);
      if (goal !== null && this.mockState.cube === toMachine(goal, this.scheme)) return;
      if (attempt > Number(this.settings.values['run.retries'])) {
        throw new RunEnd('wrong', problem('wrong_result', `The cube still wasn't right after ${attempt} tries.`, 'Check that every tip grips its cap, then try a slower profile.'));
      }
      this.say('warn', 'machine', 'The cube is not at its goal. Trying again at half speed');
    }
  }

  private turnTrue(turns: Turn[]): void {
    for (const t of turns) {
      const stalled = this.mockState.faults.some((f) => f.kind === 'stall_motor' && f.face === t.face);
      if (!stalled && this.mockState.cube !== null) this.mockState = { ...this.mockState, cube: applyTurn(this.mockState.cube, t) };
    }
    this.emit({ event: 'mock', data: this.mockState });
  }

  // ---- Reading -------------------------------------------------------------------------------

  private takeReading(): void {
    const cube = this.mockState.cube;
    if (cube === null) return;
    this.photo = { cube, held: this.held };
    const dim = this.has('dim_lights');
    const wrong = new Set(this.mockState.faults.flatMap((f) => (f.kind === 'misread_sticker' ? [f.index] : [])));
    const misread = (f: Face): Face => (f === 'R' ? 'L' : f === 'L' ? 'R' : FACES[(FACES.indexOf(f) + 1) % 6]!);
    const stickers = [...cube].map((letter, i) => {
      const real = this.trueScheme[letter as Face];
      const color = wrong.has(i) ? misread(real) : real;
      const base = STICKER_RGB[color];
      const rgb = base.map((v) => Math.min(1, Math.max(0, v / 255 + (Math.random() - 0.5) * 0.06))) as [number, number, number];
      const distances = FACES.map((f) => {
        const other = STICKER_RGB[f];
        return Number((Math.hypot(...rgb.map((v, c) => v - other[c]! / 255)) / 1.73).toFixed(3));
      }) as [number, number, number, number, number, number];
      const [best, second] = [...distances].sort((a, b) => a - b) as [number, number];
      const sure = Math.min(0.99, 0.55 + (second - best) * 1.6);
      return {
        color: dim && i % 7 === 0 ? null : color,
        rgb,
        distances,
        confidence: Number((dim ? sure * 0.4 : wrong.has(i) ? 0.41 : sure).toFixed(2)),
        hidden: HIDDEN.includes(i),
        corrected: false,
        camera: cameraOf(faceOf(i)),
        outline: outline(i),
      };
    });
    this.fileReading({ id: (this.reading?.id ?? 0) + 1, at: Date.now(), stickers, cube: null, problem: null });
  }

  private fileReading(reading: Reading): void {
    const side = Object.fromEntries(FACES.map((f) => [this.scheme[f], f])) as Record<Face, Face>;
    const letters = reading.stickers.map((s) => (s.color ? side[s.color] : '?')).join('');
    const least = Number(this.settings.values['vision.min_confidence']);
    const unsure = reading.stickers.some((s) => !s.corrected && s.confidence < least);
    const impossible = letters.includes('?') ? null : checkCube(letters);
    const ok = !letters.includes('?') && impossible === null && !(unsure && this.has('dim_lights'));
    this.reading = {
      ...reading,
      cube: ok ? letters : null,
      problem: ok ? null
        : this.has('dim_lights') ? problem('too_dark', 'The pictures are too dark to read the cube.', 'Check that the lights come on.')
        : problem('unsure', `The stickers don't make a possible cube. ${impossible?.message ?? ''}`.trim(), 'Correct the marked stickers on the Cameras page.'),
    };
    this.emit({ event: 'reading', data: this.reading });
    if (this.reading.cube !== null) this.setCube(this.reading.cube);
  }

  private setCube(cube: string | null): void {
    if (this.cube === cube) return;
    this.cube = cube;
    this.emit({ event: 'cube', data: cube });
  }

  read(): void {
    if (this.active) throw new Refusal(409, 'running', 'A run is already going.', 'Wait for it, or press Stop.');
    for (const camera of ['top', 'lower'] as const) {
      if (!this.cameraUp(camera)) throw new Refusal(409, 'camera_down', `The ${camera} camera isn't answering.`, 'Check its cable.');
    }
    if (this.mockState.cube === null) throw new Refusal(409, 'empty', "There's no cube in the machine.", 'Put one in first.');
    this.takeReading();
  }

  correct(list: StickerCorrection[]): void {
    const reading = this.reading;
    if (!reading) throw new Refusal(409, 'no_reading', 'Nothing has been read yet.', 'Press Read now first.');
    for (const c of list) if (!isFace(c.color) || !reading.stickers[c.index]) throw new Refusal(422, 'bad_correction', "That sticker doesn't exist.");
    const stickers = reading.stickers.map((s, i) => {
      const fix = list.find((c) => c.index === i);
      return fix ? { ...s, color: fix.color, corrected: true, confidence: 1 } : s;
    });
    if (stickers.some((s) => s.corrected)) {
      this.mockState = { ...this.mockState, faults: this.mockState.faults.filter((f) => f.kind !== 'misread_sticker') };
      this.mockChanged();
    }
    this.fileReading({ ...reading, stickers });
    if (this.shown === 'failed' && this.reading?.cube) {
      this.shown = null;
      this.update();
    }
  }

  lights(secondsOn: number): void {
    this.lightsUntil = Date.now() + secondsOn * 1000;
    this.later(secondsOn * 1000 + 20, () => this.update());
    this.update();
  }

  // ---- Settings ------------------------------------------------------------------------------

  private saveVersion(changed: string[], at = Date.now()): void {
    this.versions.unshift({ version: this.settings.version, saved_at: at, changed, settings: structuredClone(this.settings) });
  }

  getSchema() {
    return schema(this.settings, this.mockState.tips);
  }

  getSettings(): Settings {
    return this.settings;
  }

  saveSettings(next: Settings): Settings {
    if (this.active) throw new Refusal(409, 'running', "Settings can't change during a run.", 'Wait for it, or press Stop.');
    if (next.version !== this.settings.version) {
      throw new Refusal(409, 'outdated', 'Someone else saved settings in the meantime.', 'Discard your changes, look at theirs, and try again.');
    }
    for (const d of SCHEMA) {
      const v = next.values[d.key];
      if (d.kind.type === 'number' && v !== undefined && (typeof v !== 'number' || v < d.kind.min || v > d.kind.max)) {
        throw new Refusal(422, 'out_of_range', `${d.label} must be from ${d.kind.min} to ${d.kind.max}.`);
      }
    }
    const old = this.settings;
    const changed = Object.keys(next.values).filter((k) => next.values[k] !== old.values[k]);
    if (JSON.stringify(next.profiles) !== JSON.stringify(old.profiles)) changed.push('profiles');
    this.settings = { ...next, version: old.version + 1 };
    this.saveVersion(changed);
    this.emit({ event: 'settings', data: this.settings });
    return this.settings;
  }

  restoreSettings(version: number): Settings {
    const old = this.versions.find((v) => v.version === version);
    if (!old) throw new Refusal(404, 'no_version', "That version doesn't exist any more.");
    return this.saveSettings({ ...structuredClone(old.settings), version: this.settings.version });
  }

  /** The real machine sees them in its pictures. Each kind comes back with the profile last used with it. */
  private fitTips(tips: Tips): void {
    const old = this.mockState.tips;
    this.mockState = { ...this.mockState, tips };
    if (tips === old) return;
    this.lastProfile[old] = String(this.settings.values['motion.profile']);
    this.update();
    const values = { ...this.settings.values, 'motion.profile': this.lastProfile[tips] };
    this.settings = { ...this.settings, version: this.settings.version + 1, values };
    this.saveVersion(['motion.profile']);
    this.emit({ event: 'settings', data: this.settings });
    this.emit({ event: 'calibration', data: this.calibration() });
  }

  // ---- Calibration ---------------------------------------------------------------------------

  private get slack() {
    return SLACK[this.mockState.tips]!;
  }

  calibration(): State['calibration'] {
    const done = (step: CalibrationStep) => this.steps.find((s) => s.step === step)!.done_at !== null;
    return {
      steps: this.steps.map((s) => {
        let blocked: Problem | null = null;
        if (this.active) blocked = problem('running', 'A run is going.', 'Wait for it, or press Stop.');
        else if (s.step === 'speed' && !(done('cutoffs') && done('directions') && done('square'))) {
          blocked = problem('needs_steps', 'Steps 1 to 3 come first.', null);
        }
        return { ...s, blocked };
      }),
      active: this.session,
      slack: this.slack,
    };
  }

  private showSession(session: CalibrationSession | null): void {
    this.session = session;
    this.emit({ event: 'calibration', data: this.calibration() });
    this.update();
  }

  private finish(step: CalibrationStep, result: string, done = true): void {
    this.steps = this.steps.map((s) => (s.step === step ? { ...s, done_at: done ? Date.now() : s.done_at, result } : s));
    this.showSession(null);
  }

  startCalibration(step: CalibrationStep): void {
    const blocked = this.calibration().steps.find((s) => s.step === step)?.blocked;
    if (blocked) throw new Refusal(409, blocked.code, blocked.message, blocked.fix);
    this.sessionData = 0;
    const base: CalibrationSession = { step, prompt: '', choices: [], progress: 0, corners: null, checks: [] };
    switch (step) {
      case 'cutoffs':
        this.showSession({ ...base, prompt: CUTOFFS[0]!.prompt, checks: CUTOFFS.map((c) => ({ label: c.label, passed: null })) });
        this.watchCutoffs();
        break;
      case 'directions':
        this.showSession({ ...base, prompt: `The ${MOTORS[0]} motor is turning slowly. Which way does it go, seen from outside the cube?`, choices: SENSES });
        break;
      case 'square':
        this.showSession({ ...base, prompt: 'Finding square for each motor. Keep the lid closed.', checks: MOTORS.map((m) => ({ label: m, passed: null })) });
        this.advance('square', 6, (n) => `Checking the ${MOTORS[n] ?? 'last'} motor. Keep the lid closed.`, () => this.finish('square', 'All six square'));
        break;
      case 'cameras':
        this.showSession({
          ...base,
          prompt: 'Drag the corners onto the edges of each face. Then save.',
          choices: [{ value: 'focus', label: 'Focus again' }, { value: 'save', label: 'Save corners' }],
          corners: FACES.map((f) => faceCorners(f).map(([x, y], i) => [x + 0.012 * (i % 2 ? 1 : -1), y + 0.014]) as [[number, number], [number, number], [number, number], [number, number]]),
          checks: [{ label: 'Top camera sharp', passed: true }, { label: 'Lower camera sharp', passed: true }],
        });
        break;
      case 'colors':
        this.showSession({ ...base, prompt: 'Put a solved cube in, white up and green in front. Close the lever and the lid.', choices: [{ value: 'ready', label: "It's in" }] });
        break;
      case 'speed':
        this.showSession({ ...base, prompt: 'Raising the speed. Each face turns there and back.' });
        this.advance('speed', 5, (n) => `Turning at ${600 + n * 400} °/s.`, () => {
          this.showSession({ ...this.session!, progress: 1, prompt: 'All square up to 2200 °/s, and a miss at 2600. A profile at 1900 °/s leaves a margin.', choices: [{ value: 'save', label: 'Save as “Measured”' }, { value: 'skip', label: "Don't save" }] });
        }, (n) => ({ label: `${600 + n * 400} °/s`, passed: n < 5 }));
        break;
    }
  }

  private advance(step: CalibrationStep, count: number, prompt: (n: number) => string, done: () => void, check?: (n: number) => { label: string; passed: boolean }): void {
    const next = (n: number) => {
      this.later(700 / this.mockState.speed, () => {
        if (this.session?.step !== step) return;
        const checks = check ? [...this.session.checks, check(n)] : this.session.checks.map((c, i) => (i === n ? { ...c, passed: true } : c));
        this.showSession({ ...this.session, checks, progress: (n + 1) / count, prompt: prompt(n + 1) });
        if (n + 1 < count) next(n + 1);
        else this.later(500 / this.mockState.speed, () => this.session?.step === step && done());
      });
    };
    next(0);
  }

  private watchCutoffs(): void {
    const s = this.session;
    if (s?.step !== 'cutoffs') return;
    const at = this.sessionData;
    const now = CUTOFFS[at];
    if (!now || !now.seen({ loop: this.loop, mv: this.motorMv })) return;
    this.sessionData++;
    const checks = s.checks.map((c, i) => (i === at ? { ...c, passed: true } : c));
    if (this.sessionData === CUTOFFS.length) this.finish('cutoffs', 'All three seen');
    else this.showSession({ ...s, checks, progress: this.sessionData / CUTOFFS.length, prompt: CUTOFFS[this.sessionData]!.prompt });
  }

  answerCalibration(step: CalibrationStep, input: CalibrationInput): void {
    const s = this.session;
    if (s?.step !== step) throw new Refusal(409, 'not_open', "That step isn't open any more.", 'Start it again.');
    if (input.kind === 'cancel') return this.finish(step, 'Canceled', false);
    if (input.kind === 'corners') return this.showSession({ ...s, corners: input.corners });
    if (step === 'directions') {
      const checks = [...s.checks, { label: `${MOTORS[this.sessionData]}: ${input.value === 'clockwise' ? 'right way' : 'flipped'}`, passed: true }];
      const n = ++this.sessionData;
      if (n === 6) return this.finish('directions', checks.some((c) => c.label.endsWith('flipped')) ? 'Some motors flipped' : 'No motor flipped');
      return this.showSession({ ...s, checks, progress: n / 6, prompt: `The ${MOTORS[n]} motor is turning slowly. Which way does it go, seen from outside the cube?` });
    }
    if (step === 'cameras') {
      if (input.value === 'save') return this.finish('cameras', 'Sharp, corners saved');
      return this.showSession({ ...s, prompt: 'Focused again. Drag the corners onto the edges of each face. Then save.' });
    }
    if (step === 'colors') {
      if (this.mockState.cube !== SOLVED || !this.loop) return this.showSession({ ...s, prompt: "That isn't a solved cube, or the lid is open. Put a solved cube in and close everything." });
      return this.finish('colors', 'Six colors stored');
    }
    if (step === 'speed') {
      if (input.value === 'save') {
        const profiles = [...this.settings.profiles.filter((p) => p.name !== 'Measured'), { name: 'Measured', builtin: false, speed: 1900, accel: 40_000, settle_ms: 20, overshoot_deg: 0, return_deg: 0 }];
        this.saveSettings({ ...this.settings, profiles });
      }
      this.finish('speed', input.value === 'save' ? 'Saved as “Measured”, 1900 °/s' : 'Suggested 1900 °/s');
    }
  }

  // ---- What hands do ---------------------------------------------------------------------------

  mock(action: MockAction): void {
    const m = this.mockState;
    const wasPowered = this.motorMv > 0;
    const wasLoop = this.loop;
    switch (action.kind) {
      case 'lid':
        this.mockState = { ...m, lid_closed: action.closed };
        break;
      case 'lever':
        this.mockState = { ...m, lever_closed: action.closed };
        break;
      case 'heat':
        this.mockState = { ...m, heat_tripped: action.tripped };
        break;
      case 'power':
        this.mockState = { ...m, power_on: action.on, pi_on: action.on };
        break;
      case 'restart_pi':
        break;
      case 'shut_down_pi':
        this.mockState = { ...m, pi_on: false };
        break;
      case 'carry':
        this.mockState = { ...m, away: action.away };
        this.wifi.carry(action.away);
        break;
      case 'start_trouble':
        this.mockState = { ...m, start_trouble: action.trouble };
        break;
      case 'start':
        return this.press(action.pressed);
      case 'take_cube':
        this.reach();
        this.mockState = { ...this.mockState, cube: null };
        this.forgetCube();
        break;
      case 'put_cube':
        this.reach();
        this.hold(pick(WAYS.filter((w) => (action.up ?? w.up) === w.up && (action.front ?? w.front) === w.front)));
        this.mockState = { ...this.mockState, cube: action.scrambled ? randomCube() : SOLVED };
        this.forgetCube();
        break;
      case 'fit_tips':
        this.reach();
        if (m.cube !== null) throw new Refusal(409, 'cube_inside', 'The cube is in the way of the tips.', 'Take it out first.');
        this.fitTips(action.tips);
        break;
      case 'tip_filament':
        this.reach();
        this.mockState = { ...m, filament: action.filament };
        break;
      case 'turn_by_hand':
        this.reach();
        this.validate({ kind: 'turns', text: action.text });
        if (m.cube === null) throw new Refusal(409, 'empty', "There's no cube to turn.", 'Put one in first.');
        this.mockState = { ...m, cube: applyTurns(m.cube, notation(action.text)) };
        this.forgetCube();
        break;
      case 'fault':
        this.setFault(action.fault, action.on);
        break;
      case 'mat':
        return this.useMat(action.action);
      case 'speed':
        this.mockState = { ...m, speed: action.factor };
        break;
      case 'scenario':
        return this.scenario(action.id);
      case 'demo':
        return this.demo();
      case 'smart_cube':
        if (action.act.kind === 'turn') this.smartTurns(notation(action.act.text));
        return;
    }
    if (wasLoop && !this.loop) {
      if (this.active) this.stop('loop_opened');
      this.stopped = null;
      this.shown = null;
    } else if (this.loop && wasPowered && this.motorMv === 0) {
      this.stop('power_lost');
    }
    this.mockChanged();
  }

  // The speed mat. It tells the page every tenth of a second, as the real program does.
  private mats: Mat[] = [];
  private realMats: Mat[] = [];

  /** What the mats in the machine's own jacks show. */
  setRealMats(mats: Mat[]): void {
    this.realMats = mats;
    this.tellMats();
  }

  private matSince = 0;

  private useMat(action: MockMatAction): void {
    const mat = this.mockState.mat;
    const set = (more: Partial<MockMat>) => (this.mockState = { ...this.mockState, mat: { ...mat, ...more } });
    switch (action.kind) {
      case 'plug':
        set({ plugged: action.plugged });
        break;
      case 'reset':
        set({ ms: 0, running: false, ready: false });
        break;
      case 'swap':
        set({ kind: action.to, thousandths: action.thousandths, ms: 0, running: false, ready: false });
        break;
      case 'noise':
        set({ noisy: action.on });
        break;
      case 'touch': {
        const { hands } = action;
        const both = hands.every(Boolean);
        if (mat.running) {
          set(both ? { hands, running: false, ms: this.matMs() } : { hands });
        } else if (mat.ready && !both) {
          this.matSince = Date.now();
          set({ hands, ready: false, running: true });
          this.matTicks();
        } else {
          set({ hands });
          if (both && mat.ms === 0) this.later(550, () => this.matReady());
        }
      }
    }
    this.matChanged();
  }

  private matMs(): number {
    const { running, thousandths, ms } = this.mockState.mat;
    const now = running ? Date.now() - this.matSince : ms;
    return thousandths ? now : Math.floor(now / 10) * 10;
  }

  private matReady(): void {
    const mat = this.mockState.mat;
    if (!mat.hands.every(Boolean) || mat.running || mat.ms > 0) return;
    this.mockState = { ...this.mockState, mat: { ...mat, ready: true } };
    this.matChanged();
  }

  private matTicks(): void {
    this.later(100, () => {
      if (!this.mockState.mat.running) return;
      this.tellMats();
      this.matTicks();
    });
  }

  private matChanged(): void {
    this.emit({ event: 'mock', data: this.mockState });
    this.tellMats();
  }

  private tellMats(): void {
    const mat = this.mockState.mat;
    const ms = this.matMs();
    const waiting = mat.kind !== 'full' ? 'reset' : mat.ready ? 'ready' : mat.hands.some(Boolean) ? 'hands' : 'reset';
    const phase = ms === 0 ? waiting : mat.running ? 'running' : 'stopped';
    const mock: Mat[] = mat.plugged ? [{ jack: 3, phase, ms, thousandths: mat.thousandths }] : [];
    this.mats = [...this.realMats, ...mock];
    this.emit({ event: 'mats', data: this.mats });
  }

  setSmartCubes(change: Partial<SmartCubes>): void {
    this.smartCubes = { ...this.smartCubes, ...change };
    this.emit({ event: 'smart_cubes', data: this.smartCubes });
  }

  setDuel(duel: Duel | null): void {
    this.duel = duel;
    this.emit({ event: 'duel', data: duel });
  }

  setSmartClocks(clocks: SmartClock[]): void {
    this.smartClocks = clocks;
    this.emit({ event: 'smart_clocks', data: clocks });
  }

  /** The hand turns the first connected smart cube. */
  smartTurns(turns: readonly Turn[]): void {
    for (const turn of turns) {
      const [first, ...rest] = this.smartCubes.connected;
      if (!first) return;
      const cube = applyTurns(first.cube, [turn]);
      this.toFollow.push(turn);
      this.smartCubes = { ...this.smartCubes, connected: [{ ...first, cube }, ...rest] };
      this.emit({ event: 'smart_turn', data: { id: first.id, turn: writeTurn(turn), cube } });
    }
  }

  smartHeld(way: [number, number, number, number]): void {
    const first = this.smartCubes.connected[0];
    if (first) this.emit({ event: 'smart_held', data: { id: first.id, way } });
  }

  smartOrder(id: string, order: string): void {
    const { connected, known, nearby } = this.smartCubes;
    const cube = [...connected, ...known, ...nearby].find((c) => c.id === id);
    if (!cube) throw new Refusal(404, 'not_found', 'There is no such smart cube.', 'Reload the page.');
    const others = { connected: connected.filter((c) => c.id !== id), known: known.filter((c) => c.id !== id), nearby: nearby.filter((c) => c.id !== id) };
    if (order === 'forget') this.setSmartCubes(others);
    else if (order === 'solved') this.setSmartCubes({ connected: connected.map((c) => (c.id === id ? { ...c, cube: SOLVED } : c)) });
    else {
      const taken = { ...cube, cube: SOLVED, battery: 80, held: null, in_machine: false };
      this.setSmartCubes({ ...others, connected: [taken, ...others.connected] });
    }
  }

  /** Hands get to the cube only with everything open. */
  private reach(): void {
    if (this.mockState.lid_closed) throw new Refusal(409, 'lid_closed', 'The lid is closed.', 'Open it to reach the cube.');
    if (this.mockState.lever_closed) throw new Refusal(409, 'lever_closed', 'The lever holds the cube.', 'Pull it out first.');
  }

  private open(): void {
    if (this.active) this.stop('loop_opened');
    this.stopped = null;
    this.shown = null;
    this.mockState = { ...this.mockState, lid_closed: false, lever_closed: false };
  }

  private forgetCube(): void {
    this.reading = null;
    this.setSeen(null);
    this.setCube(null);
    this.emit({ event: 'state', data: this.state() });
    this.lookAtCaps();
  }

  private setSeen(seen: Orientation | null): void {
    if (JSON.stringify(seen) === JSON.stringify(this.seen)) return;
    this.seen = seen;
    this.reading = null;
    this.emit({ event: 'orientation', data: seen });
  }

  /** The cameras see how the cube sits once everything is closed. */
  private lookAtCaps(): void {
    if (this.loop && this.mockState.cube !== null) this.setSeen(this.held);
  }

  private setFault(fault: MockFault, on: boolean): void {
    const others = this.mockState.faults.filter((f) => JSON.stringify(f) !== JSON.stringify(fault));
    this.mockState = { ...this.mockState, faults: on ? [...others, fault] : others };
    this.say(on ? 'warn' : 'info', 'mock', `${fault.kind} ${on ? 'on' : 'off'}`);
    if (on && fault.kind === 'driver_fault') this.stop('driver_fault');
    if (on && fault.kind === 'link_frozen' && this.active) this.stop('link_lost');
    if (!on && this.shown === 'failed') this.shown = null;
  }

  private demo(then?: { after: number; action: MockAction }): void {
    this.active?.abort.abort(new RunEnd('stopped', STOPS.requested));
    this.session = null;
    this.mockState = {
      ...this.mockState, lid_closed: true, lever_closed: true, heat_tripped: false, power_on: true, pi_on: true,
      cube: randomCube(), faults: [],
    };
    this.hold(pick(WAYS));
    this.stopped = null;
    this.shown = null;
    this.forgetCube();
    this.mockChanged();
    this.later(300, () => {
      this.press(true);
      this.later(120, () => this.press(false));
      if (then) this.later(then.after / this.mockState.speed, () => this.mock(then.action));
    });
  }

  private scenario(id: string): void {
    if (!SCENARIOS.some((s) => s.id === id)) throw new Refusal(404, 'no_scenario', "That scenario doesn't exist.");
    this.mockState = { ...this.mockState, scenario: id };
    switch (id) {
      case 'first_power_up':
        this.open();
        this.mockState = { ...this.mockState, cube: null, faults: [] };
        this.steps = this.steps.map((s) => ({ ...s, done_at: null, result: null }));
        this.forgetCube();
        this.mockChanged();
        break;
      case 'interrupted':
        this.demo({ after: 2600, action: { kind: 'lid', closed: false } });
        break;
      case 'motor_fuse':
        this.demo({ after: 2600, action: { kind: 'fault', fault: { kind: 'motor_fuse' }, on: true } });
        break;
      case 'misread':
        this.demo();
        this.setFault({ kind: 'misread_sticker', index: 2 }, true);
        this.mockChanged();
        break;
    }
    this.later(6000 / this.mockState.speed, () => {
      this.mockState = { ...this.mockState, scenario: null };
      this.mockChanged();
    });
  }

  // ---- Past runs -------------------------------------------------------------------------------

  private seedHistory(count: number): void {
    const hour = 3_600_000;
    for (let n = 0; n < count; n++) {
      const id = this.nextId++;
      const bad = n % 11 === 7;
      const action: Action = n % 3 === 1 ? { kind: 'scramble', cube: null } : n === 12 ? { kind: 'pattern', id: 'checkerboard' } : { kind: 'solve' };
      const start = randomCube();
      const goal = action.kind === 'solve' ? SOLVED : action.kind === 'pattern' ? PATTERNS[0]!.cube : randomCube();
      const orientation = n % 4 === 2 ? WAYS[9]! : WAYS[0]!;
      const scheme = schemeOf(orientation);
      const steps = this.group(between(toMachine(start, scheme), toMachine(goal, scheme), 2));
      const profile = PROFILES[n < 12 ? 0 : 1]!;
      let at = 0;
      const step_ms = steps.map((s) => Math.round((at += Math.max(...s.map((t) => turnMs(profile, t.quarters))) * (0.97 + Math.random() * 0.06))));
      const cut = bad ? Math.floor(steps.length / 2) : steps.length;
      const times = { read_ms: 230 + (n % 5) * 9, plan_ms: 78 + (n % 4) * 6, turn_ms: bad ? null : Math.round(at), check_ms: bad ? null : 262, total_ms: bad ? null : Math.round(at) + 340, clock: null };
      this.runs.unshift({
        summary: {
          id,
          started_at: Date.now() - (count - n) * 5 * hour,
          action,
          outcome: bad ? (n % 2 ? 'stopped' : 'wrong') : 'done',
          turns: cut,
          times,
          profile: profile.name,
          problem: bad ? (n % 2 ? STOPS.loop_opened : problem('wrong_result', "The cube still wasn't right after 3 tries.", 'Check that every tip grips its cap, then try a slower profile.')) : null,
          part_of: null,
        },
        orientation,
        start,
        goal,
        steps: steps.slice(0, cut).map((s) => s.map(writeTurn)),
        step_ms: step_ms.slice(0, cut),
        reading: null,
        pictures: ['top', 'lower'].flatMap((c) => ['short', 'long'].map((x) => `/api/runs/${id}/pictures/${c}-${x}.jpg`)),
        settings: { ...this.settings.values, 'motion.profile': profile.name },
        log: [
          { at: Date.now() - (count - n) * 5 * hour, level: 'info', source: 'machine', text: `Run ${id} started: ${action.kind}` },
          { at: Date.now() - (count - n) * 5 * hour + 5200, level: bad ? 'error' : 'info', source: 'machine', text: bad ? 'Run ended early' : 'Run finished' },
        ],
      });
    }
  }
}

const MOTORS = ['Right', 'Back', 'Left', 'Front', 'Up', 'Down'];
const SENSES = [{ value: 'clockwise', label: 'Clockwise' }, { value: 'counterclockwise', label: 'Counterclockwise' }];

const CUTOFFS: { label: string; prompt: string; seen: (now: { loop: boolean; mv: number }) => boolean }[] = [
  { label: 'Everything closed', prompt: 'Take the cube out. Then close the lever and the lid.', seen: (n) => n.loop && n.mv > 22_000 },
  { label: 'Lid opens the loop', prompt: 'Open the lid.', seen: (n) => !n.loop },
  { label: 'Lid closes it', prompt: 'Close the lid.', seen: (n) => n.loop },
  { label: 'Lever opens the loop', prompt: 'Pull the lever out.', seen: (n) => !n.loop },
  { label: 'Lever closes it', prompt: 'Push the lever back in.', seen: (n) => n.loop },
  { label: 'Heat plug opens the loop', prompt: 'Unplug the heat switch.', seen: (n) => !n.loop },
  { label: 'Heat plug closes it', prompt: 'Plug the heat switch back in.', seen: (n) => n.loop },
];
