import { SOLVED } from '../src/lib/cube/cube.ts';
import { cubeMatches, expect, test } from './fixture.ts';

test.use({ options: { speed: 20 } });

test('races on one cube: the machine first, then the person, with a clock on the page', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'Race it' }).click();
  await expect(page.getByRole('group', { name: 'How fast the machine goes' }).getByRole('button')).toHaveCount(4);
  await page.getByRole('button', { name: 'Race', exact: true }).click();
  await expect(page.getByText('It scrambles the cube.')).toBeVisible();
  // Slow enough for a click on a busy computer.
  standIn.machine.mock({ kind: 'speed', factor: 2 });
  await expect(page.getByText('The machine goes first.')).toBeVisible({ timeout: 15_000 });
  await page.getByRole('button', { name: 'Skip, my turn' }).click();
  standIn.machine.mock({ kind: 'speed', factor: 20 });
  await expect(page.getByText('Your turn. Take the cube out.')).toBeVisible();
  await page.getByRole('button', { name: /Start$/ }).click();
  await expect(page.getByRole('progressbar', { name: "The machine's time" })).toBeVisible();
  await page.waitForTimeout(1200);
  await page.getByRole('button', { name: /Stop$/ }).click();
  await expect(page.getByText(/^You won by \d+\.\d\d s\. Even is/)).toBeVisible();
});

test('races on two cubes: both start with the clock', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'Race it' }).click();
  await page.getByLabel('Two cubes, both at once').check();
  await page.getByRole('button', { name: 'Race', exact: true }).click();
  await page.getByRole('button', { name: 'My other cube is in' }).click();
  await expect(page.getByText('Both start with your clock.')).toBeVisible();
  expect(standIn.machine.trueCube).not.toBe(SOLVED);
  await page.getByRole('button', { name: /Start$/ }).click();
  await expect(page.getByText(/^The machine takes/)).toBeVisible();
  await expect.poll(() => standIn.machine.trueCube).toBe(SOLVED);
});

test("repeats a person's solve in their own turns, after a countdown on every page", async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'Repeat a solve' }).click();
  await page.getByRole('button', { name: 'Fill in an example' }).click();
  await expect(page.getByRole('button', { name: 'Beat 9.80' })).toBeEnabled();
  // Slow enough to be seen on a busy computer.
  standIn.machine.mock({ kind: 'speed', factor: 2 });
  await page.getByRole('button', { name: 'Watch it' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Starts in' })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByText(/^M2/).first()).toBeVisible();
  await expect(page.getByText(/^Repeat: An example in 9\.80/)).toBeVisible({ timeout: 15_000 });
  await cubeMatches(page, standIn);
});

test('says where a mistake is, and when the turns leave the cube unsolved', async ({ page }) => {
  await page.getByRole('button', { name: 'Repeat a solve' }).click();
  await page.getByRole('textbox', { name: 'Scramble', exact: true }).fill('R U');
  await page.getByRole('textbox', { name: 'Turns', exact: true }).fill("U' Q");
  await page.getByRole('textbox', { name: 'Time', exact: true }).fill('9.80');
  await expect(page.getByText(/^Turns: /)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Watch it' })).toBeDisabled();
  await page.getByRole('textbox', { name: 'Turns', exact: true }).fill("U' R");
  await expect(page.getByText("These turns don't end in a solved cube.")).toBeVisible();
  await expect(page.getByRole('button', { name: 'Watch it' })).toBeEnabled();
});
