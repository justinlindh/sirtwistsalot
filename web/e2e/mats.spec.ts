import type { Page } from '@playwright/test';
import { expect, open, test } from './fixture.ts';

const clock = (page: Page) => page.getByTestId('mat');
const mat = (page: Page) => page.getByRole('button', { name: 'Both hands on the mat' });
const box = (page: Page) => page.getByRole('group', { name: 'Speed mat' });

async function plugIn(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'MOCK' }).click();
  await box(page).getByRole('button', { name: 'Plug in mat' }).click();
  await expect(clock(page)).toBeVisible();
}

test('without a mat there is no trace of one', async ({ page }) => {
  await expect(clock(page)).toHaveCount(0);
});

test('a solve with the space bar shows its clock and then its time', async ({ page, standIn }) => {
  await plugIn(page);
  const time = clock(page).getByRole('timer');
  await expect(time).toHaveText('0.000');
  for (let solve = 0; solve < 2; solve++) {
    await page.keyboard.down('Space');
    await expect.poll(() => standIn.machine.state().mock!.mat.ready).toBe(true);
    await page.keyboard.up('Space');
    await expect(clock(page)).toContainText('Touch to stop');
    await expect(time).toHaveText(/^1\.\d{3}$/);
    await page.keyboard.down('Space');
    await page.keyboard.up('Space');
    await expect(clock(page)).toContainText('On the mat');
    await expect(time).toHaveText((standIn.machine.state().mock!.mat.ms / 1000).toFixed(3));
  }
});

test("the mat's own display keeps up with the clock", async ({ page, standIn }) => {
  await plugIn(page);
  await page.keyboard.down('Space');
  await expect.poll(() => standIn.machine.state().mock!.mat.ready).toBe(true);
  await page.keyboard.up('Space');
  await expect(clock(page).getByRole('timer')).toHaveText(/^2\.\d{3}$/);
  const [shown, display] = await page.evaluate(() =>
    ['[data-testid=mat] [role=timer]', '#mock .display .number'].map((where) => Number(document.querySelector(where)!.textContent)),
  );
  expect(Math.abs(shown! - display!)).toBeLessThan(0.25);
});

test('hands show in color only if the mat tells about them', async ({ page, standIn }) => {
  await plugIn(page);
  await mat(page).scrollIntoViewIfNeeded();
  const at = (await mat(page).boundingBox())!;
  await page.mouse.move(at.x + 20, at.y + 40);
  await page.mouse.down();
  await expect.poll(() => standIn.machine.state().mock!.mat.ready).toBe(true);
  await expect(clock(page)).toHaveClass(/reset/);
  await page.mouse.up();
  await expect(clock(page)).toHaveClass(/running/);

  await page.getByLabel('What the mat tells').selectOption('full');
  await mat(page).focus();
  await page.keyboard.down('Space');
  await expect(clock(page)).toHaveClass(/hands/);
  await expect(clock(page)).toHaveClass(/ready/);
  await page.keyboard.up('Space');
  await expect(clock(page)).toHaveClass(/running/);
});

test('pulling the plug takes the clock away', async ({ page }) => {
  await plugIn(page);
  await box(page).getByRole('button', { name: 'Unplug mat' }).click();
  await expect(clock(page)).toHaveCount(0);
});

test('the clock is on Times as well, and shrinks once a newer time has come', async ({ page, standIn }) => {
  await plugIn(page);
  await open(page, 'Times');
  await mat(page).focus();
  await page.keyboard.down('Space');
  await expect.poll(() => standIn.machine.state().mock!.mat.ready).toBe(true);
  await page.keyboard.up('Space');
  await expect(clock(page)).toContainText('Touch to stop');
  await page.waitForTimeout(1100);
  await page.keyboard.down('Space');
  await page.keyboard.up('Space');
  await expect(clock(page)).toContainText('On the mat');
  const height = async () => (await clock(page).boundingBox())!.height;
  const large = await height();
  // Its own time comes in, and later one from elsewhere.
  standIn.times.add({ ms: 1100 });
  await page.waitForTimeout(3200);
  expect(await height()).toBe(large);
  standIn.times.add({ ms: 20_000, source: 'touchscreen' });
  await expect.poll(height).toBeLessThan(large / 1.8);
  await expect(clock(page)).toContainText('On the mat');
});

test('a real mat and the mock one are told apart', async ({ page, standIn }) => {
  await plugIn(page);
  await expect(clock(page)).not.toContainText('mock');
  standIn.machine.setRealMats([{ jack: 1, phase: 'stopped', ms: 12_345, thousandths: true }]);
  await expect(clock(page)).toHaveCount(2);
  await expect(clock(page).first()).toContainText('12.345');
  await expect(clock(page).first()).toContainText('On the mat, 1');
  await expect(clock(page).last()).toContainText(', mock');
});

test("the mat's clock steps aside while the page has one for each person", async ({ page, standIn }) => {
  await plugIn(page);
  // The panel would lie over the page.
  await page.getByRole('button', { name: 'MOCK' }).click();
  // A duel shows its own for as long as it has the page.
  await page.getByRole('button', { name: 'Duel' }).click();
  await page.locator('.panel').getByRole('button', { name: 'Duel' }).click();
  await expect(page.locator('.score')).toBeVisible();
  await expect(clock(page)).toHaveCount(0);
  // Times has none for each person.
  await open(page, 'Times');
  await expect(clock(page)).toBeVisible();
  await open(page, 'Machine');
  await expect(clock(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Leave' }).click();
  await expect(clock(page)).toBeVisible();

  // So does a race, from when the person may start until they are done.
  await page.getByRole('button', { name: 'Race it' }).click();
  await expect(clock(page)).toBeVisible();
  await expect.poll(() => standIn.machine.state().run).toBeNull();
  await page.getByLabel('Two cubes, both at once').check();
  await page.getByRole('button', { name: 'Race', exact: true }).click();
  await page.getByRole('button', { name: 'My other cube is in' }).click();
  await expect(page.getByText('Both start with your clock.')).toBeVisible();
  await expect(clock(page)).toHaveCount(0);
  await page.getByRole('button', { name: /Start$/ }).click();
  await expect(page.getByText(/^The machine takes/)).toBeVisible();
  await expect(clock(page)).toHaveCount(0);
  await page.getByRole('button', { name: /Stop$/ }).click();
  await expect(clock(page)).toBeVisible();
});
