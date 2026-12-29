// Drives the built touchscreen through every page. `make screen-test` runs it, and leaves a picture of each
// page in target/screen/shots.
import assert from 'node:assert/strict';
import { after, afterEach, before, test } from 'node:test';

import { HEALTH, MIXED, PATTERNS, start } from './pi.js';

/** Where to touch, in the screen's pixels. */
const HOME = { solve: [180, 410], scramble: [480, 410], more: [700, 410] };
const MORE = { timer: [130, 200], times: [400, 200], patterns: [660, 200], speed: [130, 380], health: [400, 380], connect: [660, 380] };
const TIMER = { pad: [460, 200], race: [240, 410], delete: [460, 410], yours: [680, 410] };
const UNDO = [60, 180];
const SESSION = [70, 240];
const NEWS = [260, 34];
const BACK = [60, 60];
const STOP = [640, 410];
const OK = [230, 410];
const FIRST = [300, 124];
const TIPS = [620, 190];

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

/** The handle hangs over this part. */
async function handleIsClear(name) {
  const pixels = await desk.pixels();
  const color = pixels.subarray(400 * 4, 400 * 4 + 4);
  for (let y = 0; y < 60; y++) {
    for (let x = 400; x < 640; x++) {
      const at = (y * 800 + x) * 4;
      assert.deepEqual(pixels.subarray(at, at + 4), color, `${name} draws at ${x}, ${y}`);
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
  await handleIsClear(name);
}

test('it greets the Pi and keeps in touch', async () => {
  await open();
  assert.deepEqual([desk.hello.protocol, desk.hello.chip], [7, 0]);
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
  desk.protocol = 8;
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

test('scramble works at a small size', async () => {
  await open({}, { width: 390 });
  await desk.tap(...HOME.scramble);
  await asked({ Choose: 'Scramble' });
});

test('patterns scroll and can be picked', async () => {
  await open();
  await desk.tap(...HOME.more);
  await picture('more');
  await desk.tap(...MORE.patterns);
  await picture('patterns');
  await desk.drag([300, 440], [300, 100]);
  await picture('patterns-scrolled');
  await asked();
  await desk.drag([300, 100], [300, 470]);
  await desk.tap(...FIRST);
  await asked({ Choose: { Pattern: { revision: 40, index: 0 } } });

  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lid', detail: '' });
  await desk.settle(600);
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.patterns);
  await picture('patterns-blocked');
  await desk.tap(...FIRST);
  assert.equal(desk.asked.length, 1);
});

test('a list that changes under a finger picks nothing old', async () => {
  await open();
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.patterns);
  await desk.page.mouse.move(20 + FIRST[0], 20 + FIRST[1]);
  await desk.page.mouse.down();
  desk.revision++;
  desk.lists.Patterns = ['Another one', ...PATTERNS];
  desk.sendList('Patterns');
  await desk.settle();
  await desk.page.mouse.up();
  await desk.settle();
  await asked();
  await desk.tap(...FIRST);
  await asked({ Choose: { Pattern: { revision: 41, index: 0 } } });
});

test('speed and tips', async () => {
  await open();
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.speed);
  await picture('speed-and-tips');
  await desk.tap(...FIRST);
  await asked({ SetSpeed: { revision: 40, index: 0 } });
  desk.show({ speed: 0 });
  await desk.drag([300, 440], [300, 120]);
  await picture('speed-scrolled');

  assert.equal(await changes(() => desk.tap(...TIPS)), false, 'the tips are only shown');
  desk.show({ tips: 'corner', speed: null });
  await picture('speed-and-corner-tips');
  await asked({ SetSpeed: { revision: 40, index: 0 } });
});

test('times and the address', async () => {
  await open({ time_ms: 3420, best_ms: 2980, average_of_5_ms: 3777, solves: 128 });
  await desk.tap(...HOME.more);
  await picture('more-with-times');
  await desk.tap(...MORE.times);
  await picture('times');
  desk.show({ time_ms: 125_000, best_ms: 65_000, average_of_5_ms: null, solves: 4_000_000_000 });
  await picture('times-long');
  await desk.tap(...BACK);
  await desk.tap(...MORE.connect);
  await picture('connect');
  desk.address = `http://${'a-very-long-name.'.repeat(5)}home`.slice(0, 96);
  desk.greet();
  await picture('connect-long');
  desk.address = '';
  desk.greet();
  await picture('connect-without');
  await asked();
});

test('a refusal and a missing answer are said', async () => {
  await open();
  desk.answer = { message: 'The Pico is not answering.', fix: 'Check its cable, or turn the machine off and on again.' };
  await desk.tap(...HOME.solve);
  await picture('refused');
  assert.equal(await changes(() => desk.tap(...HOME.scramble)), false, 'the page below is covered');
  await asked({ Choose: 'Solve' });
  await desk.tap(...OK);
  desk.answer = undefined;
  await desk.tap(...HOME.solve);
  await desk.settle(500);
  await picture('asking');
  await desk.settle(1700);
  await picture('no-answer');
  await desk.settle(1500);
  assert.equal(desk.asked.length, 2, 'it does not try again');
  await desk.tap(...OK);
  await picture('dismissed');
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
  await open({ average_of_5_ms: 1420 });
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.timer);
  await picture('timer');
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
  await desk.finger(true, TIMER.race);
  await desk.finger(false, TIMER.race);
  for (let i = 0; i < 50 && desk.asked.length === 0; i++) await desk.settle(50);
  const { ms, number } = desk.asked[0].ByHand;
  assert.ok(number === 1 && ms > 1000 && ms < 5000, `${ms} ms`);
  desk.showYours([[ms], [30_000]], 26_000);
  await picture('timer-solved');
  await desk.tap(...TIMER.delete);
  await picture('timer-deleted');
  assert.deepEqual(desk.asked.at(-1), { Keep: { id: 2, keep: false } });
  await desk.tap(...TIMER.delete);
  assert.deepEqual(desk.asked.at(-1), { Keep: { id: 2, keep: true } });
  assert.equal(desk.asked.length, 3);
});

test('the timer shows the averages, and the bars of a time from elsewhere', async () => {
  await open({ average_of_5_ms: 1420 });
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.timer);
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
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.timer);
  await desk.tap(...SESSION);
  await picture('sessions');
  await desk.tap(...FIRST);
  await asked({ SetSession: { revision: 40, index: 0 } });
  await picture('timer-after-a-session');
  desk.revision++;
  desk.lists.Sessions = [...Array.from({ length: 40 }, (_, i) => `One-handed, every evening ${100 + i}`), 'New session'];
  desk.sendList('Sessions');
  desk.showYours([[41_000]], null, { session: 7, entry: 30 });
  await picture('timer-with-a-long-session');
  await desk.tap(...SESSION);
  await picture('sessions-many');
  await desk.drag([300, 440], [300, 20]);
  await desk.drag([300, 440], [300, 20]);
  await picture('sessions-end');
  await desk.tap(...BACK);
  await asked({ SetSession: { revision: 40, index: 0 } });
});

test('what connects is said for a moment, and shown for good', async () => {
  await open();
  desk.connect([true, false]);
  await picture('news-mat');
  await desk.tap(...NEWS);
  await picture('news-tapped');
  await desk.tap(...TIMER.pad);
  desk.connect([true, false], ['GAN i Carry 4', 100]);
  await picture('news-cube');
  await desk.settle(4200);
  await picture('signs');
  desk.connect([true, true], ['GAN i Carry 4', 9]);
  await picture('news-second-mat');
  await desk.settle(4200);
  await picture('signs-battery-low');
  desk.show({ mock: true });
  await desk.tap(...BACK);
  await desk.tap(...BACK);
  await picture('signs-on-home-of-the-mock');
  await asked();
});

test('a race', async () => {
  await open({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid' });
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.timer);
  await picture('timer-with-the-lid-open');
  assert.equal(await changes(() => desk.tap(...TIMER.race)), false);
  desk.show({ mode: 'Ready', ring: 'blue', title: 'Ready' });
  await desk.settle(600);
  await desk.tap(...TIMER.race);
  await asked({ Choose: 'Race' });
  desk.show({ mode: 'Turning', ring: 'white', title: 'Turning', detail: "Race: the machine's turn", steps: 19, steps_done: 7, time_ms: 900, counting: true, race: 'Machine' });
  await picture('race-running');
  desk.show({ mode: 'Done', ring: 'blue', title: 'Done', steps: 0, time_ms: 1420, counting: false, race: { Yours: { machine_ms: 1420 } } });
  await desk.settle(600);
  await picture('race-your-turn');
  desk.show({ mode: 'Blocked', ring: 'dark', title: 'Close the lever and the lid' });
  await desk.settle(600);
  await solve(1500);
  await picture('race-over');
  await asked({ Choose: 'Race' }, { ByHand: desk.asked[1].ByHand });
});

test('the timer works at a small size, and without the Pi', async () => {
  await open({}, { width: 390 });
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.timer);
  desk.plug(false);
  await desk.settle(4000);
  await solve(1200);
  await picture('timer-without-the-pi');
  desk.plug(true);
  for (let i = 0; i < 100 && desk.asked.length === 0; i++) await desk.settle(50);
  assert.equal(desk.asked[0].ByHand.number, 1);
});

test('your times', async () => {
  await open({ time_ms: 3420, best_ms: 1420, average_of_5_ms: 1777, solves: 128 });
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.timer);
  desk.showYours([[24_310, 1420], [31_050], [62_400], [28_000], [3_599_990, 65_000], [22_220]], 30_120);
  await picture('timer-with-times');
  await desk.tap(...TIMER.yours);
  await picture('yours');
  await desk.drag([300, 440], [300, 200]);
  await picture('yours-scrolled');
  await desk.drag([300, 200], [300, 470]);
  await desk.tap(700, 290);
  await asked({ Keep: { id: 5, keep: false } });
  desk.showYours([[24_310, 1420], [62_400], [28_000]]);
  await picture('yours-deleted');
  await desk.tap(...UNDO);
  await asked({ Keep: { id: 5, keep: false } }, { Keep: { id: 5, keep: true } });
  desk.showYours([]);
  await picture('yours-none');
});

test('how the machine is', async () => {
  await open();
  await desk.tap(...HOME.more);
  await desk.tap(...MORE.health);
  await picture('health');
  desk.health = { ...HEALTH, controller: 'Missing', top_camera: false, lower_camera: false, low_power: true, temperature_c: 85, free_mb: 230 };
  desk.address = `http://${'a-very-long-name.'.repeat(5)}home`.slice(0, 96);
  desk.greet();
  await picture('health-bad');
  desk.health = { ...HEALTH, loop_closed: false, motor_mv: 0, temperature_c: null, runs: 4_294_967_295, turns: 4_294_967_295, version: 'x'.repeat(32) };
  desk.address = '';
  desk.greet();
  await picture('health-with-the-lid-open');
  await desk.tap(...BACK);
  await picture('more-with-health');
  await asked();
});

test('a button shows that it is touched', async () => {
  await open();
  const before = await desk.pixels();
  await desk.page.mouse.move(20 + HOME.more[0], 20 + HOME.more[1]);
  await desk.page.mouse.down();
  await desk.settle(300);
  await picture('home-touched');
  assert.ok(!before.equals(await desk.pixels()));
  // Lifting elsewhere is a way out.
  await desk.page.mouse.move(20 + HOME.more[0], 120, { steps: 5 });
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
