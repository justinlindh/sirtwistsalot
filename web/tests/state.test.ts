import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Event } from '../src/lib/api/Event';
import type { State } from '../src/lib/api/State';
import { Machine } from '../dev/machine';
import { applyTurns, SOLVED } from '../src/lib/cube/cube';
import { feed } from '../src/lib/cube3d/feed';
import { TurnPlayer } from '../src/lib/cube3d/player';
import { Connection, type Link, type Socket } from '../src/lib/state/connection';
import { describe as status, seconds, verdict, whyNot } from '../src/lib/state/describe';
import { changes, freeName, invalid, rebase, toConfirm, unusable } from '../src/lib/state/draft';
import { Latest } from '../src/lib/state/latest';
import { Once } from '../src/lib/state/once';
import { reduce } from '../src/lib/state/reduce';
import { situation } from '../src/lib/state/situation';
import { correction, curve, speedAt, ticks } from '../src/lib/motion';
import { digits, mark, nearly, readTime, result, scaleOf, turnsMade } from '../src/lib/state/times';
import { neighbor } from '../src/lib/ui/net';
import { CORNER, schema, SCHEMA } from '../dev/schema';

const machine = new Machine({ history: 0 });
machine.close();
const fresh = (): State => structuredClone(machine.state());
const running = (state: State, steps: string[][] = [['R'], ['U2']]): State => ({
  ...state,
  run: {
    id: 7, action: { kind: 'solve' }, stage: 'turn', attempt: 1, round: null, steps_done: 0, preparing: false, countdown: null, puppet: null,
    plan: { action: { kind: 'solve' }, start: SOLVED, goal: SOLVED, steps, scramble: null, estimated_ms: null, note: null, timing: null, written: [] },
    times: { read_ms: 240, plan_ms: 80, turn_ms: null, check_ms: null, total_ms: null , clock: null},
  },
});
const ended = (id: number, more = {}): Extract<Event, { event: 'run_ended' }> => ({
  event: 'run_ended',
  data: {
    id, started_at: 0, action: { kind: 'solve' }, outcome: 'done', turns: 20, profile: 'Careful', problem: null, part_of: null,
    times: { read_ms: 1, plan_ms: 1, turn_ms: 1, check_ms: 1, total_ms: 6789 , clock: null}, ...more,
  },
});

describe('events', () => {
  it('are ignored before the first full state', () => {
    expect(reduce(null, { event: 'cube', data: SOLVED })).toBeNull();
    expect(reduce(null, { event: 'state', data: fresh() })).toEqual(fresh());
  });
  it('move a run along and end it', () => {
    let s: State | null = running(fresh());
    s = reduce(s, { event: 'run', data: s.run! })!;
    s = reduce(s, { event: 'step_done', data: { run: 7, step: 1, cube: 'x' } })!;
    expect([s.run?.steps_done, s.cube]).toEqual([1, 'x']);
    s = reduce(s, ended(7))!;
    expect(s.run).toBeNull();
    expect(s.last_run?.id).toBe(7);
  });
  it('follow the smart cube that was turned', () => {
    const one = { model: 'GAN i3', name: 'GANi3', cube: SOLVED, battery: 80, held: null, in_machine: false };
    const cubes = { radio: true, known: [], nearby: [], connected: [{ ...one, id: 'a' }, { ...one, id: 'b' }] };
    let s = reduce(fresh(), { event: 'smart_cubes', data: cubes });
    const before = situation(s);
    s = reduce(s, { event: 'smart_turn', data: { id: 'b', turn: 'R', cube: 'x' } });
    expect(s?.smart_cubes.connected.map((c) => c.cube)).toEqual([SOLVED, 'x']);
    expect(reduce(s, { event: 'smart_held', data: { id: 'a', way: [0, 0, 0, 1] } })).toBe(s);
    // It has nothing to do with the machine, so it takes no message away.
    expect(situation(s)).toBe(before);
  });
  it('drop a reading that belongs to a cube held another way', () => {
    const m = new Machine({ history: 0 });
    m.read();
    const s = m.state();
    m.close();
    expect(s.reading).not.toBeNull();
    const next = reduce(s, { event: 'orientation', data: { up: 'D', front: 'R' } });
    expect([next?.orientation, next?.reading]).toEqual([{ up: 'D', front: 'R' }, null]);
  });
  it('about another run leave the current one alone', () => {
    let s = running(fresh());
    s = reduce(s, { event: 'step_done', data: { run: 6, step: 9, cube: 'x' } })!;
    expect(s.run?.steps_done).toBe(0);
    expect(reduce(s, ended(6))?.run?.id).toBe(7);
  });
});

describe('words', () => {
  it('say why nothing can start, in the right order', () => {
    const s = fresh();
    expect(whyNot(s, 'live')).toBeNull();
    expect(whyNot(null, 'live')?.code).toBe('connecting');
    expect(whyNot(s, 'lost')?.code).toBe('lost');
    const blocked = { ...s, machine: { ...s.machine, blocked: { code: 'lid_open', message: 'The lid is open.', fix: 'Close it.' } } };
    expect(whyNot(blocked, 'live')?.message).toBe('The lid is open.');
    expect(whyNot(running(blocked), 'live')?.code).toBe('running');
  });
  it('never claim a state while the connection is gone', () => {
    expect(status(running(fresh()), 'lost')).toEqual({ label: 'Not connected', ring: null });
    expect(status(running(fresh()), 'live').label).toBe('Turning');
  });
  it('tell a mock machine without power from a Pico that is silent', () => {
    const s = fresh();
    const label = (code: string) => status({ ...s, machine: { ...s.machine, link_up: false, blocked: { code, message: '', fix: null } } }, 'live').label;
    expect(['switched_off', 'shut_down', 'starting', 'link_down'].map(label)).toEqual(['Off', 'Off', 'Starting', 'Pico not answering']);
  });
  it('sum up a run', () => {
    expect(verdict(ended(1).data)).toBe('Solved in 6.79\u00a0s, 20 turns');
    expect(verdict(ended(1, { outcome: 'stopped' }).data)).toBe('Solve: stopped');
    expect(seconds(125_000)).toBe('2 min 5 s');
  });
});

describe('the situation', () => {
  it('changes with what hands do and how the machine stands, not with a run going on', () => {
    const s = fresh();
    const same = situation(s);
    const mock = s.mock!;
    expect(situation({ ...running(s), cube: 'x', mock: { ...mock, cube: SOLVED, faults: [{ kind: 'dim_lights' }] } })).toBe(same);
    expect(situation({ ...s, machine: { ...s.machine, lights_on: true } })).toBe(same);
    const others = [
      { ...s, mock: { ...mock, lid_closed: false } },
      { ...s, mock: { ...mock, tips: 'corner' as const } },
      { ...s, mock: { ...mock, cube: null } },
      { ...s, machine: { ...s.machine, safety: 'open' as const } },
    ];
    for (const o of others) expect(situation(o)).not.toBe(same);
  });
});

describe('the live cube', () => {
  const cube = applyTurns(SOLVED, [{ face: 'R', quarters: 1 }]);
  const step = (after: string): Event => ({ event: 'step_done', data: { run: 7, step: 1, cube: after } });
  const setup = () => {
    const player = new TurnPlayer();
    player.set(SOLVED);
    return { player, state: running({ ...fresh(), cube: SOLVED }) };
  };
  it('animates a turn that explains the new cube', () => {
    const { player, state } = setup();
    feed(player, step(cube), state, 0, false);
    expect(player.moving).toBe(true);
    // The server may repeat the cube afterwards. That must not cut the turn short.
    feed(player, { event: 'cube', data: cube }, state, 1, false);
    expect(player.moving).toBe(true);
    expect(player.latest).toBe(cube);
  });
  it('stays gray while the cube is unknown', () => {
    const player = new TurnPlayer();
    const state = running({ ...fresh(), cube: null });
    expect(feed(player, step(''), state, 0, false)).toBe(false);
    expect(player.latest).toBeNull();
    expect(reduce(state, step(''))?.cube).toBeNull();
    expect(reduce(state, step(''))?.run?.steps_done).toBe(1);
  });
  it('jumps when a turn was missed or nobody is watching', () => {
    const missed = setup();
    const other = applyTurns(SOLVED, [{ face: 'F', quarters: 2 }]);
    feed(missed.player, step(other), missed.state, 0, false);
    expect([missed.player.moving, missed.player.latest]).toEqual([false, other]);
    const hidden = setup();
    feed(hidden.player, step(cube), hidden.state, 0, true);
    expect([hidden.player.moving, hidden.player.latest]).toEqual([false, cube]);
  });
});

describe('sending once', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());
  it('drops a second press until the machine has reacted', async () => {
    const busy: boolean[] = [];
    const once = new Once((b) => busy.push(b));
    const send = vi.fn(() => Promise.resolve());
    const first = once.run(send);
    expect(await once.run(send)).toBe(false);
    await vi.advanceTimersByTimeAsync(100);
    expect(await once.run(send)).toBe(false);
    once.reacted();
    await first;
    expect(send).toHaveBeenCalledTimes(1);
    expect(busy).toEqual([true, false]);
  });
  it('opens again by itself, and after an error', async () => {
    const once = new Once(() => {});
    const quiet = once.run(() => Promise.resolve());
    await vi.advanceTimersByTimeAsync(1600);
    await quiet;
    await expect(once.run(() => Promise.reject(new Error('no')))).rejects.toThrow('no');
    const send = vi.fn(() => Promise.resolve());
    const last = once.run(send);
    expect(send).toHaveBeenCalled();
    once.reacted();
    await last;
  });
});

describe('sending the latest', () => {
  it('skips what was replaced, and always ends with the newest', async () => {
    const sent: number[] = [];
    let open = () => {};
    const latest = new Latest((n: number) => {
      sent.push(n);
      return new Promise<void>((resolve) => (open = resolve));
    });
    const all = latest.push(1);
    await Promise.resolve();
    void latest.push(2);
    void latest.push(3);
    open();
    await vi.waitFor(() => expect(sent).toEqual([1, 3]));
    open();
    await all;
    await latest.settled();
    expect(sent).toEqual([1, 3]);
  });
});

describe('connection', () => {
  class Fake implements Socket {
    onmessage: Socket['onmessage'] = null;
    onclose: Socket['onclose'] = null;
    onerror: Socket['onerror'] = null;
    closed = false;
    close() {
      this.closed = true;
    }
    say(event: Event) {
      this.onmessage?.({ data: JSON.stringify(event) });
    }
  }
  let sockets: Fake[];
  let links: Link[];
  let events: string[];
  let hidden: boolean;
  let alive: boolean;
  let c: Connection;
  const hello = (): Event => ({ event: 'state', data: fresh() });
  beforeEach(() => {
    vi.useFakeTimers();
    [sockets, links, events, hidden, alive] = [[], [], [], false, true];
    c = new Connection(
      {
        open: () => {
          sockets.push(new Fake());
          return sockets.at(-1)!;
        },
        probe: () => (alive ? Promise.resolve() : Promise.reject(new Error('gone'))),
        hidden: () => hidden,
      },
      (e) => events.push(e.event),
      (l) => links.push(l),
    );
    c.start();
  });
  afterEach(() => {
    c.stop();
    vi.useRealTimers();
  });

  it('is live only after the full state, and comes back after a loss', async () => {
    expect(links).toEqual([]);
    sockets[0]!.say(hello());
    expect(links).toEqual(['live']);
    sockets[0]!.onclose!();
    expect(links).toEqual(['live', 'lost']);
    await vi.advanceTimersByTimeAsync(400);
    expect(sockets).toHaveLength(2);
    sockets[1]!.say(hello());
    expect(links).toEqual(['live', 'lost', 'live']);
  });
  it('ignores an old socket that still speaks', async () => {
    sockets[0]!.say(hello());
    const old = sockets[0]!;
    const { onmessage } = old;
    old.onclose!();
    await vi.advanceTimersByTimeAsync(400);
    events.length = 0;
    onmessage!({ data: JSON.stringify(hello()) });
    expect(events).toEqual([]);
    expect(old.closed).toBe(true);
  });
  it('notices a machine that vanished without closing the connection', async () => {
    sockets[0]!.say(hello());
    await vi.advanceTimersByTimeAsync(9000);
    expect(links).toEqual(['live']);
    alive = false;
    await vi.advanceTimersByTimeAsync(4500);
    expect(links).toEqual(['live', 'lost']);
  });
  it('waits while hidden, and asks at once when seen again', async () => {
    sockets[0]!.say(hello());
    hidden = true;
    alive = false;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(links).toEqual(['live']);
    hidden = false;
    c.wake();
    await vi.advanceTimersByTimeAsync(1);
    expect(links).toEqual(['live', 'lost']);
  });
  it('slows down its tries, but not to more than five seconds', async () => {
    for (let n = 0; n < 8; n++) {
      sockets.at(-1)!.onclose!();
      await vi.advanceTimersByTimeAsync(5000);
      expect(sockets).toHaveLength(n + 2);
    }
    expect(links).toEqual(['lost']);
  });
});

describe('unsaved settings', () => {
  const saved = fresh().settings;
  const edited = () => {
    const draft = structuredClone(saved);
    draft.values['motion.pair_opposite'] = true;
    draft.values['solver.budget_ms'] = 200;
    return draft;
  };
  it('are found, checked and confirmed', () => {
    expect(changes(saved, structuredClone(saved))).toEqual([]);
    expect(changes(saved, edited()).sort()).toEqual(['motion.pair_opposite', 'solver.budget_ms']);
    expect(toConfirm(SCHEMA, changes(saved, edited())).map((c) => c.label)).toEqual(['Turn opposite faces together']);
    const budget = SCHEMA.find((d) => d.key === 'solver.budget_ms')!;
    expect([invalid(budget, 80), invalid(budget, null), invalid(budget, 9)]).toEqual([
      null, 'Enter a number.', 'Must be from 10 to 5,000.',
    ]);
  });
  it('stay on top when someone else saves', () => {
    const theirs = structuredClone(saved);
    theirs.version++;
    theirs.values['run.retries'] = 4;
    const merged = rebase(saved, edited(), theirs);
    expect(merged.version).toBe(theirs.version);
    expect([merged.values['run.retries'], merged.values['motion.pair_opposite']]).toEqual([4, true]);
  });
  it('leave out profiles that the fitted tips cannot use, but never the one in use', () => {
    expect(unusable([], saved)).toEqual([]);
    expect(unusable(schema(saved, 'claw'), saved)).toEqual([CORNER]);
    const corner = { ...saved, values: { ...saved.values, 'motion.profile': 'Fast' } };
    expect(unusable(schema(corner, 'corner'), corner)).toEqual(['Careful', 'Full']);
  });
  it('get free profile names', () => {
    const p = saved.profiles[0]!;
    expect(freeName([{ ...p, name: 'Careful' }, { ...p, name: 'Careful 2' }], 'Careful 2')).toBe('Careful 3');
  });
});

describe('drawing helpers', () => {
  it('give the turning times from the spec', () => {
    for (const [speed, accel, s] of [[180, 1000, 0.68], [720, 8000, 0.22], [2400, 60_000, 0.08], [4500, 220_000, 0.04]] as const) {
      expect(Math.abs(curve({ speed, accel }, 90).seconds - s)).toBeLessThan(0.006);
    }
    const c = curve({ speed: 100, accel: 1000 }, 90);
    expect(speedAt(c, 0.05)).toBeCloseTo(50);
    expect(speedAt(c, 0.5)).toBe(100);
  });
  it('add up the three moves of a turn past square', () => {
    const p = { speed: 360, accel: 4000 };
    const time = (degrees: number) => curve(p, degrees).seconds;
    const corner = { overshoot_deg: 8, return_deg: 11.5 };
    const c = curve(p, 90, corner);
    expect(c.seconds).toBeCloseTo(time(98) + time(11.5) + time(3.5));
    // It stands still between them.
    expect(speedAt(c, time(98))).toBeCloseTo(0);
    expect(speedAt(c, time(98) + time(11.5))).toBeCloseTo(0);
    // Coming back as far as it went over ends on square, so nothing is left to do.
    expect(curve(p, 180, { overshoot_deg: 3.5, return_deg: 3.5 }).seconds).toBeCloseTo(time(183.5) + time(3.5));
    // It never comes back by less.
    expect(curve(p, 90, { overshoot_deg: 5, return_deg: 1 })).toEqual(curve(p, 90, { overshoot_deg: 5, return_deg: 5 }));
  });
  it('use the values of the tips only for a profile without its own', () => {
    const slack = { overshoot_deg: 8, return_deg: 11.5 };
    expect(correction({ overshoot_deg: 0, return_deg: 0 }, slack)).toBe(slack);
    const own = { overshoot_deg: 0, return_deg: 2 };
    expect(correction(own, slack)).toBe(own);
  });
  it('choose round marks', () => {
    expect(ticks(720, 3)).toEqual([0, 250, 500, 750]);
    expect(ticks(0.3)).toEqual([0, 0.1, 0.2, 0.3]);
  });
  it('move across the unfolded cube', () => {
    expect(neighbor(7, 'ArrowDown')).toBe(19);
    expect(neighbor(18, 'ArrowLeft')).toBe(38);
    expect(neighbor(0, 'ArrowUp')).toBeNull();
    expect(neighbor(0, 'Enter')).toBeNull();
  });
});

describe('times by hand', () => {
  it('are cut to hundredths, as at competitions', () => {
    expect([0, 9, 9999, 59_999, 62_459, 3_600_000].map(digits)).toEqual(['0.00', '0.00', '9.99', '59.99', '1:02.45', '60:00.00']);
    expect(result({ ms: 18_429, unsure_ms: 0, penalty: 'plus_two' })).toBe('20.42+');
    expect(result({ ms: 18_429, unsure_ms: 0, penalty: 'dnf' })).toBe('DNF');
    expect([20_000, 20_500, 90_000].map(mark)).toEqual(['20', '20.5', '1:30']);
  });
  it('show only the digits that anybody can know', () => {
    expect([0, 9, 10, 400, 1500].map((unsure) => nearly(62_459, unsure))).toEqual(['1:02.45', '1:02.45', '~1:02.4', '~1:02.4', '~1:02']);
    expect(result({ ms: 18_429, unsure_ms: 200, penalty: 'plus_two' })).toBe('~20.4+');
  });
  it('count a half turn once', () => {
    const turns = ['R', 'R', 'R', "U'", "U'", 'U', 'F'].map((turn, i) => ({ turn, ms: i * 100 }));
    expect(turnsMade(turns).map((t) => t.turn)).toEqual(['R2', 'R', 'U2', 'U', 'F']);
    expect(turnsMade(turns)[0]?.ms).toBe(100);
    expect(turnsMade([])).toEqual([]);
  });
  it('can be typed in the ways people write them', () => {
    expect(['20.33', ' 20,3 ', '20', '1:02.45', '1:2.5', '0.98', '60:00', '100'].map(readTime)).toEqual([
      20_330, 20_300, 20_000, 62_450, 62_500, 980, 3_600_000, 100_000,
    ]);
    for (const text of ['', 'R U', '0', '1:62', '60:01', '3601', '-3', '1:2:3', '20.3333', '.']) expect(readTime(text)).toBeNull();
  });
  it('fill the graph, even if one of them is far off', () => {
    const usual = [20_100, 21_500, 19_300, 22_800, 20_900, 21_000, 23_900, 20_200, 21_700, 20_500, 22_100];
    const scale = scaleOf(usual);
    expect(scale).toEqual({ low: 18_000, high: 24_000, marks: [18_000, 20_000, 22_000, 24_000] });
    expect(scaleOf([...usual, 583_000])).toEqual(scale);
  });
  it('fit a graph when there are few or all are alike', () => {
    for (const times of [[20_000], [20_000, 20_000], [20_000, 21_000, 22_000, 180_000], [900, 1100]]) {
      const { low, high, marks } = scaleOf(times);
      expect(high).toBeGreaterThan(low);
      expect(marks.length).toBeLessThan(7);
      expect(times.filter((t) => t >= low && t <= high).length).toBeGreaterThanOrEqual(Math.min(times.length, 3));
    }
  });
  it('spread out over two kinds of solves are all shown', () => {
    const { low, high } = scaleOf([...Array<number>(80).fill(20_000), ...Array<number>(20).fill(60_000)]);
    expect([low <= 20_000, high >= 60_000]).toEqual([true, true]);
  });
});
