import { SOLVED } from '../src/lib/cube/cube.ts';
import { cubeMatches, expect, open, tapStart, test } from './fixture.ts';

test('solves after a press of Start, and sends the action once', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'Solve', exact: true }).dblclick();
  await expect(page.getByText('Press Start on the machine', { exact: true })).toBeVisible();
  expect(standIn.posts.get('/api/actions')).toBe(1);
  tapStart(standIn);
  await expect(page.getByText(/^Turning \d+ of \d+/)).toBeVisible();
  await expect(page.getByRole('list', { name: 'Turns' }).locator('[aria-current=step]')).toHaveCount(1);
  await expect(page.getByRole('status').filter({ hasText: 'Solved' })).toBeVisible();
  await expect(page.getByText(/^Solved in .* turns/)).toBeVisible();
  expect(standIn.machine.trueCube).toBe(SOLVED);
  await cubeMatches(page, standIn);
});

test('sends one action even if the machine is slow to answer', async ({ page, standIn }) => {
  await page.route('**/api/actions', async (route) => {
    await new Promise((r) => setTimeout(r, 400));
    await route.continue();
  });
  const solve = page.getByRole('button', { name: 'Solve', exact: true });
  await solve.focus();
  for (let n = 0; n < 5; n++) await page.keyboard.press('Enter');
  await expect(page.getByText('Press Start on the machine', { exact: true })).toBeVisible();
  expect(standIn.posts.get('/api/actions')).toBe(1);
});

test('cancels an action that waits for Start', async ({ page }) => {
  await page.getByRole('button', { name: 'Solve', exact: true }).click();
  await page.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('button', { name: 'Solve', exact: true })).toBeEnabled();
});

test('makes the scramble that it showed', async ({ page, standIn }) => {
  tapStart(standIn);
  await expect(page.getByText(/^Solved in/).first()).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Solved' })).toBeVisible();
  await page.getByRole('button', { name: 'Scramble' }).click();
  const list = page.getByRole('list', { name: 'Scramble' });
  const first = await list.innerText();
  await page.getByRole('button', { name: 'Another' }).click();
  await expect(list).not.toHaveText(first);
  const preview = await page.evaluate(() => document.querySelector('ol[aria-label=Scramble]')!.textContent!.trim().split(/\s+/).join(' '));
  await page.getByRole('button', { name: 'Go', exact: true }).click();
  await expect(page.getByText(/^Scrambled in/)).toBeVisible();
  const { applyTurns } = await import('../src/lib/cube/cube.ts');
  const { parseNotation } = await import('../src/lib/cube/notation.ts');
  const parsed = parseNotation(preview);
  expect(parsed.ok && applyTurns(SOLVED, parsed.turns)).toBe(standIn.machine.trueCube);
  await cubeMatches(page, standIn);
});

test('marks a typing mistake, then sets the cube to the corrected scramble', async ({ page, standIn }) => {
  await open(page, 'Cube');
  const box = page.getByLabel('Scramble or turns');
  await box.fill("R U2 Q' D");
  await expect(page.getByText('Place 6: “Q” isn\'t a turn.')).toBeVisible();
  await expect(page.locator('mark')).toHaveText('Q');
  await expect(box).toHaveAttribute('aria-invalid', 'true');
  await expect(page.getByRole('button', { name: 'Go', exact: true })).toBeDisabled();
  await expect(page.getByText('Fix the marked mistake first.')).toBeVisible();
  await box.fill("R U2 F' D");
  await expect(page.locator('mark')).toHaveCount(0);
  await page.getByRole('button', { name: 'Go', exact: true }).click();
  await expect(page.getByText('Press Start on the machine', { exact: true })).toBeVisible();
  tapStart(standIn);
  await expect(page.getByText(/^Done in/)).toBeVisible();
  const { applyTurns } = await import('../src/lib/cube/cube.ts');
  const { parseNotation } = await import('../src/lib/cube/notation.ts');
  const goal = parseNotation("R U2 F' D");
  expect(goal.ok && applyTurns(SOLVED, goal.turns)).toBe(standIn.machine.trueCube);
});

test('marks a mistake that only the server finds', async ({ page }) => {
  await page.route('**/api/actions/preview', (route) =>
    route.fulfill({ status: 422, json: { code: 'bad_notation', message: 'That turn is not allowed here.', fix: null, at: 2 } }),
  );
  await open(page, 'Cube');
  await page.getByLabel('Scramble or turns').fill('R U F');
  await expect(page.locator('mark')).toHaveText('U');
  await expect(page.getByText('Place 3: That turn is not allowed here.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Go', exact: true })).toBeDisabled();
});

test('paints a cube, and says why an impossible one is refused', async ({ page }) => {
  await open(page, 'Cube');
  await page.getByText('Paint', { exact: true }).click();
  const sticker = page.getByRole('button', { name: /^Up 1,/ });
  await sticker.focus();
  await page.keyboard.press('r');
  await expect(sticker).toHaveAccessibleName(/^Up 1, Red/);
  await expect(page.getByText('Each color needs nine stickers. Now there are 8 white, 10 red.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Go', exact: true })).toBeDisabled();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('button', { name: /^Up 2,/ })).toBeFocused();
  await page.getByRole('button', { name: 'Solved', exact: true }).click();
  await expect(page.getByText('This is a possible cube.')).toBeVisible();
});

test.describe('stopping', () => {
  test.use({ options: { speed: 1 } });
  for (const how of ['button', 'Escape'] as const) {
    test(`stops a run with the ${how}`, async ({ page, standIn }) => {
      tapStart(standIn);
      await expect(page.getByText(/^Turning [1-9]/)).toBeVisible();
      await open(page, 'History');
      if (how === 'button') await page.getByRole('button', { name: 'STOP' }).click();
      else await page.keyboard.press('Escape');
      await expect(page.getByRole('status').filter({ hasText: 'Stopped' })).toBeVisible();
      await expect(page.locator('header [data-ring]')).toHaveAttribute('data-ring', 'red');
      await open(page, 'Machine');
      await expect(page.getByText('You stopped the run.')).toBeVisible();
      await expect(page.getByRole('button', { name: 'Solve', exact: true })).toBeEnabled();
      await cubeMatches(page, standIn);
    });
  }
});

test('says what blocks a start, and what to do after a failed run', async ({ page, standIn }) => {
  standIn.machine.mock({ kind: 'lid', closed: false });
  await expect(page.getByText('The lid or lever is open.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Solve', exact: true })).toBeDisabled();
  standIn.machine.mock({ kind: 'lid', closed: true });
  await expect(page.getByRole('button', { name: 'Solve', exact: true })).toBeEnabled();
  standIn.machine.mock({ kind: 'fault', fault: { kind: 'misread_sticker', index: 2 }, on: true });
  tapStart(standIn);
  await expect(page.getByText(/The stickers don't make a possible cube/)).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Failed' })).toBeVisible();
  // It never got as far as turning, so no turns belong to it.
  await expect(page.getByRole('list', { name: 'Turns' })).toHaveCount(0);
  await page.getByRole('link', { name: 'Look at the stickers' }).click();
  await expect(page.getByText('One doubtful sticker is marked')).toBeVisible();
});
