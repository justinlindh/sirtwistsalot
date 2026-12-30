import AxeBuilder from '@axe-core/playwright';
import { cubeMatches, expect, open, openUp, tapStart, test } from './fixture.ts';

test('says so when the connection is lost, and catches up afterwards', async ({ page, standIn }) => {
  standIn.setDown(true);
  await expect(page.getByRole('alert')).toContainText('No connection to the machine');
  await expect(page.getByRole('status').filter({ hasText: 'Not connected' })).toBeVisible();
  await expect(page.locator('main')).toHaveAttribute('inert');
  // What happens in the meantime can't be seen, and must be right as soon as it can.
  tapStart(standIn);
  await expect.poll(() => standIn.machine.state().run === null && standIn.machine.state().cube !== null, { timeout: 15_000 }).toBe(true);
  standIn.setDown(false);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.getByRole('status').filter({ hasText: 'Solved' })).toBeVisible();
  await expect(page.locator('main')).not.toHaveAttribute('inert');
  await cubeMatches(page, standIn);
});

test('shows the newest cube after being hidden', async ({ page, standIn }) => {
  const hide = (hidden: boolean) =>
    page.evaluate((h) => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => h });
      document.dispatchEvent(new Event('visibilitychange'));
    }, hidden);
  await expect(page.getByTestId('cube')).toHaveAttribute('data-drawing', 'false');
  await hide(true);
  tapStart(standIn);
  await expect.poll(() => standIn.machine.state().run === null && standIn.machine.state().cube !== null, { timeout: 15_000 }).toBe(true);
  await hide(false);
  await cubeMatches(page, standIn);
});

test('the 3D cube stops drawing when nothing changes, and follows a drag', async ({ page, standIn }) => {
  standIn.machine.read();
  await cubeMatches(page, standIn);
  const cube = page.getByTestId('cube');
  const before = await cube.getAttribute('data-frames');
  await page.waitForTimeout(500);
  expect(await cube.getAttribute('data-frames')).toBe(before);
  const grab = page.getByRole('group', { name: /The cube, live/ });
  await grab.scrollIntoViewIfNeeded();
  const box = (await grab.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 3);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 60, box.y + box.height / 3 + 10, { steps: 4 });
  await page.mouse.up();
  expect(Number(await cube.getAttribute('data-frames'))).toBeGreaterThan(Number(before));
});

test('turns the 3D cube with a finger without scrolling the page', async ({ page, isMobile }) => {
  test.skip(!isMobile, 'needs a touch screen');
  const grab = page.getByRole('group', { name: /The cube, not read yet/ });
  await grab.scrollIntoViewIfNeeded();
  const box = (await grab.boundingBox())!;
  const cube = page.getByTestId('cube');
  const before = [Number(await cube.getAttribute('data-frames')), await page.evaluate(() => scrollY)] as const;
  const touch = await page.context().newCDPSession(page);
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await touch.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  for (let n = 1; n <= 6; n++) {
    await touch.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: x + n * 4, y: y - n * 12 }] });
  }
  await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await expect.poll(async () => Number(await cube.getAttribute('data-frames'))).toBeGreaterThan(before[0]);
  expect(await page.evaluate(() => scrollY)).toBe(before[1]);
});

test('jumps from turn to turn when less motion is asked for', async ({ page, standIn }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const frames = async () => Number(await page.getByTestId('cube').getAttribute('data-frames'));
  const before = await frames();
  tapStart(standIn);
  await expect(page.getByRole('status').filter({ hasText: 'Solved' })).toBeVisible();
  await cubeMatches(page, standIn);
  // One picture for each turn, and at most a few more for the reading and the layout.
  const turns = standIn.machine.runs[0]!.steps.length;
  expect((await frames()) - before).toBeLessThanOrEqual(turns + 5);
});

test.describe('without WebGL', () => {
  test('shows the cube unfolded instead', async ({ page, standIn }) => {
    await page.addInitScript(() => {
      const get = HTMLCanvasElement.prototype.getContext;
      HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement, kind: string, ...rest: unknown[]) {
        return kind.startsWith('webgl') ? null : (get as (...a: unknown[]) => unknown).call(this, kind, ...rest);
      } as typeof get;
    });
    await page.reload();
    standIn.machine.read();
    await expect(page.getByRole('img', { name: 'The cube, live' })).toBeVisible();
  });
});

test('holding START on the mock scrambles, and a tap solves', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'MOCK' }).click();
  const start = page.getByRole('button', { name: 'START' });
  const box = (await start.boundingBox())!;
  await page.mouse.move(box.x + 40, box.y + 40);
  await page.mouse.down();
  await expect(page.locator('header [data-ring]')).toHaveAttribute('data-ring', 'purple');
  // Letting go somewhere else still counts.
  await page.mouse.move(box.x + 200, box.y - 100);
  await page.mouse.up();
  await expect.poll(() => standIn.machine.state().run?.action.kind).toBe('scramble');
  await expect.poll(() => standIn.machine.state().run, { timeout: 12_000 }).toBeNull();
  await start.focus();
  await page.keyboard.press(' ');
  await expect.poll(() => standIn.machine.state().run?.action.kind).toBe('solve');
  expect(standIn.machine.state().machine.inputs.start_pressed).toBe(false);
});

test('even a very quick press of START lasts long enough to count', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'MOCK' }).click();
  const presses: { pressed: boolean; at: number }[] = [];
  page.on('request', (r) => {
    if (r.url().endsWith('/api/mock/actions')) presses.push({ pressed: (r.postDataJSON() as { pressed: boolean }).pressed, at: performance.now() });
  });
  await page.getByRole('button', { name: 'START' }).press('Enter');
  await expect.poll(() => presses.length).toBe(2);
  expect(presses.map((p) => p.pressed)).toEqual([true, false]);
  expect(presses[1]!.at - presses[0]!.at).toBeGreaterThan(70);
  await expect.poll(() => standIn.machine.state().run?.action.kind).toBe('solve');
});

test('losing the window releases START', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'MOCK' }).click();
  await page.getByRole('button', { name: 'START' }).focus();
  await page.keyboard.down('Enter');
  await expect.poll(() => standIn.machine.state().machine.inputs.start_pressed).toBe(true);
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await expect.poll(() => standIn.machine.state().machine.inputs.start_pressed).toBe(false);
});

test('the demo shows a solve with one click', async ({ page, standIn }) => {
  openUp(standIn);
  standIn.machine.mock({ kind: 'take_cube' });
  await page.getByRole('button', { name: 'Play the demo' }).click();
  await expect(page.getByText(/^Turning [1-9]/)).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Solved' })).toBeVisible();
});

test('changes a setting, asks before a risky one, and restores the version before', async ({ page, standIn }) => {
  const now = () => standIn.machine.getSettings().values;
  await open(page, 'Tune');
  const budget = page.getByLabel('Search time, ms');
  await budget.fill('9');
  await expect(page.getByText('Must be from 10 to 5,000.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled();
  await budget.fill('250');
  await page.getByLabel('Turn opposite faces together').check();
  await expect(page.getByText('2 unsaved changes')).toBeVisible();
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  expect(now()['solver.budget_ms']).toBe(120);
  await expect(page.getByText(/Two motors pull current at once/)).toBeVisible();
  await page.getByRole('button', { name: 'Save anyway' }).click();
  await expect(page.getByText('Saved.')).toBeVisible();
  expect(now()).toMatchObject({ 'solver.budget_ms': 250, 'motion.pair_opposite': true });
  await page.getByRole('button', { name: /^Restore the version/ }).first().click();
  await expect(budget).toHaveValue('120');
  expect(now()).toMatchObject({ 'solver.budget_ms': 120, 'motion.pair_opposite': false });
});

test('keeps unsaved edits when someone else saves', async ({ page, standIn }) => {
  await open(page, 'Tune');
  await page.getByLabel('Search time, ms').fill('300');
  const theirs = structuredClone(standIn.machine.getSettings());
  theirs.values['run.retries'] = 4;
  standIn.machine.saveSettings(theirs);
  await expect(page.getByLabel('Retries')).toHaveValue('4');
  await expect(page.getByLabel('Search time, ms')).toHaveValue('300');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect.poll(() => standIn.machine.getSettings().values).toMatchObject({ 'run.retries': 4, 'solver.budget_ms': 300 });
});

test('copies a profile and uses it', async ({ page, standIn }) => {
  await open(page, 'Tune');
  await expect(page.getByLabel('Top speed')).toBeDisabled();
  await page.getByRole('button', { name: 'Copy', exact: true }).click();
  await page.getByLabel('Name', { exact: true }).fill('Mine');
  await page.getByLabel('Top speed').fill('360');
  await expect(page.getByText('Quarter turn 347 ms')).toBeVisible();
  await expect(page.getByText('With an overshoot of 3.5° and a return of 3.5°, as measured for the fitted tips.')).toBeVisible();
  await page.getByLabel('Overshoot').fill('5');
  await expect(page.getByText('With an overshoot of 5° and a return of 5°, from this profile.')).toBeVisible();
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect.poll(() => standIn.machine.getSettings().values['motion.profile']).toBe('Mine');
  expect(standIn.machine.getSettings().profiles.at(-1)).toMatchObject({ name: 'Mine', speed: 360, builtin: false });
});

test('corrects a sticker that was misread', async ({ page, standIn }) => {
  standIn.machine.mock({ kind: 'fault', fault: { kind: 'misread_sticker', index: 2 }, on: true });
  await open(page, 'Cameras');
  await expect(page.getByText('Nothing has been read yet.', { exact: false })).toBeVisible();
  await page.getByRole('button', { name: 'Read now' }).click();
  await page.getByRole('button', { name: /^Up 3, .*marked/ }).click();
  await expect(page.getByText('41% sure.')).toBeVisible();
  // The regions are drawn over the picture itself, whatever its shape.
  const picture = page.getByRole('img', { name: /^Top camera/ });
  const [a, b] = [await picture.boundingBox(), await picture.locator('xpath=../*[local-name()="svg"]').boundingBox()];
  expect(a!.width / a!.height).toBeCloseTo(16 / 9, 1);
  expect(Math.abs(a!.height - b!.height) + Math.abs(a!.width - b!.width)).toBeLessThan(2);
  const right = { U: 'White', R: 'Red', F: 'Green', D: 'Yellow', L: 'Orange', B: 'Blue' }[standIn.machine.trueCube![2]!]!;
  await page.getByRole('button', { name: right, exact: true }).click();
  await expect(page.getByText('Set by you.')).toBeVisible();
  expect(standIn.machine.state().cube).toBe(standIn.machine.trueCube);
  await expect(page.getByText(/possible cube/)).toHaveCount(0);
});

test.describe('calibration', () => {
  test.use({ options: { fresh: true, speed: 4 } });
  test('walks through the cutoffs and the directions', async ({ page, standIn }) => {
    await open(page, 'Calibrate');
    await expect(page.getByRole('button', { name: 'Start Speed' })).toBeDisabled();
    await expect(page.getByText('Steps 1 to 3 come first.')).toBeVisible();
    await page.getByRole('button', { name: 'Start Cutoffs' }).click();
    const step = page.getByRole('region', { name: 'Cutoffs, in progress' });
    await expect(step).toContainText('Take the cube out.');
    const m = standIn.machine;
    m.mock({ kind: 'lever', closed: true });
    m.mock({ kind: 'lid', closed: true });
    await expect(step).toContainText('Open the lid.');
    for (const closed of [false, true]) m.mock({ kind: 'lid', closed });
    for (const closed of [false, true]) m.mock({ kind: 'lever', closed });
    for (const tripped of [true, false]) m.mock({ kind: 'heat', tripped });
    await expect(page.getByText('All three seen')).toBeVisible();

    await page.getByRole('button', { name: 'Start Directions' }).click();
    for (const motor of ['Right', 'Back', 'Left', 'Front', 'Up', 'Down']) {
      await expect(page.getByText(`The ${motor} motor is turning slowly.`)).toBeVisible();
      await page.getByRole('button', { name: motor === 'Left' ? 'Counterclockwise' : 'Clockwise', exact: true }).click();
    }
    await expect(page.getByText('Some motors flipped')).toBeVisible();
  });

  test('moves a corner by dragging and by keyboard', async ({ page, standIn }) => {
    await open(page, 'Calibrate');
    await page.getByRole('button', { name: 'Start Cameras' }).click();
    const handle = page.getByRole('button', { name: 'Up, corner 1.' });
    await handle.scrollIntoViewIfNeeded();
    const corner = () => standIn.machine.state().calibration.active!.corners![0]![0]!;
    const start = [...corner()];
    const box = (await handle.boundingBox())!;
    await page.mouse.move(box.x + 14, box.y + 14);
    await page.mouse.down();
    await page.mouse.move(box.x + 44, box.y + 34, { steps: 4 });
    await page.mouse.up();
    await expect.poll(() => corner()[0]).toBeGreaterThan(start[0]! + 0.02);
    const dragged = corner()[0];
    await handle.press('ArrowLeft');
    await expect.poll(() => corner()[0]).toBeLessThan(dragged);
    await page.getByRole('button', { name: 'Save corners' }).click();
    await expect(page.getByText('Sharp, corners saved')).toBeVisible();
  });
});

test('keeps the pages used less behind More on a phone', async ({ page, isMobile }) => {
  test.skip(!isMobile, 'all pages fit on a wide screen');
  const menu = page.getByRole('navigation', { name: 'Pages' });
  const more = menu.getByRole('button', { name: 'More' });
  await expect(menu.getByRole('link')).toHaveText(['Machine', 'Times', 'Practice', 'Cube']);
  await more.click();
  await menu.getByRole('link', { name: 'Tune' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Tune' })).toBeVisible();
  await expect(menu.getByRole('link', { name: 'Tune' })).toBeHidden();
  await more.click();
  await page.getByRole('heading', { level: 1 }).click();
  await expect(menu.getByRole('link', { name: 'Tune' })).toBeHidden();
});

test('replays an old run', async ({ page, standIn }) => {
  await open(page, 'History');
  await page.getByText('Done', { exact: true }).first().click();
  await page.getByRole('link', { name: /^Solve/ }).first().click();
  const slider = page.getByRole('slider', { name: 'Place in the run' });
  await page.getByRole('button', { name: 'Next' }).click();
  await expect(slider).toHaveValue('1');
  await slider.press('End');
  const last = standIn.machine.runs.find((r) => r.summary.action.kind === 'solve' && r.summary.outcome === 'done')!;
  await expect(page.getByTestId('cube')).toHaveAttribute('data-cube', last.goal!);
});

test.describe('without any runs', () => {
  test.use({ options: { history: 0 } });
  test('says that the history is empty', async ({ page }) => {
    await expect(page.getByText('Nothing has run yet.')).toBeVisible();
    await open(page, 'History');
    await expect(page.getByText('No runs yet.')).toBeVisible();
  });
});

test('asks before shutting down', async ({ page, standIn }) => {
  await open(page, 'System');
  await page.getByRole('button', { name: 'Shut down Pi' }).click();
  expect(standIn.posts.get('/api/system/shutdown')).toBeUndefined();
  await page.getByRole('button', { name: 'Shut down', exact: true }).click();
  await expect(page.getByText('Shutting down.')).toBeVisible();
  expect(standIn.posts.get('/api/system/shutdown')).toBe(1);
});

test('says what the motor controller needs while it has no program', async ({ page, standIn }) => {
  await open(page, 'System');
  const flash = page.getByRole('button', { name: 'Flash the Pico' });
  await expect(flash).toBeVisible();
  standIn.machine.setPico({ code: 'flashing', message: 'The motor controller is getting its program.', fix: 'That takes a few seconds.' });
  await expect(page.getByText('The motor controller is getting its program.')).toBeVisible();
  const wires = "The motor controller doesn't answer, not even over its debug wires.";
  const fix = "Check that its board has 5 V, and the plug with the three debug wires on the Pico. They come from the Pi's pins 22 (SWCLK), 18 (SWDIO) and 20 (ground). It goes on by itself.";
  standIn.machine.setPico({ code: 'pico_unreachable', message: wires, fix });
  await expect(page.getByText(wires)).toBeVisible();
  await page.screenshot({ path: test.info().outputPath('system.png') });
  await open(page, 'Machine');
  await expect(page.getByText(wires)).toBeVisible();
  await page.screenshot({ path: test.info().outputPath('machine.png') });
  standIn.machine.setPico(null);
  await expect(page.getByText(wires)).toHaveCount(0);
});

test('every page fits its width and passes the accessibility checks', async ({ page, standIn }) => {
  standIn.machine.read();
  await page.getByRole('button', { name: 'MOCK' }).click();
  for (const name of ['Machine', 'Times', 'Practice', 'Cameras', 'Cube', 'Tune', 'Calibrate', 'History', 'Famous solves', 'System']) {
    await open(page, name);
    await expect(page.getByRole('heading', { level: 1 })).toBeAttached();
    await page.waitForTimeout(300);
    const width = page.viewportSize()!.width;
    expect(await page.evaluate(() => document.documentElement.scrollWidth), name).toBeLessThanOrEqual(width);
    const { violations } = await new AxeBuilder({ page }).analyze();
    expect(violations.map((v) => `${name}: ${v.id} ${v.nodes.map((n) => n.target.join(' ')).slice(0, 3).join(' | ')}`)).toEqual([]);
  }
});

test('what to do with a cube stands apart from what to play', async ({ page }) => {
  const games = page.getByRole('group', { name: 'Play' });
  const others = [
    page.getByRole('button', { name: 'Scramble', exact: true }),
    page.getByRole('link', { name: 'Set to…' }),
    page.getByRole('button', { name: 'Pattern' }),
    page.getByRole('button', { name: 'Turn faces' }),
  ];
  for (const width of [360, 390, 768, 1024, 1280, 1600]) {
    await page.setViewportSize({ width, height: 900 });
    const row = await Promise.all(others.map(async (b) => (await b.boundingBox())!));
    // One row, with every word on one line.
    expect(new Set(row.map((b) => Math.round(b.y))).size, `${width}`).toBe(1);
    expect(Math.max(...row.map((b) => b.height)), `${width}`).toBeLessThan(60);
    for (const [i, b] of row.slice(1).entries()) expect(b.x, `${width}`).toBeGreaterThan(row[i]!.x + row[i]!.width);
    const cut = await page.locator('.others .button, .games button').evaluateAll((all) => all.filter((b) => b.scrollWidth > b.clientWidth).length);
    expect(cut, `${width}`).toBe(0);
    const play = (await games.boundingBox())!;
    expect(play.y, `${width}`).toBeGreaterThan(row[0]!.y + row[0]!.height);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${width}`).toBe(true);
  }
  await games.getByRole('button', { name: 'Race it' }).click();
  await expect(page.getByRole('heading', { name: 'Race the machine' })).toBeVisible();
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await games.getByRole('button', { name: 'Duel' }).click();
  await expect(page.getByRole('heading', { name: 'Duel' })).toBeVisible();
});
