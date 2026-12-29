import type { Action } from '../api/Action';
import type { Event } from '../api/Event';
import type { LogLine } from '../api/LogLine';
import type { MockAction } from '../api/MockAction';
import type { Problem } from '../api/Problem';
import type { SettingDef } from '../api/SettingDef';
import type { State } from '../api/State';
import { client, problemOf } from '../client.ts';
import { schemeOf } from '../cube/scheme.ts';
import { Connection, type Link, type Socket } from './connection.ts';
import { describe, whyNot } from './describe.ts';
import { Once } from './once.ts';
import { reduce } from './reduce.ts';
import { situation } from './situation.ts';
import { Standing } from './standing.ts';

const LOG_LINES = 500;

export interface Notice {
  problem: Problem;
  tone: 'wrong' | 'note';
  /** The situation it was true in. `null` if it doesn't depend on that. */
  about: string | null;
  /** What was being loaded, if the user didn't ask for it. */
  loading: string | null;
}

export interface Moving {
  /** The new network, and the one that the machine goes back to if that doesn't work. */
  to: string;
  /** Of the new one, if the person at the page may not know it. */
  password: string | null;
  back: string | null;
  url: string;
}

/** Trying takes 30 s, and so does going back. */
const LONGEST_MOVE_MS = 90_000;

class App {
  state = $state.raw<State | null>(null);
  link = $state<Link>('connecting');
  /** One message for the user. It goes with the next thing they do, or when it's no longer true. */
  notice = $state.raw<Notice | null>(null);
  readonly situation = $derived(situation(this.state));
  sending = $state(false);
  log = $state.raw<LogLine[]>([]);
  /** What can be set. Some limits and choices depend on the settings themselves, so it's asked for after each change. */
  schema = $state.raw<SettingDef[]>([]);
  /** Goes up whenever times or sessions may be different. */
  timesRevision = $state(0);
  /** Times that stay on the display of a mat. */
  readonly standing = new Standing();
  /** The same for the library of famous solves. */
  famousRevision = $state(0);
  /** The same for what was chosen to practice. */
  practiceRevision = $state(0);
  now = $state(performance.now());
  /** The Wi-Fi that the machine was asked to join. Until it's there, or back, the page may lose it. */
  moving = $state.raw<Moving | null>(null);

  private up = $derived(this.state?.orientation?.up);
  private front = $derived(this.state?.orientation?.front);
  live = $derived(this.link === 'live');
  status = $derived(describe(this.state, this.link));
  whyNot = $derived(whyNot(this.state, this.link));
  canStart = $derived(this.whyNot === null && !this.sending);
  /**
   * The colors on the machine's sides. For cubes that are relative to the machine, and only those.
   * It stays the same object until the colors change, since the 3D cube makes new materials then.
   */
  scheme = $derived(schemeOf(this.up && this.front ? { up: this.up, front: this.front } : null));

  private runSince = $state(0);
  /** Time since this page first saw the run, for a running clock. */
  runTime = $derived(this.state?.run ? Math.max(0, this.now - this.runSince) : 0);

  private turnSince = $state(0);
  /** Time since the first turn, for a run with a clock. */
  turnTime = $derived(this.state?.run?.stage === 'turn' ? Math.max(0, this.now - this.turnSince) : 0);

  /** The same at this very moment, for something that has to be on time. */
  sinceFirstTurn = (): number => performance.now() - this.turnSince;

  private readonly listeners = new Set<(event: Event) => void>();
  private readonly once = new Once((busy) => (this.sending = busy));
  private readonly connection = new Connection(
    {
      open: () => new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/ws`) as Socket,
      probe: () => client.state(3000),
      hidden: () => document.hidden,
    },
    (event) => this.receive(event),
    (link) => {
      // Whatever was said before the connection was lost may be over by now.
      if (link === 'live') this.clear();
      this.link = link;
    },
  );

  start(): void {
    this.connection.start();
    const wake = () => {
      if (!document.hidden) this.connection.wake();
    };
    document.addEventListener('visibilitychange', wake);
    window.addEventListener('online', wake);
    window.addEventListener('pageshow', (e) => {
      if (e.persisted) wake();
    });
    setInterval(() => {
      if (document.hidden) return;
      if (this.state?.run) this.now = performance.now();
    }, 100);
  }

  /** Hears every event as it arrives, for things that care about more than the newest state. */
  listen(f: (event: Event) => void): () => void {
    this.listeners.add(f);
    return () => this.listeners.delete(f);
  }

  private receive(event: Event): void {
    const before = this.state;
    this.state = reduce(before, event);
    this.now = performance.now();
    if (this.notice?.about != null && this.notice.about !== this.situation) this.clear();
    if (event.event === 'state' || event.event === 'settings') void this.loadSchema(this.state?.settings.version);
    if (event.event === 'state') this.standing.hear(event.data.mats, this.now, true);
    if (event.event === 'mats') this.standing.hear(event.data, this.now, false);
    if (event.event === 'times_changed') this.standing.timesChanged(this.now);
    if (event.event === 'state' || event.event === 'times_changed') this.timesRevision++;
    if (event.event === 'state' || event.event === 'famous_changed') this.famousRevision++;
    if (event.event === 'state' || event.event === 'practice_changed') this.practiceRevision++;
    if (event.event === 'log') this.log = [...this.log.slice(1 - LOG_LINES), event.data];
    if (this.state?.run && this.state.run.id !== before?.run?.id) this.runSince = this.now;
    if (this.state?.run?.stage === 'turn' && before?.run?.stage !== 'turn') this.turnSince = this.now;
    if (event.event === 'run' || event.event === 'run_ended') this.once.reacted();
    for (const f of this.listeners) f(event);
  }

  private async loadSchema(version: number | undefined): Promise<void> {
    const schema = await client.schema().catch(() => null);
    // A slow answer about older settings must not replace a newer one.
    if (schema && version === this.state?.settings.version) this.schema = schema;
  }

  /** Starts a run. Returns whether the machine took it. */
  async run(action: Action): Promise<boolean> {
    if (!this.canStart) return false;
    let taken = false;
    this.clear();
    await this.once.run(async () => {
      taken = await this.act(() => client.start(action));
      if (!taken) this.once.reacted();
    });
    return taken;
  }

  /** Always sends, even without a WebSocket, since stopping twice does no harm. */
  async stop(): Promise<void> {
    await this.act(() => client.stop());
  }

  /** Takes the message away. Call it for anything the user does. */
  clear(): void {
    this.notice = null;
  }

  private moveEnds: ReturnType<typeof setTimeout> | undefined;

  move(moving: Moving | null): void {
    clearTimeout(this.moveEnds);
    this.moving = moving;
    if (moving) this.moveEnds = setTimeout(() => (this.moving = null), LONGEST_MOVE_MS);
  }

  /** Says something calm that stays until the next action or the next connection. */
  tell(message: string): void {
    this.notice = { problem: { code: 'done', message, fix: null }, tone: 'note', about: null, loading: null };
  }

  /** Sends what the user asked for, and shows the problem if it fails. */
  act(send: () => Promise<unknown>): Promise<boolean> {
    this.clear();
    return this.attempt(send, null);
  }

  /** Loads something that the user didn't ask for, so it leaves other messages alone. */
  async load(what: string, get: () => Promise<unknown>): Promise<boolean> {
    const ok = await this.attempt(get, what);
    if (ok && this.notice?.loading === what) this.clear();
    return ok;
  }

  private async attempt(send: () => Promise<unknown>, loading: string | null): Promise<boolean> {
    try {
      await send();
      return true;
    } catch (e) {
      // What the user did matters more than what the page tried by itself.
      if (loading !== null && this.notice?.loading === null) return false;
      this.notice = { problem: problemOf(e), tone: 'wrong', about: this.situation, loading };
      return false;
    }
  }

  private mockQueue: Promise<unknown> = Promise.resolve();

  /** Sends hand movements one after another, so that a release never overtakes its press. */
  mock(action: MockAction): Promise<boolean> {
    // Letting go of START belongs to the press, so what the press ran into stays.
    const release = action.kind === 'start' && !action.pressed;
    if (!release) this.clear();
    const send = () => client.mock(action);
    const done = this.mockQueue.then(() => (release ? this.attempt(send, null) : this.act(send)));
    this.mockQueue = done;
    return done;
  }
}

export const app = new App();

class Prefs {
  letters = $state(read('letters') === 'on');
  setLetters(on: boolean): void {
    this.letters = on;
    try {
      localStorage.setItem('letters', on ? 'on' : 'off');
    } catch {
      // Private windows may refuse to store. The choice then lasts until the page closes.
    }
  }
}

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

export const prefs = new Prefs();
