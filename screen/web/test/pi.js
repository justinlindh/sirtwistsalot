// A stand-in for the Pi, and a browser that runs the built touchscreen.
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const { chromium } = createRequire(join(root, 'web/package.json'))('@playwright/test');

export const PROTOCOL = 12;
const BUILT = join(root, 'web/public/screen');
export const SHOTS = join(root, 'target/screen/shots');
const TYPES = { '.js': 'text/javascript', '.wasm': 'application/wasm', '.html': 'text/html' };

const SOLVED = [...'URFDLB'].flatMap((face) => Array(9).fill(face));
/** A cube with every color on most sides. */
export const MIXED = [...SOLVED.keys()].map((i) => SOLVED[i % 9 === 4 ? i : (i * 23 + 7) % 54]);

export const PATTERNS = [
  'Checkerboard', 'Six spots', 'Four spots', 'Cube in a cube', 'Cube in a cube in a cube', 'Six crosses',
  'Superflip', 'Stripes', 'Gift box', 'Anaconda', 'Python', 'Tetris',
];
export const SPEEDS = ['First run', 'Careful', 'Normal', 'Fast', 'Größe Zwölf, my own fast one!'];
export const CASES = ['Aa', 'Ab', 'E', 'F', 'Ga', 'Gb', 'Gc', 'Gd', 'H', 'Ja', 'Jb', 'Na', 'Nb', 'Ra', 'Rb', 'T', 'Ua', 'Ub', 'V', 'Y', 'Z'];
export const SESSIONS = ['New cube', 'One-handed'];
export const READY = {
  mode: 'Ready', ring: 'blue', title: 'Ready', detail: 'Tap Start on the machine, or choose here.',
  cube: MIXED, steps_done: 0, steps: 0, time_ms: null, counting: false, tips: 'claw',
  best_ms: null, mock: false, starting: false,
  clock: null, word: '', aside: '', can_skip: false,
};

export const HEALTH = {
  temperature_c: 52, low_power: false, controller: 'Answers', motor_mv: 24_060, loop_closed: true, top_camera: true,
  lower_camera: true, runs: 128, turns: 2345, free_mb: 45_800, version: '0.1.0',
};

const row = (more) => ({ id: 0, name: '', note: '', ms: null, near: 'Exact', picture: null, mark: 'Plain', tag: null, plays: false, ...more });
export const named = (names) => names.map((name) => row({ name }));
/** Nine stickers, by the numbers of their colors. */
const picture = (stickers) => stickers.reduceRight((all, color) => all * 8 + color, 0);
const ROWS = 4;
const solved = ([ms, name, note, tag = null, mark = 'Plain']) => row({ ms, name, note, tag, mark, plays: ms < 5000 });
export const SOLVES = [
  [4110, 'Nightshift Nelly', '2026', null, 'New'], [4460, 'Pip Squeakley', '2025', { FirstUnder: 5 }], [5020, 'Archibald Wigglesworth-Spoon', '2024'],
  [6540, 'Tymon Kolasiński-Nguyễn', '2021', 'OneHanded'], [7880, 'Captain Fumblethumbs', '2019', 'Average'], [9860, 'Dizzy Pretzel', '2012', { FirstUnder: 10 }],
].map(solved);
export const SOLVE = {
  number: 7, who: 'Nightshift Nelly', place: 'Fogbottom Winter Games, 2026', ms: 4110, turns: 38, by: 'Slow-Mo Sven',
  sign: 'World record', has_scramble: true, cube: MIXED, takes_ms: null,
};
export const NOTICE = 'This information is based on competition results owned and maintained by the World Cube Association, published at https://worldcubeassociation.org/results as of December 28, 2026.';
export const SHOWN = {
  number: 7, how: 'Watch', surprise: false, who: 'Nightshift Nelly', ms: 4110, real_ms: null, turns: 38, by: 'Slow-Mo Sven', own: null, has_turns: true,
};
export const pictured = (names) => names.map((name, i) => row({ name, picture: picture([0, 1, 2, 3, 4, 5, 6, 7, 8].map((n) => (n * (i + 1)) % 6)) }));

/** Speaks the wire's language with the project's own code. */
class Wire {
  #coder = spawn(join(root, 'target/debug/examples/stand_in'), { stdio: ['pipe', 'pipe', 'inherit'] });
  onframe = () => {};
  onmessage = () => {};
  onfail = () => {};

  constructor() {
    this.#coder.on('exit', (code) => code && this.onfail(`stand_in ended with ${code}`));
    this.#coder.stdin.on('error', () => {});
    createInterface({ input: this.#coder.stdout }).on('line', (line) => {
      if (line.startsWith('>')) {
        this.open--;
        this.onframe(Buffer.from(line.slice(1), 'hex'));
      } else this.onmessage(JSON.parse(line));
    });
  }
  /** Messages that haven't come back as a frame yet. */
  open = 0;
  encode(message) {
    this.open++;
    this.#coder.stdin.write(`${JSON.stringify(message)}\n`);
  }
  decode(bytes) {
    this.#coder.stdin.write(`<${Buffer.from(bytes).toString('hex')}\n`);
  }
  close() {
    this.#coder.stdin.end();
  }
}

/** One browser tab with the touchscreen, and the Pi at the other end of its wire. */
export class Desk {
  view = READY;
  lists = {
    Patterns: { rows: pictured(PATTERNS), chosen: null, about: 0 },
    Speeds: { rows: named(SPEEDS), chosen: 2, about: 0 },
    Sessions: { rows: named(SESSIONS).map((r, i) => ({ ...r, note: `${34 - i * 20} times` })), chosen: 0, about: 0 },
    Times: { rows: [], chosen: null, about: 1 },
    Cases: { rows: named(CASES), chosen: null, about: 0 },
    Groups: { rows: [], chosen: null, about: 0 },
    Solves: { rows: SOLVES, chosen: 0, about: 0 },
  };
  revision = 40;
  /** How long the Pi takes to find rows. */
  slow = 0;
  /** How often rows were asked for. */
  wants = 0;
  address = 'http://sirtwist.local';
  yours = { solves: 0, best_ms: null, average_of_5_ms: null, average_of_12_ms: null, session: 1, name: 'New cube', newest: null };
  health = HEALTH;
  practice = { set: 'Pll', picked: 0, left: null };
  again = null;
  famous = { way: 'Records', new: 3, can_surprise: true, solve: SOLVE };
  contest = { levels_ms: [23_200, 27_800, 18_600, 1900], knows_you: true, won: [], level: 'Even', two_cubes: false, now: null };
  gadgets = { mats: ['Absent', 'Absent'], cubes: [] };
  protocol = PROTOCOL;
  /** Whether the program runs that answers a greeting. Before that, only `progress` is said. */
  runs = true;
  /** What a request gets: `null` for yes, a refusal, or `undefined` for no answer at all. */
  answer = null;
  /** All that the screen has asked for, without greetings and heartbeats. */
  asked = [];
  hellos = 0;
  heartbeats = 0;
  errors = [];
  #speaking = true;
  #shownAt = Date.now();
  #wire = new Wire();
  #sending = Promise.resolve();

  static async open(browser, address, { width = 800, clock = false, plugged = true, runs = true, small = 0 } = {}) {
    const desk = new Desk();
    desk.plug(plugged);
    desk.runs = runs;
    desk.page = await browser.newPage({ viewport: { width: 1000, height: 640 } });
    desk.page.on('pageerror', (error) => desk.errors.push(error.message));
    desk.page.on('console', (line) => line.type() === 'error' && desk.errors.push(line.text()));
    if (clock) await desk.page.clock.install();
    desk.width = width;
    desk.#wire.onframe = (bytes) => {
      const data = [...bytes];
      desk.#sending = desk.#sending.then(() => desk.page.evaluate((b) => globalThis.screenPart?.receive(new Uint8Array(b)), data)).catch(() => {});
    };
    desk.#wire.onmessage = ({ seq, message, error }) => {
      if (error) desk.errors.push(error);
      else desk.#hear(seq, message);
    };
    desk.#wire.onfail = (text) => desk.errors.push(text);
    await desk.page.exposeFunction('toPi', (bytes) => desk.#speaking && desk.#wire.decode(bytes));
    await desk.page.goto(address);
    await desk.page.evaluate(async ([w, small]) => {
      const canvas = document.querySelector('canvas');
      canvas.style.width = `${w}px`;
      const { default: createScreen } = await import('/screen.js');
      const begun = performance.now();
      globalThis.screenPart = await createScreen({ canvas, small, send: (b) => globalThis.toPi([...b]) });
      globalThis.loadMs = performance.now() - begun;
    }, [width, small]);
    desk.timer = setInterval(() => desk.#speaking && desk.runs && desk.hellos > 0 && desk.repeat(), 1000);
    return desk;
  }

  #hear(seq, message) {
    if (message === 'Heartbeat') {
      this.heartbeats++;
    } else if (message.Hello) {
      this.hellos++;
      this.hello = message.Hello;
      this.greet();
    } else if (message.Want) {
      this.wants++;
      const { list, revision, from } = message.Want;
      setTimeout(() => {
        if (revision !== this.revision) this.sendList(list);
        else this.say({ Rows: { list, revision, from, rows: this.lists[list].rows.slice(from, from + ROWS) } });
      }, this.slow);
    } else {
      this.asked.push(message);
      const wants = ['NewSession', 'ClearCases', 'PickAny', 'UseOwnNet', 'LeaveDuel'].includes(message) || ['Choose', 'SetPractice', 'PickCase', 'LookBy', 'PickGroup', 'PickSolve', 'SetRace', 'SetSpeed', 'SetSession', 'ByHand', 'Keep', 'PickTime'].some((k) => k in Object(message));
      if (wants && this.answer !== undefined) this.say({ Answer: { to: seq, refused: this.answer } });
      this.onrequest?.(message);
    }
  }
  greet() {
    if (!this.runs) return;
    this.say({ Hello: { protocol: this.protocol, version: 'test' } });
    if (this.protocol !== PROTOCOL) return;
    this.say({ Address: { url: this.address } });
    for (const list of Object.keys(this.lists)) this.sendList(list);
    this.say({ Yours: this.yours });
    this.say({ Health: this.health });
    this.say({ Gadgets: this.gadgets });
    this.showPractice({});
    this.showAgain(this.again);
    this.showFamous({});
    this.say({ Notice: NOTICE });
    this.say({ Contest: this.contest });
    this.show({});
  }
  sendList(list) {
    const { rows, chosen, about } = this.lists[list];
    this.say({ Table: { list, revision: this.revision, count: rows.length, chosen, about } });
  }
  /** Changes a list, and says so. */
  change(list, more) {
    this.revision++;
    this.lists[list] = { ...this.lists[list], ...more };
    // They share one number here, so all of them are new.
    for (const each of Object.keys(this.lists)) this.sendList(each);
  }
  say(message) {
    if (this.#speaking) this.#wire.encode(message);
  }
  /** One word about the start or the end of the machine. The first steps count as done by default. */
  progress(what) {
    const starting = { card: 'Done', program: 'Done', motors: 'Waiting', cameras: 'Waiting', about: '', trouble: null };
    this.say({ Progress: typeof what === 'string' ? what : { Starting: { ...starting, ...what } } });
  }
  /** Changes the view, and sends all of it. */
  show(change) {
    this.view = { ...this.view, ...change };
    this.#shownAt = Date.now();
    this.say({ View: this.view });
  }
  /** What a person has done by hand, from `[ms, the machine's, the case]`, newest first. */
  showYours(solves, average_of_5_ms = null, more = {}) {
    const all = solves.map(([ms, machine_ms = null, name = null], i) => ({ id: solves.length - i, ms, near: 'Exact', machine_ms, case: name }));
    const best_ms = solves.length > 0 ? Math.min(...solves.map(([ms]) => ms)) : null;
    this.yours = { ...this.yours, solves: solves.length, best_ms, average_of_5_ms, newest: all[0] ?? null, ...more };
    const note = (ms) => (ms === null ? '' : `The machine: ${(ms / 1000).toFixed(2)}`);
    const rows = all.map((t) => row({ plays: t.id % 3 === 2, id: t.id, ms: t.ms, name: t.case ?? (t.id % 3 ? 'Mat' : 'Touchscreen'), note: note(t.machine_ms) }));
    this.change('Times', { rows, about: this.yours.session });
    this.say({ Yours: this.yours });
  }
  /** What there is to practice, and what is left to a person. */
  showPractice(change) {
    this.practice = { ...this.practice, ...change };
    this.say({ Practice: this.practice });
  }
  /** What was used last, as `[name, note, page]`. */
  showAgain(again) {
    this.again = again;
    this.say({ Again: again && { name: again[0], note: again[1], page: again[2] } });
  }
  /** Where the library is open. */
  showFamous(change) {
    this.famous = { ...this.famous, ...change };
    this.say({ Famous: this.famous });
  }
  /** Somebody goes against a solve, or has done so in `ms`. */
  showBeat(ms = null, note = '') {
    const result = ms === null ? null : { ms, won: ms < SOLVE.ms, even_ms: null };
    const now = { against: { Solve: SOLVE.who }, two_cubes: false, phase: result ? 'Done' : 'Ready', rival_ms: SOLVE.ms, limited: false, clock_ms: null, note, result };
    this.say({ Contest: { ...this.contest, now } });
  }
  /** Which Wi-Fi the machine is in. */
  showWifi(change) {
    const own = { name: 'Sir Twists-a-Lot', password: 'krabbe7plu', code: 'WIFI:T:WPA;S:Sir Twists-a-Lot;P:krabbe7plu;;' };
    this.say({ Wifi: { now: 'Joined', name: 'Home at last', ip: '192.168.1.20', own, own_open: false, own_chosen: false, failed: '', ...change } });
  }
  /** The solve that the machine can repeat. */
  showYourself(change) {
    const parts = [['Cross', 2210, 500], ['F2L', 9580, 4000], ['OLL', 2950, 800], ['PLL', 3680, 1100]];
    const splits = parts.map(([name, ms, look_ms]) => ({ name, ms, look_ms }));
    this.say({ Yourself: { id: 3, ms: 18_420, near: 'Exact', turns: 48, is_best: true, parts: splits, took_ms: null, ...change } });
  }
  /** A duel, with what is different for each of the two. */
  showDuel(change, first = {}, second = {}) {
    const side = { player: 'Player 1', wins: 0, clock: '', running_ms: null, ms: null, near: 'Exact' };
    const sides = [{ ...side, ...first }, { ...side, player: 'Player 2', ...second }];
    this.say({ Duel: { sides, phase: 'Ready', scramble: '', winner: null, note: '', ...change } });
  }
  /** The smart cube in the hand, and the one that copies it. */
  showPuppet(change) {
    this.puppet = { is_on: false, hand: MIXED, inside: null, behind: null, ...change };
    this.say({ Puppet: this.puppet });
  }
  /** Races, with what is different in the one that is on. */
  showRace(change, now) {
    this.contest = { ...this.contest, ...change };
    const heat = { against: { Machine: this.contest.level }, two_cubes: this.contest.two_cubes, phase: 'Ready', rival_ms: 23_200, limited: false, clock_ms: null, note: '', result: null };
    if (now !== undefined) this.contest.now = now && { ...heat, ...now };
    this.say({ Contest: this.contest });
  }
  /** Which mats are there, and a cube as `[name, battery, where it is]`. */
  connect(mats, cube = null) {
    const cubes = cube ? [{ id: 7, name: cube[0], battery: cube[1], at: cube[2] ?? 'Here' }] : [];
    this.gadgets = { mats: mats.map((m) => (m === true ? 'There' : m || 'Absent')), cubes };
    this.say({ Gadgets: this.gadgets });
  }
  /** Where the newest time went, from `[name, ms, looking]`. */
  showSplits(parts) {
    const { id } = this.yours.newest;
    this.say({ Splits: { id, parts: parts.map(([name, ms, look_ms = null]) => ({ name, ms, look_ms })) } });
  }
  /** The same view again, with its times moved on. */
  repeat() {
    const gone = Date.now() - this.#shownAt;
    const { time_ms, counting } = this.view;
    this.show({ time_ms: counting ? time_ms + gone : time_ms });
  }
  /** Unplugs the screen, or plugs it in again. */
  plug(on) {
    this.#speaking = on;
  }
  async noise() {
    await this.page.evaluate(() => globalThis.screenPart.receive(crypto.getRandomValues(new Uint8Array(3000))));
  }

  async #at(x, y) {
    const box = await this.page.locator('canvas').boundingBox();
    return [box.x + (x * box.width) / 800, box.y + (y * box.height) / 480];
  }
  /** Touches a point, given in the screen's own pixels. */
  async tap(x, y) {
    const [px, py] = await this.#at(x, y);
    await this.page.mouse.move(px, py);
    await this.page.mouse.down();
    await this.page.mouse.up();
    await this.settle();
  }
  /** Puts a finger down, or lifts it. */
  async finger(down, [x, y] = [400, 240]) {
    const [px, py] = await this.#at(x, y);
    await this.page.mouse.move(px, py);
    await (down ? this.page.mouse.down() : this.page.mouse.up());
    await this.settle(50);
  }
  /** Has these fingers on the screen from now on, as `[number, x, y]`. */
  async fingers(...points) {
    this.touches ??= await this.page.context().newCDPSession(this.page);
    const at = async ([id, x, y]) => {
      const [px, py] = await this.#at(x, y);
      return { id, x: px, y: py };
    };
    const touchPoints = await Promise.all(points.map(at));
    const lifted = (this.down ?? []).filter((old) => !touchPoints.some((p) => p.id === old.id));
    const came = touchPoints.length > (this.down ?? []).length;
    this.down = touchPoints;
    // The end of a touch names the fingers that have lifted.
    await this.touches.send('Input.dispatchTouchEvent', came ? { type: 'touchStart', touchPoints } : { type: 'touchEnd', touchPoints: lifted });
    await this.settle(50);
  }
  async drag([x1, y1], [x2, y2]) {
    await this.page.mouse.move(...(await this.#at(x1, y1)));
    await this.page.mouse.down();
    await this.page.mouse.move(...(await this.#at(x2, y2)), { steps: 12 });
    await this.page.waitForTimeout(150);
    await this.page.mouse.up();
    await this.page.waitForTimeout(700);
  }
  /** Waits until the page has all that the Pi has said, and then some. */
  async settle(ms = 150) {
    for (let i = 0; i < 500 && this.#wire.open > 0; i++) await new Promise((done) => setTimeout(done, 10));
    await this.#sending;
    await this.page.waitForTimeout(ms);
  }

  /** The first text on the page that is cut off or covers something, or nothing. */
  async tight() {
    await this.settle();
    return this.page.evaluate(() => globalThis.screenPart.tight());
  }

  /** The canvas as raw pixels, `[r, g, b, a, …]`. */
  async pixels() {
    const text = await this.page.evaluate(() => {
      const { data } = document.querySelector('canvas').getContext('2d').getImageData(0, 0, 800, 480);
      let out = '';
      for (let i = 0; i < data.length; i += 8192) out += String.fromCharCode(...data.subarray(i, i + 8192));
      return btoa(out);
    });
    return Buffer.from(text, 'base64');
  }
  /** Saves a picture of the page as the panel would show it. */
  async shot(name) {
    await this.settle(200);
    const url = await this.page.evaluate(() => document.querySelector('canvas').toDataURL());
    mkdirSync(SHOTS, { recursive: true });
    writeFileSync(join(SHOTS, `${name}.png`), Buffer.from(url.split(',')[1], 'base64'));
  }

  async close() {
    clearInterval(this.timer);
    await this.page.close();
    this.#wire.close();
  }
}

/** Serves the built files, and starts a browser. */
export async function start() {
  const server = createServer(async (request, response) => {
    const name = request.url === '/' ? 'index.html' : request.url.slice(1);
    const page = '<!doctype html><title>Screen</title><link rel="icon" href="data:,"><body style="margin:20px;background:#444"><canvas></canvas>';
    const body = name === 'index.html' ? page : await readFile(join(BUILT, name)).catch(() => null);
    response.writeHead(body === null ? 404 : 200, { 'content-type': TYPES[extname(name)] ?? 'text/plain' });
    response.end(body);
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const browser = await chromium.launch();
  return {
    open: (options) => Desk.open(browser, `http://127.0.0.1:${server.address().port}/`, options),
    async close() {
      await browser.close();
      server.close();
    },
  };
}
