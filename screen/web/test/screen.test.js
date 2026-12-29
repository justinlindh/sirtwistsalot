// Drives the built touchscreen through every page. `make screen-test` runs it, and leaves a picture of each
// page in target/screen/shots.
import assert from 'node:assert/strict';
import { after, afterEach, before, test } from 'node:test';

import { MIXED, PATTERNS, start } from './pi.js';

/** Where to touch, in the screen's pixels. */
const HOME = { solve: [180, 410], scramble: [480, 410], more: [700, 410] };
const MORE = { patterns: [300, 160], speed: [620, 160], times: [300, 370], connect: [620, 370] };
const BACK = [60, 60];
const CANCEL = [180, 410];
const STOP = [640, 410];
const OK = [230, 410];
const FIRST = [300, 124];
const TIPS = { claw: [620, 190], corner: [620, 380] };
const CONFIRM = [340, 410];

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

/** Waits for the beginning of the bright half of a blink. */
async function bright() {
  let dark = false;
  for (let i = 0; i < 40; i++) {
    const now = (await desk.pixels())[(110 * 800 + 20) * 4 + 2] > 200;
    if (now && dark) return;
    dark ||= !now;
    await desk.settle(40);
  }
  assert.fail('it does not blink');
}

async function picture(name) {
  await desk.shot(name);
  await handleIsClear(name);
}

test('it greets the Pi and keeps in touch', async () => {
  await open();
  assert.deepEqual([desk.hello.protocol, desk.hello.chip], [2, 0]);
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

test('a machine that shuts down without a last word', async () => {
  await open({}, { clock: true });
  desk.runs = false;
  desk.progress('ShuttingDown');
  await desk.settle();
  await desk.page.clock.runFor(121_000);
  await picture('shutting-down-slow');
});

test('silence after the program ran, and another version', async () => {
  await open();
  desk.plug(false);
  assert.ok(await changes(() => desk.settle(4000)));
  await picture('silent');
  desk.plug(true);
  assert.ok(await changes(() => desk.settle(2500)));
  await picture('back-after-silence');
  desk.protocol = 3;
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

test('solve waits for Start, runs, and can be stopped', async () => {
  await open();
  await desk.tap(...HOME.solve);
  await asked({ Choose: 'Solve' });
  desk.show({ mode: 'Waiting', ring: 'blue_blink', title: 'Press Start', detail: 'Solve', waiting_ms: 28_000 });
  await desk.settle(500);
  await bright();
  await picture('waiting');
  assert.ok(await changes(() => desk.settle(1100)), 'the seconds count down');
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

test('cancel drops a choice, also at a small size', async () => {
  await open({}, { width: 390 });
  await desk.tap(...HOME.scramble);
  await asked({ Choose: 'Scramble' });
  desk.show({ mode: 'Waiting', ring: 'blue_blink', title: 'Press Start', detail: 'Cube in a cube in a cube', waiting_ms: 9000 });
  await desk.settle(600);
  await bright();
  await picture('waiting-long-name');
  await desk.tap(...CANCEL);
  await asked({ Choose: 'Scramble' }, 'Cancel');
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

  assert.equal(await changes(() => desk.tap(...TIPS.claw)), false, 'the fitted tips ask nothing');
  await desk.tap(...TIPS.corner);
  await picture('tips-corner');
  await desk.tap(...BACK);
  await desk.tap(...TIPS.corner);
  await desk.tap(...CONFIRM);
  await asked({ SetSpeed: { revision: 40, index: 0 } }, { SetTips: 'corner' });
  desk.show({ tips: 'corner', speed: null });
  await picture('speed-and-corner-tips');
  await desk.tap(...TIPS.claw);
  await picture('tips-claw');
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

test('it dims, and the waking touch does nothing else', async () => {
  await open({}, { clock: true });
  const filter = () => desk.page.evaluate(() => document.querySelector('canvas').style.filter);
  assert.equal(await filter(), '');
  await desk.page.clock.fastForward(5 * 60_000 + 1000);
  assert.notEqual(await filter(), '');
  desk.greet();
  // Home comes back when this arrives, and ignores touches for a moment after.
  await desk.settle();
  await desk.page.clock.runFor(1000);
  await desk.tap(...HOME.solve);
  await desk.page.clock.runFor(200);
  assert.equal(await filter(), '');
  await asked();
  await desk.tap(...HOME.solve);
  await asked({ Choose: 'Solve' });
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
