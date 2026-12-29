// Drives the built touchscreen through every page. `make screen-test` runs it, and leaves a picture of each
// page in target/screen/shots.
import assert from 'node:assert/strict';
import { after, afterEach, before, test } from 'node:test';

import { HEALTH, MIXED, named, PATTERNS, pictured, PROTOCOL, READY, SHOWN, SOLVE, start } from './pi.js';

/** Where to touch, in the screen's pixels. */
const PLACE = { home: [66, 60], practice: [66, 164], timer: [66, 268], play: [66, 372] };
const HOME = { solve: [268, 360], scramble: [506, 360], settings: [732, 60], part: [698, 360], again: [460, 371] };
const PART = { onePair: [460, 262], f2l: [460, 372] };
const WIFI = { code: [685, 220], own: [180, 372] };
const PRACTICE = { pll: [193, 262], f2l: [459, 262], cross: [592, 262], next: [288, 372], which: [537, 372], pick: [707, 372] };
const PICK = { first: [182, 146], next: [350, 372], clear: [682, 372] };
const PLAY = { famous: [340, 150], race: [682, 75], patterns: [238, 355], puppet: [682, 355], yourself: [460, 355], duel: [682, 210] };
const YOURSELF = { watch: [238, 372], slow: [460, 372], fast: [682, 372] };
const DUEL = { left: [290, 180], right: [625, 180], main: [349, 372], side: [682, 372] };
const FAMOUS = {
  records: [182, 60], players: [288, 60], competitions: [407, 60], years: [526, 60], yours: [632, 60], surprise: [738, 60],
  second: [280, 280], watch: [502, 372], beat: [618, 372], slow: [734, 372],
};
const AFTER = { beat: [210, 372], again: [377, 372], other: [543, 372], all: [709, 372] };
const RACE = { easy: [326, 262], cubes: [725, 262], main: [349, 372], side: [682, 372], pad: [460, 110], skip: [440, 410] };
const TIMER = { pad: [460, 150], next: [340, 370], times: [690, 370] };
/** On the page with the times. */
const SESSION = [210, 60];
const NEW_SESSION = [540, 60];
const DELETE = [720, 240];
const FIRST_SPEED = [210, 60];
const FIRST_PATTERN = [210, 110];
const WORD = [100, 450];
const STOP = [670, 410];

let all;
let desk;
before(async () => (all = await start()));
after(() => all.close());
afterEach(async () => {
  const { errors } = desk;
  await desk.close();
  assert.deepEqual(errors, []);
});

/** Waits until the page has been greeted, and shows `view`. */
async function open(view = {}, options = {}) {
  desk = await all.open(options);
  for (let i = 0; i < 250 && desk.hellos === 0; i++) await desk.settle(20);
  desk.show(view);
  // A page that came up by itself ignores touches for a moment.
  await desk.settle(600);
  return desk;
}

/** Checks what the screen has asked for, once it had the time to. */
async function asked(...expected) {
  for (let i = 0; i < 100 && desk.asked.length < expected.length; i++) await desk.settle(30);
  assert.deepEqual(desk.asked, expected);
}

/** Waits for a few heartbeats, about one a second. */
async function heartbeats() {
  desk.heartbeats = 0;
  const begun = Date.now();
  while (desk.heartbeats < 3) {
    assert.ok(Date.now() - begun < 5000, `only ${desk.heartbeats} heartbeats`);
    await desk.settle(50);
  }
}

/** The handle of the open lever hangs over this part. There may be a color, but nothing to read. */
async function handleIsClear(name) {
  const pixels = await desk.pixels();
  const at = (x, y) => (y * 800 + x) * 4;
  const color = pixels.subarray(at(400, 30), at(400, 30) + 4);
  for (let y = 14; y < 60; y++) {
    for (let x = 400; x < 640; x++) {
      assert.deepEqual(pixels.subarray(at(x, y), at(x, y) + 4), color, `${name} draws at ${x}, ${y}`);
    }
  }
}

/** Whether two moments look different. */
async function changes(work) {
  const before = await desk.pixels();
  await work();
  return !before.equals(await desk.pixels());
}

async function picture(name) {
  await desk.shot(name);
  // The cube comes out while this page is up.
  if (['timer', 'race', 'practice', 'pick', 'part', 'beat', 'duel'].some((page) => name.startsWith(page))) await handleIsClear(name);
}

test('it greets the Pi and keeps in touch', async () => {
  await open();
  assert.deepEqual([desk.hello.protocol, desk.hello.chip], [PROTOCOL, 0]);
  const { hellos } = desk;
  await heartbeats();
  assert.equal(desk.hellos, hellos, 'once greeted, it says no more hellos');
  const ms = await desk.page.evaluate(() => globalThis.loadMs);
  console.log(`# loaded in ${ms.toFixed(0)} ms`);
});

test('the start, step by step', async () => {
  desk = await all.open({ runs: false });
  await picture('startup-pi');
  assert.ok(await changes(() => desk.settle(300)), 'something moves');
  desk.progress({ card: 'UnderWay', program: 'Waiting' });
  await desk.settle(600);
  await picture('startup-card');
  desk.progress({ program: 'UnderWay', about: 'Loading the solver.' });
  await desk.settle(600);
  await picture('startup-program');
  desk.progress({ motors: 'UnderWay', cameras: 'UnderWay' });
  await desk.settle(600);
  await picture('startup-motors-and-cameras');
  desk.runs = true;
  desk.show({ mode: 'Blocked', starting: true });
  desk.greet();
  await desk.settle(300);
  desk.progress({ motors: 'Done', cameras: 'UnderWay' });
  await desk.settle(600);
  await picture('startup-cameras');
  desk.show({ mode: 'Ready', starting: false });
  await picture('startup-home');
  await desk.settle(500);
  await desk.tap(...HOME.solve);
  await asked({ Choose: 'Solve' });
});

test('a slow start, and one that goes wrong', async () => {
  desk = await all.open({ runs: false, clock: true });
  /** The clock of the page stands between these. */
  const pass = async (seconds) => {
    await desk.page.clock.runFor(seconds * 1000);
    await desk.settle();
    await desk.page.clock.runFor(500);
  };
  await pass(12);
  await picture('startup-pi-slow');
  await pass(48);
  await picture('startup-pi-silent');
  desk.progress({ card: 'UnderWay', program: 'Waiting', about: 'Repairing the data partition.' });
  await pass(9);
  await picture('startup-card-slow');
  await pass(8);
  await picture('startup-card-silent');
  const trouble = { message: "The data partition can't be written.", fix: 'Switch off, and put another memory card in.' };
  desk.progress({ card: 'Trouble', program: 'Waiting', trouble });
  await pass(1);
  await picture('startup-card-trouble');
  desk.progress({ program: 'UnderWay' });
  await pass(15);
  await picture('startup-program-silent');
  const sentence = 'Something that takes a lot of words to say has happened to the program that runs the machine now.';
  const longest = { message: sentence.slice(0, 96), fix: sentence.slice(0, 96) };
  desk.progress({ program: 'Trouble', trouble: longest });
  desk.progress({ program: 'UnderWay' });
  desk.progress({ program: 'Trouble', trouble: longest });
  await pass(1);
  await picture('startup-longest');
});

test('a restart and a shutdown', async () => {
  await open();
  desk.runs = false;
  desk.progress('Restarting');
  await desk.settle(600);
  await picture('restarting');
  desk.progress({ card: 'UnderWay', program: 'Waiting' });
  desk.runs = true;
  desk.greet();
  await desk.settle(600);
  await picture('restarted');
  desk.runs = false;
  desk.progress('ShuttingDown');
  await picture('shutting-down');
  desk.progress('SwitchOff');
  await picture('switch-off');
  assert.equal(await changes(() => desk.settle(5000)), false, 'silence changes nothing now');
});

test('silence after the program ran, and another version', async () => {
  await open();
  desk.plug(false);
  assert.ok(await changes(() => desk.settle(4000)));
  await picture('silent');
  desk.plug(true);
  assert.ok(await changes(() => desk.settle(2500)));
  await picture('back-after-silence');
  desk.protocol = PROTOCOL + 1;
  desk.greet();
  assert.ok(await changes(() => desk.settle(300)));
  await picture('mismatch');
});

test('home in every state', async () => {
  await open({ mock: true });
  await picture('home-ready');
  const done = { mode: 'Done', ring: 'green', title: 'Solved', detail: '19 turns', cube: null, time_ms: 3420, mock: false };
  desk.show({ ...done, cube: [...'URFDLB'].flatMap((f) => Array(9).fill(f)) });
  await picture('home-solved');
  desk.show({ mode: 'Failed', ring: 'red', title: 'Wrong result', detail: "The cube isn't solved. Look at the pictures on the web page.", time_ms: 65_400, cube: MIXED });
  await picture('home-failed');
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lid', detail: 'Then press Start.', cube: null });
  await picture('home-blocked');
  assert.equal(await changes(() => desk.tap(...HOME.solve)), false);
  desk.show({ title: 'A motor driver reports a fault, or no pow', detail: 'Open the lid and close it again. If that does not help, unplug the machine and call for some help'.slice(0, 96), ring: 'red' });
  await picture('home-blocked-long');
  desk.show({ mode: 'Ready', title: 'W'.repeat(48), detail: 'W'.repeat(96), time_ms: 4_294_967_295 });
  await picture('home-worst');
  await asked();
});

test('solve runs, and can be stopped', async () => {
  await open();
  await desk.tap(...HOME.solve);
  await asked({ Choose: 'Solve' });
  desk.show({ mode: 'Reading', ring: 'white', title: 'Reading', detail: 'Solve', time_ms: 120, counting: true });
  await picture('running-reading');
  desk.show({ mode: 'Turning', title: 'Turning', detail: 'Solve', time_ms: 2_310, steps: 19, steps_done: 7 });
  await picture('running-turning');
  assert.ok(await changes(() => desk.settle(100)), 'the time counts by itself');
  await desk.settle(400);
  await desk.tap(...STOP);
  await asked({ Choose: 'Solve' }, 'Stop');
  desk.show({ mode: 'Checking', title: 'Checking', detail: 'Solve', steps_done: 19, time_ms: 62_000, counting: false });
  await picture('running-long');
  desk.show({ mode: 'Done', ring: 'green', title: 'Solved', detail: '19 turns', steps: 0, time_ms: 4100 });
  await picture('after-the-run');
});

/** Where each sticker comes from if the front turns clockwise. */
const F = [0, 1, 2, 3, 4, 5, 44, 41, 38, 6, 10, 11, 7, 13, 14, 8, 16, 17, 24, 21, 18, 25, 22, 19, 26, 23, 20, 15, 12, 9, 30, 31, 32, 33, 34, 35, 36, 37, 27, 39, 40, 28, 42, 43, 29, 45, 46, 47, 48, 49, 50, 51, 52, 53];

test('a side of the cube turns while the machine turns it', async () => {
  await open({ mode: 'Turning', ring: 'white', title: 'Turning', detail: 'Solve', steps: 19, steps_done: 7 }, { clock: true });
  const pass = async (ms) => {
    await desk.settle();
    await desk.page.clock.runFor(ms);
  };
  await pass(1000);
  // From here on the time of the page stands, unless it's told to go on.
  await desk.page.clock.pauseAt(Date.now() + 2500);
  desk.show({});
  await picture('running-still');
  desk.show({ cube: F.map((from) => MIXED[from]), steps_done: 8 });
  await desk.settle();
  await desk.page.clock.runFor(80);
  await picture('running-a-side-turns');
  assert.ok(await changes(() => pass(200)));
  await picture('running-turned');
  assert.equal(await changes(() => pass(200)), false, 'then it stands still');
});

test('scramble works at a small size', async () => {
  await open({}, { width: 390 });
  await desk.tap(...HOME.scramble);
  await asked({ Choose: 'Scramble' });
});

test('every place is one tap away', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await picture('play');
  await desk.tap(...PLACE.timer);
  await picture('timer');
  await desk.tap(...PLACE.practice);
  await picture('practice');
  await desk.tap(...PLACE.home);
  await desk.tap(...HOME.settings);
  await picture('settings');
  // The button of the place leads back up.
  assert.ok(await changes(() => desk.tap(...PLACE.home)));
  assert.equal(await changes(() => desk.tap(...PLACE.home)), false);
  await asked();
});

test('a tap shows its page at once, however slow the Pi is', async () => {
  await open();
  desk.slow = 1500;
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.patterns);
  await picture('patterns-not-here-yet');
  assert.ok(await changes(() => desk.settle(1700)), 'then the rows come');
  await desk.settle(1500);
  await picture('patterns');
});

test('patterns can be picked', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.patterns);
  await desk.tap(...FIRST_PATTERN);
  await asked({ Choose: { Pattern: { revision: 40, index: 0 } } });

  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lid', detail: '' });
  await desk.settle(600);
  await desk.tap(...PLACE.play);
  await picture('play-blocked');
  await desk.tap(...PLAY.patterns);
  await picture('patterns-blocked');
  await desk.tap(...FIRST_PATTERN);
  assert.equal(desk.asked.length, 1);
  desk.show({ mode: 'Ready' });
  // More than fit on the page.
  desk.change('Patterns', { rows: pictured([...PATTERNS, 'One more', 'Another one', 'And the longest name of all', 'Last']) });
  await desk.drag([460, 380], [460, 120]);
  await picture('patterns-scrolled');
  await desk.tap(710, 350);
  assert.deepEqual(desk.asked.at(-1), { Choose: { Pattern: { revision: 41, index: 15 } } });
});

test('a list that changes under a finger picks nothing old', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.patterns);
  await desk.page.mouse.move(20 + FIRST_PATTERN[0], 20 + FIRST_PATTERN[1]);
  await desk.page.mouse.down();
  desk.slow = 300;
  desk.change('Patterns', { rows: pictured(['Another one', ...PATTERNS]) });
  await desk.settle();
  await desk.page.mouse.up();
  await desk.settle();
  await asked();
  await desk.settle(400);
  await desk.tap(...FIRST_PATTERN);
  await asked({ Choose: { Pattern: { revision: 41, index: 0 } } });
});

test('settings: speed, how the machine is, and its address', async () => {
  await open();
  await desk.tap(...HOME.settings);
  await desk.tap(...FIRST_SPEED);
  await asked({ SetSpeed: { revision: 40, index: 0 } });
  desk.lists.Speeds.chosen = 0;
  desk.sendList('Speeds');
  await picture('settings-another-speed');
  await desk.drag([600, 60], [200, 60]);
  await picture('settings-speeds-scrolled');
  await desk.drag([200, 60], [640, 60]);
  desk.health = { ...HEALTH, controller: 'Missing', top_camera: false, lower_camera: false, low_power: true, temperature_c: 85, free_mb: 230 };
  desk.address = `http://${'a-very-long-name.'.repeat(5)}home`.slice(0, 96);
  desk.greet();
  await picture('settings-bad');
  desk.health = { ...HEALTH, loop_closed: false, motor_mv: 0, temperature_c: null, runs: 4_294_967_295, turns: 4_294_967_295, version: 'x'.repeat(32) };
  desk.address = '';
  desk.greet();
  await picture('settings-with-the-lid-open');
  await asked({ SetSpeed: { revision: 40, index: 0 } });
});

const group = (name, note, mark = 'Plain') => ({ ...named([name])[0], note, mark });
const F2L_GROUPS = [
  ['Ready to go in', '3 of 4 cases', 'Partly'], ['Both on top', '19 of 20 cases', 'Partly'], ['Corner in its slot', '6 cases'],
  ['Edge in its slot', '6 cases'], ['Both in, but wrong', '5 cases'],
].map((g) => group(...g));
const CASE = {
  run: 1, by: { Set: 'Pll' }, case: 'Ja', up: 'D', front: 'F', solved: null,
  cube: MIXED.map((f, i) => (i < 9 ? 'D' : f)),
};

test('practice: one tap for the next case, and its name only for whoever asks', async () => {
  await open();
  await desk.tap(...PLACE.practice);
  assert.equal(await changes(() => desk.tap(...PRACTICE.which)), false, 'there is nothing to tell yet');
  await desk.tap(...PRACTICE.next);
  await desk.tap(...PRACTICE.cross);
  await asked({ Choose: { Practice: 'Pll' } }, { Choose: { Practice: 'Cross' } });
  desk.showPractice({ left: CASE });
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid', detail: '' });
  await desk.settle(600);
  await picture('practice-your-turn');
  await desk.tap(...PRACTICE.which);
  await picture('practice-which');
  await desk.tap(...PRACTICE.f2l);
  assert.deepEqual(desk.asked.at(-1), { SetPractice: 'F2l' });
  desk.showPractice({ set: 'F2l', picked: 12 });
  await picture('practice-another-kind');
  const solved = { ms: 2840, near: 'Exact', solves: 12, best_ms: 2840, average_of_5_ms: 3080 };
  desk.showPractice({ set: 'Pll', picked: 0, left: { ...CASE, solved } });
  await picture('practice-solved');
  const longest = { ms: 4_294_967_295, near: 'Exact', solves: 12, best_ms: 4_294_967_295, average_of_5_ms: 4_294_967_295 };
  desk.showPractice({ left: { ...CASE, by: { Set: 'LastLayer' }, case: 'W'.repeat(8), solved: longest } });
  await picture('practice-worst');
});

test('cases are picked, one by one or in groups', async () => {
  await open();
  await desk.tap(...PLACE.practice);
  await desk.tap(...PRACTICE.pick);
  await picture('pick');
  assert.equal(await changes(() => desk.tap(...PICK.clear)), false, 'nothing is picked');
  await desk.tap(...PICK.first);
  await asked({ PickCase: { revision: 40, index: 0 } });
  const { rows } = desk.lists.Cases;
  desk.change('Cases', { rows: rows.map((r, i) => (i % 5 === 0 ? { ...r, mark: 'Picked' } : r)) });
  desk.showPractice({ picked: 5 });
  await picture('pick-some');
  await desk.drag([460, 280], [460, 90]);
  await picture('pick-scrolled');
  await desk.tap(...PICK.clear);
  await desk.tap(...PICK.next);
  await asked({ PickCase: { revision: 40, index: 0 } }, 'ClearCases', { Choose: { Practice: 'Pll' } });

  const oll = [['Dot', '8 cases', 'Picked'], ['Line', '3 of 15 cases', 'Partly'], ['L shape', '27 cases', 'Plain'], ['Cross', '7 cases', 'Plain']];
  desk.change('Cases', { rows: oll.map((g) => group(...g)), about: 1 });
  desk.showPractice({ set: 'Oll', picked: 11 });
  await picture('pick-oll');
  desk.change('Cases', { rows: F2L_GROUPS, about: 2 });
  desk.showPractice({ set: 'F2l', picked: 0 });
  await picture('pick-f2l');
  desk.change('Cases', { rows: [], about: 3 });
  desk.showPractice({ set: 'Cross' });
  await picture('pick-nothing');
});

test('solve part of it', async () => {
  await open();
  await desk.tap(...HOME.part);
  await picture('part');
  await desk.tap(...PART.onePair);
  await asked({ Choose: { SolveUpTo: 'OnePair' } });
  desk.showPractice({ left: { ...CASE, by: { Stop: 'OnePair' }, case: null } });
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid', detail: '' });
  await desk.settle(600);
  await picture('part-done');
  await desk.tap(...PART.f2l);
  assert.equal(desk.asked.length, 1, 'nothing can turn now');
});

test('what was used last is one tap away on home', async () => {
  await open();
  desk.showAgain(['PLL practice', 'The next case', 'Practice']);
  await picture('home-again');
  desk.show({ mode: 'Done', ring: 'green', title: 'Ready to practice', detail: 'PLL is on the cube.', cube: MIXED, time_ms: 3420 });
  await picture('home-again-done');
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid', detail: 'Push the lever in and close the lid. If both are closed, let the machine cool down.', cube: null });
  await picture('home-again-blocked');
  desk.showAgain(['W'.repeat(32), 'W'.repeat(24), 'Home']);
  desk.show({ mode: 'Ready', title: 'W'.repeat(48), detail: 'W'.repeat(96), time_ms: 4_294_967_295 });
  await desk.settle(600);
  await picture('home-again-worst');
  await desk.tap(...HOME.again);
  await asked({ Choose: 'Again' });
});

const PLAYERS = ['Archibald Wigglesworth-Spoon', 'Captain Fumblethumbs', 'Dizzy Pretzel', 'Nightshift Nelly', 'Pip Squeakley'];
const YEARS = ['2026', '2025', '2024', '2021', '2019'];
const groups = (names) => names.map((name, i) => ({ ...named([name])[0], note: i ? `${i + 1} solves` : '1 solve', mark: i === 3 ? 'New' : 'Plain' }));

test('the library, in all of its ways', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.famous);
  await picture('famous-records');
  await desk.tap(...FAMOUS.second);
  await asked({ PickSolve: { revision: 40, index: 1 } });
  await desk.drag([280, 400], [280, 130]);
  await desk.drag([280, 400], [280, 130]);
  await picture('famous-notice');
  await desk.tap(...FAMOUS.players);
  assert.deepEqual(desk.asked.at(-1), { LookBy: 'Players' });
  desk.change('Groups', { rows: groups(PLAYERS), chosen: 3, about: 1 });
  desk.showFamous({ way: 'Players' });
  await picture('famous-players');
  await desk.drag([200 + 156, 400], [200 + 156, 130]);
  await desk.drag([200 + 156, 400], [200 + 156, 130]);
  await desk.tap(360, 380);
  await picture('famous-where-from');
  await desk.tap(205, 170);
  assert.deepEqual(Object.keys(desk.asked.at(-1)), ['PickGroup']);
  desk.change('Groups', { rows: groups(YEARS), chosen: 0, about: 2 });
  desk.showFamous({ way: 'Years', solve: { ...SOLVE, turns: null, by: '', sign: 'First under 5' } });
  await picture('famous-years-without-turns');
  const before = desk.asked.length;
  await desk.tap(...FAMOUS.watch);
  assert.equal(desk.asked.length, before);
  desk.showFamous({ way: 'Records', solve: { ...SOLVE, who: 'W'.repeat(40), place: 'W'.repeat(64), by: 'W'.repeat(40), sign: 'W'.repeat(24), ms: 4_294_967_295, turns: 65_535, takes_ms: 4_294_967_295 } });
  await picture('famous-worst');
  desk.change('Solves', { rows: [], chosen: null, about: 5 });
  desk.showFamous({ way: 'Yours', solve: null, new: 0 });
  await picture('famous-yours-empty');
  await desk.tap(280, 170);
  await picture('famous-add-one');
});

test('a solve is watched, shown slowly, and beaten', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.famous);
  desk.showFamous({ solve: { ...SOLVE, takes_ms: 42_000 } });
  await picture('famous-takes-longer');
  await desk.tap(...FAMOUS.watch);
  await asked({ Choose: { Play: ['Watch', 7] } });
  const run = { mode: 'Turning', ring: 'white', detail: SOLVE.who, cube: MIXED };
  desk.show({ ...run, title: 'The same scramble is on the cube', word: '3', aside: 'Turns by Slow-Mo Sven' });
  await picture('running-countdown');
  desk.show({ ...run, title: SOLVE.place, word: '', time_ms: 1250, counting: true, steps: 38, steps_done: 12 });
  await picture('running-a-solve');
  desk.say({ Shown: SHOWN });
  desk.show({ mode: 'Done', ring: 'green', title: 'Done', detail: SOLVE.who, time_ms: 4110, counting: false, steps: 0, aside: '' });
  await desk.settle(600);
  await picture('shown');
  await desk.tap(...AFTER.other);
  await asked({ Choose: { Play: ['Watch', 7] } }, { Choose: { Play: ['Own', 7] } });
  desk.show({ ...run, title: 'A quarter of the speed', word: "y' R2", aside: 'Motors: R and L. Turns by Slow-Mo Sven', time_ms: null, steps: 38, steps_done: 5 });
  await picture('running-slowly');
  desk.say({ Shown: { ...SHOWN, how: 'Own', own: [18, 1900] } });
  desk.show({ mode: 'Done', word: '', aside: '', steps: 0 });
  await desk.settle(600);
  await picture('shown-the-machines-way');
  desk.say({ Shown: { ...SHOWN, who: 'W'.repeat(40), by: 'W'.repeat(40), ms: 4_294_967_295, real_ms: 4_294_967_295, surprise: true } });
  await picture('shown-worst');

  await desk.tap(...AFTER.beat);
  assert.deepEqual(desk.asked.at(-1), { Choose: { Beat: 7 } });
  desk.show({ ...run, detail: 'Scramble', title: 'Turning' });
  desk.showBeat();
  desk.showAgain(['Beat Nightshift Nelly', '4.11', 'Beat']);
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid', detail: '' });
  await desk.settle(600);
  await picture('beat-your-turn');
  await desk.finger(true, TIMER.pad);
  await desk.settle(700);
  await picture('beat-armed');
  await desk.finger(false, TIMER.pad);
  await desk.settle(1500);
  await desk.tap(...TIMER.pad);
  desk.showBeat(3850);
  await picture('beat-won');
  desk.showBeat(12_850);
  await picture('beat-lost');
  desk.show({ mode: 'Ready' });
  await desk.settle(600);
  await desk.tap(...TIMER.next);
  assert.deepEqual(desk.asked.at(-1), { Choose: 'Again' });
});

test('a smart cube runs the clock by itself', async () => {
  await open();
  await desk.tap(...PLACE.timer);
  desk.say({ CubeClock: 'Ready' });
  await picture('timer-cube-is-ready');
  desk.say({ CubeClock: { Running: { ms: 8300 } } });
  await picture('timer-cube-runs');
  assert.ok(await changes(() => desk.settle(100)));
  desk.say({ CubeClock: 'Off' });
  desk.showYours([[18_427], [24_310]], null);
  desk.yours.newest.near = 'Tenths';
  desk.lists.Times.rows[0].near = 'Tenths';
  desk.say({ Yours: desk.yours });
  desk.showSplits([['Cross', 2300, 600], ['F2L', 9800, 3900], ['OLL', 2900, 900], ['PLL', 3400, 1100]]);
  await picture('timer-nearly-known');
  await desk.tap(...PLACE.home);
  desk.say({ CubeClock: { Running: { ms: 0 } } });
  await desk.settle(600);
  assert.ok(await changes(() => desk.tap(...TIMER.pad)), 'a touch puts it away');
  assert.equal(await changes(() => desk.settle(100)), false);
  await asked();
});

for (const small of [18, 20, 22]) {
  test(`no page gets too tight with the smallest letters at ${small} pixels`, async () => {
    await open({}, { small });
    const tight = [];
    const check = async (name) => {
      const found = await desk.tight();
      if (found) tight.push(`${name}: ${found}`);
      await desk.shot(`letters-${small}-${name}`);
    };
    desk.showYours([[24_310, 3420], [31_050], [28_990, null, 'F2L 41'], [30_100], [27_300], [26_020, 3100]], 27_100);
    await check('home');
    desk.showAgain(['Solve up to three pairs', 'The rest is yours', 'Part']);
    const lid = { title: 'Close the lever and the lid', detail: 'Push the lever in and close the lid. If both are closed, let the machine cool down.' };
    desk.show({ mode: 'Blocked', ring: 'dark', ...lid, cube: null });
    await check('home-again');
    desk.show({ mode: 'Ready', ...READY });
    desk.health = { ...HEALTH, controller: 'Missing', top_camera: false, lower_camera: false, low_power: true, temperature_c: 85, runs: 12_345, turns: 234_567 };
    desk.address = 'http://192.168.100.151:8080';
    desk.greet();
    await desk.settle(600);
    await desk.tap(...HOME.settings);
    await check('settings');
    desk.showWifi({ own_open: true, failed: "The password for Home at last isn't right." });
    await check('settings-own-wifi');
    await desk.tap(...WIFI.code);
    await check('wifi-its-own');
    desk.showWifi({ name: 'The neighbors have a better one' });
    await check('wifi');
    await desk.tap(...PLACE.home);
    await desk.tap(...HOME.part);
    desk.showPractice({ left: { ...CASE, by: { Stop: 'ThreePairs' }, case: null } });
    await check('part');
    await desk.tap(...PLACE.practice);
    const solved = { ms: 12_840, near: 'Tenths', solves: 12, best_ms: 12_840, average_of_5_ms: 13_080 };
    desk.showPractice({ set: 'Oll', picked: 57, left: { ...CASE, by: { Set: 'Oll' }, case: '57', solved } });
    await check('practice');
    await desk.tap(...PRACTICE.pick);
    await check('pick');
    desk.change('Cases', { rows: F2L_GROUPS, about: 2 });
    desk.showPractice({ set: 'F2l', picked: 41 });
    await check('pick-groups');
    await desk.tap(...PLACE.timer);
    await check('timer');
    await desk.tap(...TIMER.times);
    await check('times');
    await desk.tap(...PLACE.play);
    await check('play');
    await desk.tap(...PLAY.patterns);
    await check('patterns');
    await desk.tap(...PLACE.play);
    await desk.tap(...PLAY.famous);
    await check('famous');
    desk.change('Groups', { rows: groups(PLAYERS), chosen: 3, about: 1 });
    desk.showFamous({ way: 'Players', solve: { ...SOLVE, place: 'Guangzhou Grand Open and Winter Games 2026', takes_ms: 42_000 } });
    await check('famous-players');
    await desk.drag([360, 400], [360, 130]);
    await desk.drag([360, 400], [360, 130]);
    await desk.tap(360, 380);
    await check('famous-where-from');
    await desk.tap(...PLACE.play);
    await desk.tap(...PLAY.puppet);
    desk.showPuppet({ is_on: true, inside: MIXED, behind: 200 });
    desk.show({ mode: 'Turning', ring: 'white' });
    await desk.settle(400);
    await check('puppet');
    await desk.tap(...PLACE.play);
    await desk.tap(...PLAY.yourself);
    await check('yourself-without-one');
    desk.showYourself({ took_ms: 19_870, near: 'Tenths' });
    await check('yourself');
    await desk.tap(...PLACE.play);
    await desk.tap(...PLAY.duel);
    await check('duel');
    desk.showDuel({ phase: 'Done', winner: 1, scramble: "R2 U' F2 D L2 B2 R' U2 F L' D2 B' R U F' D2 L B2 U' R2" }, { ms: 19_870, clock: 'Mat 1' }, { ms: 18_420, wins: 1, clock: 'Smart cube' });
    await check('duel-done');
    desk.showPuppet({});
    desk.show({ mode: 'Ready' });
    await desk.settle(600);
    await desk.tap(...PLACE.play);
    await desk.tap(...PLAY.race);
    desk.showRace({ won: Array(10).fill(true), levels_ms: [61_000, 73_000, 48_800, 1900] }, { phase: 'Done', result: { ms: 58_120, won: true, even_ms: 58_600 } });
    await check('race');
    await desk.tap(...PLACE.play);
    await desk.tap(...PLAY.famous);
    desk.change('Solves', { rows: [], chosen: null, about: 5 });
    desk.showFamous({ way: 'Yours', solve: null });
    await check('famous-yours');
    await desk.tap(280, 170);
    await check('famous-add-one');
    desk.show({ mode: 'Turning', title: 'Turning', detail: 'Solve up to three pairs', steps: 19, steps_done: 7, time_ms: 2310, mock: true });
    await check('running');
    desk.show({ title: 'Great Northern Biscuit Championship, 2024', detail: 'Archibald Wigglesworth-Spoon', aside: 'Turns by Slow-Mo Sven' });
    await check('running-a-solve');
    assert.deepEqual(tight, []);
  });
}

test('the Wi-Fi, and the one of its own', async () => {
  await open();
  await desk.tap(...HOME.settings);
  assert.equal(await changes(() => desk.tap(...WIFI.code)), false, 'it isn’t known yet');
  desk.showWifi({});
  await picture('settings-with-wifi');
  await desk.tap(...WIFI.code);
  await picture('wifi');
  await desk.tap(...WIFI.own);
  await asked('UseOwnNet');
  await desk.tap(...PLACE.home);
  desk.showWifi({ now: 'Own', name: '', ip: '', own_open: true, failed: "The password for Home at last isn't right." });
  await picture('home-own-wifi');
  await desk.tap(...WORD);
  await picture('wifi-its-own');
  await desk.tap(...PLACE.home);
  await desk.tap(...HOME.settings);
  await picture('settings-own-wifi');
  await desk.tap(...WIFI.code);
  for (const now of ['Missing', 'Alone', 'Joining']) {
    desk.showWifi({ now, name: 'W'.repeat(32), ip: '', failed: 'W'.repeat(96) });
    await picture(`wifi-${now.toLowerCase()}`);
  }
  await asked('UseOwnNet');
});

test('home speaks of health only when something is wrong', async () => {
  await open();
  desk.health = { ...HEALTH, low_power: true };
  desk.greet();
  await picture('home-see-why');
  await desk.tap(...HOME.settings);
  await picture('settings-low-power');
  desk.health = HEALTH;
  desk.greet();
  await desk.tap(...PLACE.home);
  await picture('home-all-is-well');
  await asked();
});

test('a refusal and a missing answer are said at the bottom', async () => {
  await open();
  desk.answer = { message: 'The Pico is not answering.', fix: 'Check its cable, or turn the machine off and on again.' };
  await desk.tap(...HOME.solve);
  await picture('refused');
  await desk.tap(...PLACE.play);
  await picture('refused-elsewhere');
  assert.ok(await changes(() => desk.tap(...WORD)), 'a tap makes it go');
  await desk.tap(...PLACE.home);
  desk.answer = { message: 'W'.repeat(96), fix: 'W'.repeat(96) };
  await desk.tap(...HOME.solve);
  await picture('refused-longest');
  await desk.tap(...WORD);
  desk.answer = undefined;
  await desk.tap(...HOME.solve);
  await desk.settle(500);
  await picture('asking');
  await desk.settle(1700);
  await picture('no-answer');
  await desk.settle(1500);
  assert.equal(desk.asked.length, 3, 'it does not try again');
  await desk.settle(3000);
  await picture('refusal-gone');
});

test('noise on the wire changes nothing', async () => {
  await open();
  await desk.settle(1000);
  const quiet = await changes(async () => {
    for (let i = 0; i < 20; i++) await desk.noise();
    await desk.settle();
  });
  assert.equal(quiet, false);
  desk.show({ mode: 'Turning', ring: 'white', title: 'Turning', steps: 3 });
  assert.ok(await changes(() => desk.settle(300)));
});

const light = () => desk.page.evaluate(() => document.querySelector('canvas').style.filter);
/** The clock of the page stands between these. The Pi has to greet it again after a jump. */
async function jump(minutes) {
  await desk.page.clock.fastForward(minutes * 60_000 + 1000);
  desk.greet();
  await desk.settle();
  await desk.page.clock.runFor(200);
}

test('an unused screen shows the turning cube, dims and goes dark', async () => {
  await open({ best_ms: 1420, clock: { minute: 1309, twelve: false } }, { clock: true });
  desk.showYours([[24_310]]);
  // A new time wakes the screen, so it has to be there before the clock jumps.
  await desk.settle();
  assert.equal(await light(), '');
  await jump(3);
  await picture('idle');
  assert.equal(await light(), 'brightness(0.7)');
  assert.ok(await changes(() => desk.page.clock.runFor(100)), 'the cube turns');
  desk.show({ clock: { minute: 1309, twelve: true }, best_ms: null });
  desk.showYours([]);
  await desk.page.clock.runFor(5000);
  await picture('idle-with-the-time-only');
  desk.show({ clock: null });
  await desk.page.clock.runFor(7000);
  await picture('idle-with-nothing-known');
  desk.show({ clock: { minute: 0, twelve: true }, best_ms: 65_400 });
  desk.showYours([[3_599_000]]);
  await desk.page.clock.runFor(8000);
  await picture('idle-longest');
  await jump(17);
  assert.equal(await light(), 'brightness(0.3)');
  await jump(40);
  assert.equal(await light(), 'brightness(0)');
  assert.equal(await changes(() => desk.page.clock.runFor(500)), false, 'nothing is drawn that nobody sees');

  await desk.tap(...HOME.solve);
  await desk.page.clock.runFor(200);
  assert.equal(await light(), '');
  await picture('idle-woken');
  await asked();
  await desk.tap(...HOME.solve);
  await asked({ Choose: 'Solve' });
});

test('a fault shows beside the turning cube', async () => {
  const fault = { mode: 'Blocked', ring: 'red', title: 'A motor driver shut itself off' };
  await open({ ...fault, clock: { minute: 600, twelve: false } }, { clock: true });
  await jump(3);
  await picture('idle-with-a-fault');
  desk.show({ title: 'A face jammed' });
  await desk.settle();
  await desk.page.clock.runFor(200);
  assert.equal(await light(), '');
  await picture('idle-woken-by-a-fault');
});

/** Rests a finger for long enough, lifts it, and stops after about `ms`. */
async function solve(ms) {
  await desk.finger(true, TIMER.pad);
  await desk.settle(600);
  await desk.finger(false, TIMER.pad);
  await desk.settle(ms);
  await desk.finger(true, TIMER.pad);
  await desk.finger(false, TIMER.pad);
}

test('the timer', async () => {
  await open();
  await desk.tap(...PLACE.timer);
  await desk.finger(true, TIMER.pad);
  await desk.settle(100);
  await picture('timer-resting');
  await desk.settle(500);
  await picture('timer-armed');
  await desk.finger(false, TIMER.pad);
  assert.ok(await changes(() => desk.settle(100)), 'the time counts by itself');
  await desk.settle(900);
  await picture('timer-running');
  // Nothing that the Pi says gets in between.
  desk.show({ mode: 'Blocked', title: 'Close the lever and the lid' });
  desk.show({ mode: 'Turning', title: 'Turning' });
  desk.show({ mode: 'Ready', title: 'Ready' });
  await desk.settle();
  // Where the buttons will be, so that the touch may do no more than stop it.
  await desk.finger(true, TIMER.next);
  await desk.finger(false, TIMER.next);
  for (let i = 0; i < 50 && desk.asked.length === 0; i++) await desk.settle(50);
  const { ms, number } = desk.asked[0].ByHand;
  assert.ok(number === 1 && ms > 1000 && ms < 5000, `${ms} ms`);
  desk.showYours([[ms], [30_000]], 26_000);
  await picture('timer-solved');
  assert.equal(desk.asked.length, 1);
  await desk.tap(...TIMER.next);
  assert.deepEqual(desk.asked.at(-1), { Choose: 'Next' });
  desk.show({ mode: 'Turning', ring: 'white', title: 'Turning', detail: 'Scramble', steps: 20, steps_done: 3, time_ms: 300, counting: true });
  await desk.settle();
  desk.show({ mode: 'Done', ring: 'green', title: 'Done', detail: 'Scramble', steps: 0, time_ms: 1200, counting: false });
  await desk.settle(500);
  await picture('timer-after-the-scramble');
});

test('the timer shows the averages, and the bars of a time from elsewhere', async () => {
  await open();
  await desk.tap(...PLACE.timer);
  const before = [[21_000], [22_000]];
  const averages = { average_of_12_ms: 22_310, solves: 41 };
  desk.showYours(before, 21_070, averages);
  await picture('timer-with-averages');
  desk.showYours([[20_330], ...before], 20_990, averages);
  await picture('timer-from-a-mat');
  desk.showSplits([['Cross', 2640, 920], ['F2L', 10_360, 4350], ['OLL', 3250, 970], ['PLL', 4060, 1130]]);
  await picture('timer-bars');
  desk.showYours([[3_599_990, 1420], ...before], 3_599_990, { average_of_12_ms: 3_599_990, best_ms: 3_599_990 });
  desk.showSplits(['Cross', 'First pair', 'Second pair', 'Third pair', 'Fourth pair', 'OLL', 'PLL', 'WWWWWWWWWWWW'].map((name, i) => [name, 200_000 + i * 100_000, 90_000]));
  await picture('timer-bars-longest');
  desk.showYours([[1830, null, 'PLL T'], ...before], 21_070, averages);
  desk.showSplits([['Recognizing', 700, 700], ['Turning', 1130, 0]]);
  await picture('timer-practice');
  await asked();
});

test('sessions', async () => {
  await open();
  desk.showYours([[24_310], [31_050]], null);
  await desk.tap(...PLACE.timer);
  await desk.tap(...TIMER.times);
  await desk.tap(SESSION[0] + 166, SESSION[1]);
  await asked({ SetSession: { revision: 41, index: 1 } });
  await desk.tap(...NEW_SESSION);
  assert.equal(desk.asked.at(-1), 'NewSession');
  const names = Array.from({ length: 60 }, (_, i) => ({ ...named([`One-handed, every evening ${100 + i}`])[0], note: '9 times' }));
  desk.change('Sessions', { rows: names, chosen: 30 });
  desk.showYours([[41_000]], null, { session: 7, name: names[30].name });
  await picture('times-of-one-of-many-sessions');
  for (let i = 0; i < 9; i++) await desk.drag([760, 60], [140, 60]);
  await picture('times-last-session');
  await desk.tap(...PLACE.timer);
  await picture('timer-with-a-long-session');
  assert.equal(desk.asked.length, 2);
});

test('what connects is said for a moment, and shown for good', async () => {
  await open();
  desk.connect([true, false]);
  await picture('news-mat');
  await desk.tap(...WORD);
  await picture('timer-after-a-tap-on-the-news');
  await desk.tap(...PLACE.home);
  desk.connect([true, false], ['GAN i Carry 4', 100]);
  await picture('news-cube');
  await desk.settle(4200);
  await picture('signs');
  desk.connect([true, true], ['GAN i Carry 4', 9]);
  await picture('news-second-mat');
  await desk.settle(4200);
  desk.show({ mock: true });
  await picture('signs-battery-low-of-the-mock');
  await asked();
});

test('the machine copies the cube in a hand', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.puppet);
  await picture('puppet-without-a-cube');
  await desk.tap(...RACE.main);
  await asked();
  desk.showPuppet({});
  await picture('puppet');
  await desk.tap(...RACE.main);
  await asked({ Choose: 'Puppet' });
  desk.showPuppet({ is_on: true, inside: F.map((from) => MIXED[from]), behind: 3 });
  desk.show({ mode: 'Turning', ring: 'white', title: 'Turning', detail: 'Puppet' });
  await desk.settle(600);
  await picture('puppet-behind');
  assert.ok(await changes(async () => {
    desk.showPuppet({ is_on: true, inside: MIXED, behind: 0 });
    await desk.settle(400);
  }));
  await picture('puppet-alike');
  await desk.tap(...RACE.main);
  await asked({ Choose: 'Puppet' }, 'Stop');
});

test('the machine repeats one’s own solve', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.yourself);
  await picture('yourself-without-one');
  await desk.tap(...YOURSELF.watch);
  await asked();
  desk.showYourself({});
  await picture('yourself');
  await desk.tap(...YOURSELF.watch);
  await asked({ Choose: { Yourself: ['Real', 3] } });
  await desk.tap(...YOURSELF.slow);
  await desk.tap(...YOURSELF.fast);
  await asked(...['Real', 'Slow', 'Double'].map((pace) => ({ Choose: { Yourself: [pace, 3] } })));
  desk.showYourself({ took_ms: 19_870, ms: 754_320, near: 'Tenths', turns: 1048 });
  await picture('yourself-took-longer');
  // From the times as well.
  desk.showYours([[20_334], [18_420], [17_000]]);
  await desk.tap(...PLACE.timer);
  await desk.tap(...TIMER.times);
  await picture('times-one-to-watch');
  desk.asked = [];
  await desk.tap(592, 348);
  await asked({ PickTime: 2 });
  desk.showYourself({ id: 2 });
  await picture('yourself-picked');
});

test('a duel with two fingers', async () => {
  await open({ clock: { minute: 700, twelve: false } });
  await desk.tap(...PLACE.play);
  await picture('play-with-everything');
  await desk.tap(...PLAY.duel);
  await picture('duel');
  await desk.tap(...DUEL.main);
  await asked({ Choose: 'Duel' });
  desk.showDuel({ phase: 'Scramble' });
  desk.show({ mode: 'Turning', ring: 'white', title: 'Turning', detail: 'Scramble', steps: 20, steps_done: 5 });
  await picture('duel-first-cube');
  desk.show(READY);
  desk.showDuel({ phase: 'Swap' });
  await desk.settle(500);
  await picture('duel-other-cube');
  await desk.tap(...DUEL.main);
  await asked({ Choose: 'Duel' }, { Choose: 'SecondCube' });
  desk.showDuel({ phase: 'Ready' });
  desk.show({ mode: 'Blocked', ring: 'blue', title: 'The lid is open', detail: '' });
  await desk.settle(500);
  await picture('duel-ready');
  desk.asked = [];

  const [left, right] = [[1, ...DUEL.left], [2, ...DUEL.right]];
  await desk.fingers(left);
  await desk.settle(300);
  await desk.fingers(left, right);
  await desk.settle(250);
  await picture('duel-holding');
  await desk.settle(400);
  await desk.fingers(right);
  await desk.fingers();
  await asked(...[0, 1].map((side) => ({ Clock: { running: true, ago_ms: 0, side } })));
  await desk.settle(1500);
  await picture('duel-running');
  // Anywhere in one's own half.
  await desk.fingers([3, 700, 420]);
  await desk.fingers();
  await desk.settle(200);
  const [, , stopped, time] = desk.asked;
  assert.deepEqual(stopped, { Clock: { running: false, ago_ms: 0, side: 1 } });
  assert.ok(time.ByHand.side === 1 && time.ByHand.ms > 1400, JSON.stringify(time));
  desk.showDuel({ phase: 'Done', winner: 1, scramble: "R2 U' F2 D L2 B2 R' U2 F L' D2 B' R U F' D2 L B2 U' R2" }, { ms: 19_870 }, { ms: 18_420, wins: 1 });
  await desk.settle(500);
  await picture('duel-done');
  await desk.tap(...DUEL.side);
  assert.deepEqual(desk.asked.at(-1), 'LeaveDuel');
});

test('a duel with other clocks and long names', async () => {
  await open();
  desk.showDuel({ phase: null });
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.duel);
  await picture('duel-round-lost');
  const [first, second] = [{ player: 'Bartholomew Featherstonehaugh', wins: 12 }, { player: 'W'.repeat(32), wins: 65_535 }];
  desk.showDuel({ phase: 'Swap', note: 'That is still the first cube, which is for Bartholomew Featherstonehaugh. Put the other one in.' }, first, second);
  await picture('duel-long-note');
  desk.showDuel({ phase: 'Swap' }, first, second);
  await picture('duel-long-names');
  desk.showDuel({}, { ...first, running_ms: 754_320, clock: 'Mat 1' }, { ...second, ms: 65_430, clock: 'Smart cube', near: 'Tenths' });
  await picture('duel-other-clocks');
  assert.equal(await changes(() => desk.tap(...DUEL.side)), true, 'the clock counts on');
  await asked();
});

test('a race with one cube', async () => {
  await open();
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.race);
  desk.showRace({ won: [true, false, true, true, false, false, true, true, false, true] });
  await picture('race');
  await desk.tap(...RACE.easy);
  await asked({ SetRace: { level: 'Easy', two_cubes: false } });
  await desk.tap(...RACE.pad);
  await picture('race-too-early');
  await desk.tap(...RACE.main);
  assert.deepEqual(desk.asked.at(-1), { Choose: 'Race' });
  desk.showRace({}, { phase: 'Machine' });
  desk.show({ mode: 'Turning', ring: 'white', title: 'Even, 23.2\u{a0}s', detail: 'The machine goes first', steps: 19, steps_done: 7, time_ms: 9000, counting: true, can_skip: true });
  await desk.settle(500);
  await picture('running-race');
  await desk.tap(...RACE.skip);
  assert.equal(desk.asked.at(-1), 'Skip');
  desk.showRace({}, { phase: 'Ready' });
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid', detail: '', steps: 0, time_ms: 1420, counting: false, can_skip: false });
  await desk.settle(600);
  await picture('race-your-turn');
  await desk.finger(true, RACE.pad);
  await desk.settle(300);
  await picture('race-hold');
  await desk.settle(400);
  await picture('race-armed');
  await desk.finger(false, RACE.pad);
  assert.deepEqual(desk.asked.at(-1), { Clock: { running: true, ago_ms: 0, side: null } });
  desk.showRace({}, { phase: 'Going', clock_ms: 50 });
  await desk.settle(1500);
  await picture('race-going');
  await desk.tap(...RACE.pad);
  desk.showRace({ won: [true] }, { phase: 'Done', result: { ms: 22_109, won: true, even_ms: 22_272 } });
  await picture('race-won');
});

test('a race with two cubes', async () => {
  await open();
  desk.showRace({ two_cubes: true });
  await desk.tap(...PLACE.play);
  await desk.tap(...PLAY.race);
  await picture('race-two-cubes');
  desk.showRace({}, { phase: 'Swap' });
  await desk.settle(600);
  await picture('race-swap');
  await desk.tap(...RACE.main);
  await asked({ Choose: 'OtherCube' });
  desk.showRace({}, { phase: 'Ready', limited: true });
  await picture('race-limited');
  desk.showRace({}, { phase: 'Done', result: { ms: 22_109, won: true, even_ms: null } });
  desk.show({ mode: 'Turning', ring: 'white', title: 'Turning', detail: 'Race' });
  await desk.settle(600);
  await picture('race-machine-still-turns');
  await desk.tap(...RACE.side);
  await desk.tap(...RACE.main);
  await asked({ Choose: 'OtherCube' }, 'Stop', { Choose: 'Race' });
  const note = 'That is still the scrambled cube, which is yours. Put your other one in, and tap once again now.';
  desk.showRace({ levels_ms: [905_000, 4_294_967_295, 4_294_967_295, 1900] }, { phase: 'Swap', note, rival_ms: 4_294_967_295 });
  desk.show({ mode: 'Ready' });
  await desk.settle(600);
  await picture('race-worst');
});

test('the timer works at a small size, and without the Pi', async () => {
  await open({}, { width: 390 });
  await desk.tap(...PLACE.timer);
  desk.plug(false);
  await desk.settle(4000);
  await solve(1200);
  await picture('timer-without-the-pi');
  desk.plug(true);
  for (let i = 0; i < 100 && desk.asked.length === 0; i++) await desk.settle(50);
  assert.equal(desk.asked[0].ByHand.number, 1);
});

test('your times', async () => {
  await open();
  await desk.tap(...PLACE.timer);
  desk.showYours([[24_310, 1420], [31_050], [62_400], [28_000], [3_599_990, 65_000], [22_220]], 30_120, { average_of_12_ms: 31_000 });
  await picture('timer-with-times');
  await desk.tap(...TIMER.times);
  await picture('times');
  await desk.drag([300, 400], [300, 220]);
  await picture('times-scrolled');
  await desk.drag([300, 220], [300, 420]);
  await desk.tap(DELETE[0], DELETE[1] + 108);
  await asked({ Keep: { id: 5, keep: false } });
  await picture('times-deleted');
  desk.showYours([[24_310, 1420], [62_400], [28_000], [3_599_990, 65_000], [22_220]]);
  const rows = desk.lists.Times.rows;
  assert.equal(rows.length, 5);
  await desk.settle(300);
  await desk.tap(DELETE[0], DELETE[1] + 108);
  await asked({ Keep: { id: 5, keep: false } }, { Keep: { id: 5, keep: true } });
  desk.showYours([]);
  await picture('times-none');
});

test('a long list stays quick to scroll', async () => {
  await open();
  await desk.tap(...PLACE.timer);
  desk.showYours(Array.from({ length: 2500 }, (_, i) => [20_000 + i]), 21_000);
  await desk.tap(...TIMER.times);
  await desk.settle(300);
  const before = desk.wants;
  for (let i = 0; i < 6; i++) await desk.drag([300, 410], [300, 200]);
  await picture('times-far-down');
  const wants = desk.wants - before;
  assert.ok(wants >= 2 && wants < 20, `${wants} times`);
  assert.equal(await changes(() => desk.settle(700)), false, 'nothing is missing');
});

test('a button shows that it is touched', async () => {
  await open();
  const before = await desk.pixels();
  await desk.page.mouse.move(20 + HOME.settings[0], 20 + HOME.settings[1]);
  await desk.page.mouse.down();
  await desk.settle(300);
  await picture('home-touched');
  assert.ok(!before.equals(await desk.pixels()));
  // Lifting elsewhere is a way out.
  await desk.page.mouse.move(20 + HOME.settings[0], 260, { steps: 5 });
  await desk.settle(300);
  await desk.page.mouse.up();
  await desk.settle(300);
  await picture('home-untouched');
  assert.ok(before.equals(await desk.pixels()));
});

test('in a hidden tab it keeps in touch', async () => {
  await open();
  await desk.page.evaluate(() => (globalThis.requestAnimationFrame = () => 0));
  await heartbeats();
});

test('it can be taken off the page and put back', async () => {
  await open();
  const result = await desk.page.evaluate(async () => {
    const { default: createScreen } = await import('/screen.js');
    globalThis.screenPart.destroy();
    globalThis.screenPart.destroy();
    globalThis.screenPart.receive(new Uint8Array([1, 0]));
    const canvas = document.querySelector('canvas');
    let sent = 0;
    const [one, two] = await Promise.all([
      createScreen({ canvas, send: () => sent++ }),
      createScreen({ canvas: document.createElement('canvas'), send: () => sent++ }),
    ]);
    one.destroy();
    two.destroy();
    return { sent, style: canvas.getAttribute('style') };
  });
  assert.equal(result.sent, 2);
  assert.doesNotMatch(result.style, /touch-action|filter/);
});
