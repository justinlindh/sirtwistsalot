import { cubeMatches, expect, open, openUp, test } from './fixture.ts';

type Page = import('@playwright/test').Page;

const lines = (page: Page) => page.getByRole('list', { name: 'Solves' }).getByRole('link');
const cube = (page: Page) => page.getByTestId('cube');
const showAll = async (page: Page, isMobile: boolean) => {
  if (isMobile) await page.getByRole('link', { name: 'All solves' }).click();
};

test('looks at the library in five ways', async ({ page, isMobile }) => {
  await open(page, 'Famous solves');
  await expect(lines(page)).toHaveCount(15);
  await expect(lines(page).first()).toContainText('2023');
  await page.getByText('Years', { exact: true }).click();
  if (isMobile) await page.getByLabel('Years', { exact: true }).last().selectOption('2006 (2)');
  else await page.getByRole('list', { name: 'Years' }).getByRole('button', { name: /^2006/ }).click();
  await expect(lines(page)).toHaveCount(2);
  await page.getByText('Players', { exact: true }).click();
  // The chosen solve stays, so its player is open.
  await expect(page.getByRole('list', { name: 'Solves' }).locator('[aria-current]')).toContainText('2006');
  await page.getByText('Yours', { exact: true }).click();
  await expect(page.getByText('Nothing here yet.')).toBeVisible();
  await page.getByText('Records', { exact: true }).click();
  await expect(lines(page)).toHaveCount(15);
});

test('marks the solves that can be played, and no others', async ({ page, standIn }) => {
  await open(page, 'Famous solves');
  const sign = page.getByRole('img', { name: 'Can be played' });
  const records = standIn.famous.library().solves.filter((s) => s.record !== null);
  await expect(lines(page).filter({ has: sign })).toHaveCount(records.filter((s) => s.turns !== null).length);
  expect(records.some((s) => s.turns === null)).toBe(true);
  await expect(page.getByRole('list', { name: 'Solves' })).not.toContainText('Turns not here yet');
});

test('opens where it was left', async ({ page, isMobile }) => {
  await open(page, 'Famous solves');
  await page.getByText('Competitions', { exact: true }).click();
  const line = lines(page).nth(1);
  const time = await line.locator('.time').innerText();
  await line.click();
  await expect(page.locator('article .big')).toHaveText(time);
  await open(page, 'Times');
  await open(page, 'Famous solves');
  await expect(page.getByRole('list', { name: 'Solves' }).locator('[aria-current] .time')).toHaveText(time);
  if (isMobile) await expect(page.locator('article')).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole('list', { name: 'Solves' }).locator('[aria-current] .time')).toHaveText(time);
});

test('plays the turns to a solved cube, in the time that they took', async ({ page, standIn }) => {
  const solve = standIn.famous.one('made-up-0')!;
  solve.summary.ms = 3000;
  await page.evaluate(() => (location.hash = '#/famous/made-up-0'));
  await expect(page.getByText(/turns, .* a second\. Turns by Rewind Rita$/)).toBeVisible();
  await expect(cube(page)).toHaveAttribute('data-cube', solve.start!);
  // The page's own clock only goes on when told, so it doesn't matter how busy this computer is.
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.getByRole('button', { name: 'Play here' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await page.clock.runFor(2950);
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.getByRole('timer')).not.toHaveText('3.00');
  await page.clock.runFor(100);
  await expect(page.getByRole('button', { name: 'Play here' })).toBeVisible();
  // The last turn is still on its way on the cube.
  await page.clock.resume();
  await expect(page.getByRole('timer')).toHaveText('3.00');
  await expect(cube(page)).toHaveAttribute('data-cube', 'UUUUUUUUURRRRRRRRRFFFFFFFFFDDDDDDDDDLLLLLLLLLBBBBBBBBB');
  await page.getByRole('slider').press('Home');
  await expect(cube(page)).toHaveAttribute('data-cube', solve.start!);
  await expect(page.getByRole('timer')).toHaveText('0.00');
});

/** The turns are the machine's to do, so its clock runs fast enough for a test. */
test.describe('on the real cube', () => {
  test.use({ options: { speed: 20 } });

  test('is watched in its own turns, after a countdown, with the name of whoever worked them out', async ({ page, standIn }) => {
    await page.evaluate(() => (location.hash = '#/famous/made-up-0'));
    await expect(page.getByRole('button', { name: 'Slow motion' })).toBeEnabled();
    await expect(page.getByText(/^Takes about/)).toHaveCount(0);
    test.setTimeout(120_000);
    standIn.machine.mock({ kind: 'speed', factor: 4 });
    await page.getByRole('button', { name: 'Watch it' }).click();
    // Slow from the countdown on, so that a busy computer shows it too.
    await expect.poll(() => standIn.machine.state().run?.countdown ?? null, { intervals: [20], timeout: 20_000 }).not.toBeNull();
    standIn.machine.mock({ kind: 'speed', factor: 0.3 });
    await expect(page.getByRole('status').filter({ hasText: 'Starts in' })).toBeVisible({ timeout: 20_000 });
    standIn.machine.mock({ kind: 'speed', factor: 2 });
    await expect(page.getByText('Turns by Rewind Rita')).toBeVisible();
    await expect(page.getByRole('list', { name: 'Turns' }).getByRole('listitem').first()).toHaveText('x2');
    await expect(page.getByText(/^Motors:/)).toBeVisible();
    await expect(page.getByText(/^Repeat: Boris the Unhurried in 24\.\d\d.s, /)).toBeVisible({ timeout: 25_000 });
    await cubeMatches(page, standIn);
    await page.getByRole('link', { name: 'See this run' }).click();
    await expect(page.getByText('Turns by Rewind Rita.')).toBeVisible();
  });

  test('says before the tap how long it takes with standard tips', async ({ page, standIn }) => {
    standIn.famous.one('made-up-0')!.summary.ms = 5000;
    openUp(standIn);
    standIn.machine.mock({ kind: 'take_cube' });
    standIn.machine.mock({ kind: 'fit_tips', tips: 'corner' });
    await page.evaluate(() => (location.hash = '#/famous/made-up-0'));
    await expect(page.getByText(/^Takes about .+ with Standard tips/)).toBeVisible();
    await expect(page.getByRole('button', { name: 'Watch it' })).toBeDisabled();
  });

  test("can be beaten, and shows the machine's way", async ({ page }) => {
    await page.evaluate(() => (location.hash = '#/famous/made-up-2'));
    // Its turns aren't known, but its scramble is.
    await expect(page.getByRole('button', { name: 'Watch it' })).toBeDisabled();
    await page.getByRole('button', { name: "The machine's way" }).click();
    await expect(page.getByText(/^The machine's way in/)).toBeVisible({ timeout: 20_000 });
    await page.evaluate(() => (location.hash = '#/famous/made-up-2'));
    await page.getByRole('button', { name: 'Beat it' }).click();
    await expect(page.getByText('Your turn. Take the cube out.')).toBeVisible({ timeout: 20_000 });
    await page.getByRole('button', { name: /Start$/ }).click();
    await expect(page.getByText(/ to beat\.$/)).toBeVisible();
    await page.waitForTimeout(1200);
    await page.getByRole('button', { name: /Stop$/ }).click();
    await expect(page.getByText(/^You won by /)).toBeVisible();
  });
});

test('says so where there are no turns, and shows the five of an average', async ({ page }) => {
  await page.evaluate(() => (location.hash = '#/famous/made-up-2'));
  await expect(page.getByText('Turns not here yet.', { exact: true })).toBeVisible();
  await expect(page.getByText(/^Scramble/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play here' })).toHaveCount(0);
  await page.evaluate(() => (location.hash = '#/famous/made-up-9'));
  await expect(page.locator('.five')).toHaveText(/^\d+\.\d\d {2}\(\d+\.\d\d\) {2}\(\d+\.\d\d\) {2}\d+\.\d\d {2}\d+\.\d\d$/);
  await expect(page.getByText('Turns not here yet.', { exact: true })).toHaveCount(0);
  await page.evaluate(() => (location.hash = '#/famous/made-up-404'));
  await expect(page.getByText("This solve isn't here any more.")).toBeVisible();
});

test('a surprise plays by itself', async ({ page }) => {
  await open(page, 'Famous solves');
  await page.getByRole('button', { name: 'Surprise me' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
});

test('checks a solve while it is typed, adds it, and takes a deletion back', async ({ page, isMobile }) => {
  await open(page, 'Famous solves');
  await page.getByRole('link', { name: 'Add your own' }).click();
  const [add, said] = [page.getByRole('button', { name: 'Add it' }), page.locator('form [role=status]')];
  await expect(said).toHaveText('Paste a scramble to begin.');
  await page.getByLabel('Scramble').fill("R U2 F'");
  await expect(said).toHaveText('Now the turns.');
  await page.getByLabel('Turns', { exact: true }).fill('F U2 Q');
  await expect(said).toHaveText('Correct the marked place first.');
  await page.getByLabel('Turns', { exact: true }).fill('F U2');
  await expect(said).toContainText('Not solved');
  await expect(add).toBeDisabled();
  await page.getByLabel('Turns', { exact: true }).fill("F U2 R'");
  await expect(said).toHaveText('It solves the cube. How long did it take?');
  await expect(add).toBeDisabled();
  await page.getByLabel('Time').fill('1,5');
  await expect(said).toHaveText('Solved! 3 turns, 2.0 a second.');
  await page.getByLabel('Solved by').fill('<b>Molly</b>');
  await add.click();
  await expect(page.getByRole('heading', { name: '<b>Molly</b>' })).toBeVisible();
  await expect(page.getByText('3 turns, 2.0 a second')).toBeVisible();
  await page.getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByText('1.50 by <b>Molly</b> deleted')).toBeVisible();
  await expect(page.getByText('<b>Molly</b>', { exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(lines(page).filter({ hasText: '<b>Molly</b>' })).toBeVisible();
  await lines(page).filter({ hasText: '<b>Molly</b>' }).click();
  await expect(page.getByRole('heading', { name: '<b>Molly</b>' })).toBeVisible();
  await showAll(page, isMobile);
});

test('something new shows at once', async ({ page }) => {
  await open(page, 'Famous solves');
  await expect(page.getByText('new since last week')).toHaveCount(0);
  await page.getByRole('button', { name: 'MOCK' }).click();
  await page.getByRole('button', { name: 'New famous solve' }).click();
  await expect(page.getByText('1 new since last week')).toBeVisible();
});

test.describe('without any', () => {
  test.use({ options: { famous: 0 } });
  test('says so', async ({ page }) => {
    await open(page, 'Famous solves');
    await expect(page.getByText('There are no famous solves here.')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Surprise me' })).toHaveCount(0);
    await page.getByText('Players', { exact: true }).click();
    await expect(page.getByText('There are no famous solves here.')).toBeVisible();
  });
});

test.describe('with hundreds', () => {
  test.use({ options: { famous: 500 } });
  test('comes back to the same place in the list', async ({ page, isMobile }) => {
    test.skip(!isMobile, 'the list stays on a wide screen');
    await open(page, 'Famous solves');
    await expect(lines(page)).toHaveCount(250);
    const line = lines(page).nth(180);
    await line.click();
    await expect(page.locator('article')).toBeVisible();
    await showAll(page, isMobile);
    await expect(line).toBeInViewport();
  });
});
