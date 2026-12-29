import { expect, open, test } from './fixture.ts';

test('two people race each other, and nobody sees the scramble too early', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'Duel' }).click();
  await page.getByRole('textbox', { name: 'Name of player 1' }).fill('Ada');
  await page.locator('.panel').getByRole('button', { name: 'Duel' }).click();
  const secret = page.getByText("The scramble stays secret until you're both done.");
  await expect(secret).toBeVisible();
  // Nor can anybody solve the second cube by accident.
  await expect(page.getByRole('button', { name: 'Solve', exact: true })).toHaveCount(0);
  await expect(page.getByTestId('cube')).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Cameras' })).toHaveCount(0);
  await expect(page.getByText('This one is for Ada.')).toBeVisible();
  await page.getByRole('button', { name: 'The other cube is in' }).click();
  await expect(page.getByText('Ready when you both are.')).toBeVisible();

  const [ada, other] = [page.getByRole('button', { name: 'Clock of Ada' }), page.getByRole('button', { name: 'Clock of Player 2' })];
  await ada.click();
  await other.click();
  await expect.poll(async () => Number.parseFloat((await other.textContent())!)).toBeGreaterThan(1.1);
  await ada.click();
  await expect(secret).toBeVisible();
  await expect(ada).toBeDisabled();
  await page.waitForTimeout(50);
  await other.click();
  await expect(page.getByText(/^Ada wins by 0\.\d\d s\.$/)).toBeVisible();
  await expect(page.locator('.score')).toHaveText(/Ada\s+1 : 0\s+Player 2/);
  await expect(page.getByText(/^Scramble R2 F U′/)).toBeVisible();
  await expect(secret).toHaveCount(0);

  // The next round is one tap away, with the same two.
  await page.getByRole('button', { name: 'Again' }).click();
  await expect(page.getByText('This one is for Ada.')).toBeVisible();
  await page.getByRole('button', { name: 'Leave' }).click();
  await expect(page.locator('.score')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Solve', exact: true })).toBeVisible();
  await open(page, 'Times');
  await expect(page.getByRole('table', { name: 'Times' }).getByText('Ada')).toBeVisible();
  expect(standIn.times.overview(2).times.map((t) => t.player)).toEqual(['Player 2', 'Ada']);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test('a clock of its own needs no tap', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'Duel' }).click();
  await page.locator('.panel').getByRole('button', { name: 'Duel' }).click();
  await page.getByRole('button', { name: 'The other cube is in' }).click();
  await expect(page.getByText('Ready when you both are.')).toBeVisible();
  const duel = standIn.machine.state().duel!;
  const [first, second] = duel.sides;
  standIn.machine.setDuel({ ...duel, sides: [{ ...first, clock: 'Mat 1', running_ms: 1500 }, second] });
  const clock = page.getByRole('button', { name: 'Clock of Player 1' });
  await expect(clock).toBeDisabled();
  await expect(clock).toContainText('Mat 1');
  // Whatever else happens meanwhile, it runs on.
  await expect.poll(async () => {
    standIn.machine.setSmartCubes({ radio: true });
    return Number.parseFloat((await clock.textContent())!);
  }).toBeGreaterThan(2.4);
  standIn.machine.setDuel({ ...duel, sides: [{ ...first, clock: 'Smart cube', ms: 12_345, unsure_ms: 200 }, second] });
  await expect(clock).toContainText('~12.3');
});
