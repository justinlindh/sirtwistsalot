import { expect, open, test } from './fixture.ts';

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
  const begun = Date.now();
  await page.getByRole('button', { name: 'Play here' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play here' })).toBeVisible();
  const took = Date.now() - begun;
  expect(took).toBeGreaterThan(2900);
  expect(took).toBeLessThan(3900);
  await expect(page.getByRole('timer')).toHaveText('3.00');
  await expect(cube(page)).toHaveAttribute('data-cube', 'UUUUUUUUURRRRRRRRRFFFFFFFFFDDDDDDDDDLLLLLLLLLBBBBBBBBB');
  await page.getByRole('slider').press('Home');
  await expect(cube(page)).toHaveAttribute('data-cube', solve.start!);
  await expect(page.getByRole('timer')).toHaveText('0.00');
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
