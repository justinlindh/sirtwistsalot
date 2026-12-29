import { expect, open, test } from './fixture.ts';

const row = (page: import('@playwright/test').Page, n: number) => page.getByRole('table', { name: 'Times' }).locator('tbody tr').nth(n);

test.describe('without any times', () => {
  test.use({ options: { times: 0 } });
  test('says what to do, and shows the first ones as they come', async ({ page, standIn }) => {
    await open(page, 'Times');
    await expect(page.getByText('No times yet.')).toBeVisible();
    await expect(page.getByText('Cases', { exact: true })).toHaveCount(0);
    standIn.times.add({ ms: 20_339 });
    await expect(row(page, 0)).toContainText('20.33');
    await expect(page.getByText('Average of 5')).toHaveCount(0);
    // 18.42 and 25.10 don't count, and a third of the rest is 20.6467.
    for (const ms of [21_900, 18_429, 25_100, 19_710]) standIn.times.add({ ms });
    const average = page.locator('dl > div').filter({ hasText: 'Average of 5' });
    await expect(average.locator('dd')).toContainText('20.65');
    await expect(row(page, 0)).toContainText('19.71');
  });
});

test('opens a time, and shows whatever is known of it', async ({ page, standIn }) => {
  standIn.times.add({ ms: 31_000, source: 'mat', scramble: null });
  standIn.times.add({ ms: 20_334, source: 'smart_cube', machine_ms: 1420 });
  await open(page, 'Times');
  await page.getByRole('button', { name: '20.33', exact: true }).first().click();
  await expect(page.getByText('20.334 s, smart cube')).toBeVisible();
  await expect(page.getByText(/^Scramble R2 F U′/)).toBeVisible();
  await expect(page.getByText('The machine took 1.42 s for the same scramble.')).toBeVisible();
  await expect(page.getByText('Cross')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play here' })).toBeVisible();
  await page.getByRole('button', { name: '31.00', exact: true }).click();
  await expect(page.getByText('31.000 s, mat')).toBeVisible();
  await expect(page.getByText(/^Scramble/)).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Play here|Watch yourself/ })).toHaveCount(0);
});

test('says quietly if a time is only nearly known', async ({ page, standIn }) => {
  standIn.times.add({ ms: 20_334, source: 'smart_cube', unsure_ms: 168 });
  await open(page, 'Times');
  await page.getByRole('button', { name: '~20.3', exact: true }).click();
  await expect(page.getByText('this may be off by up to 0.2 s')).toBeVisible();
  // Two quarter turns of one side are one turn of a person.
  await expect(page.getByText('6 turns, 0.3 per second')).toBeVisible();
});

test('repeats a solve with a smart cube on the machine, as fast as somebody likes', async ({ page, standIn }) => {
  standIn.times.add({ ms: 20_334, source: 'smart_cube' });
  await open(page, 'Times');
  await page.getByRole('button', { name: '20.33', exact: true }).first().click();
  await page.getByRole('button', { name: 'Slow motion' }).click();
  await expect(page).toHaveURL(/#\/machine$/);
  await expect(page.getByText('Repeat: Your solve')).toBeVisible();
  expect(standIn.machine.state().run!.action).toMatchObject({ kind: 'repeat', pace: 'quarter', total_ms: 1500 });
});

test('deletes without asking, and takes it all back with one tap', async ({ page, standIn }) => {
  await open(page, 'Times');
  const before = standIn.times.overview(50);
  await page.getByRole('button', { name: /^Delete time 41,/ }).click();
  await expect(page.getByRole('button', { name: /^Delete time 41,/ })).toHaveCount(0);
  await page.getByRole('button', { name: /^Delete time 40,/ }).click();
  await expect(page.getByText('2 times deleted')).toBeVisible();
  expect(standIn.times.overview(50).solves).toBe(39);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByRole('button', { name: /^Delete time 41,/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Undo' })).toHaveCount(0);
  expect(standIn.times.overview(50)).toEqual(before);
});

test('the mock panel leaves Undo in reach', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'MOCK' }).click();
  await open(page, 'Times');
  await page.getByRole('button', { name: /^Delete time 41,/ }).click();
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => standIn.times.overview(0).solves).toBe(41);
});

test('offers to undo for ten seconds', async ({ page }) => {
  await page.clock.install();
  await open(page, 'Times');
  await page.getByRole('button', { name: /^Delete time 41,/ }).click();
  await expect(page.getByRole('button', { name: 'Undo' })).toBeVisible();
  await page.clock.runFor(9000);
  await expect(page.getByRole('button', { name: 'Undo' })).toBeVisible();
  await page.clock.runFor(1500);
  await expect(page.getByRole('button', { name: 'Undo' })).toHaveCount(0);
});

test('makes, names and changes sessions', async ({ page, standIn }) => {
  await open(page, 'Times');
  const session = page.getByLabel('Session');
  await expect(session.locator('option:checked')).toHaveText('First times (41)');
  await page.getByRole('button', { name: 'New session' }).click();
  await expect(page.getByText('No times yet.')).toBeVisible();
  await page.getByRole('button', { name: 'Edit' }).click();
  await page.getByLabel('Name of the session').fill('One-handed');
  await page.getByRole('button', { name: 'Save' }).click();
  await expect(session.locator('option:checked')).toHaveText('One-handed (0)');
  standIn.times.add({ ms: 41_000 });
  await expect(session.locator('option:checked')).toHaveText('One-handed (1)');
  await session.selectOption('First times (41)');
  await expect(page.getByRole('button', { name: /^Delete time 41,/ })).toBeVisible();
});

test('deletes a whole session, and takes it back', async ({ page, standIn }) => {
  await open(page, 'Times');
  const session = page.getByLabel('Session');
  await page.getByRole('button', { name: 'Edit' }).click();
  await page.getByRole('button', { name: 'Delete session' }).click();
  await expect(page.getByText('First times deleted')).toBeVisible();
  // There is a fresh one at once.
  await expect(page.getByText('No times yet.')).toBeVisible();
  await expect(session.locator('option')).toHaveCount(1);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(session.locator('option:checked')).toHaveText('First times (41)');
  await expect(session.locator('option')).toHaveCount(1);
  expect(standIn.times.overview(0).solves).toBe(41);
});

test('takes a typed time, with or without a scramble', async ({ page, standIn }) => {
  await open(page, 'Times');
  const time = page.getByLabel('Type in a time');
  await expect(page.getByLabel('Scramble')).toHaveCount(0);
  await time.fill('1:0x');
  await expect(page.getByText('Write it like 20.33 or 1:02.45.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add' })).toBeDisabled();
  await time.fill('1:02,4');
  await page.getByLabel('Scramble').fill('R U Q');
  await expect(page.getByRole('button', { name: 'Add 1:02.40' })).toBeDisabled();
  await page.getByLabel('Scramble').fill("R U2 F'");
  await page.getByRole('button', { name: 'Add 1:02.40' }).click();
  await expect(row(page, 0)).toContainText('1:02.40');
  await expect(row(page, 0)).toContainText('Typed');
  await expect(time).toHaveValue('');
  await expect(time).toBeFocused();
  await time.fill('19.5');
  await time.press('Enter');
  await expect(row(page, 0)).toContainText('19.50');
  const [bare, whole] = standIn.times.overview(2).times;
  expect([standIn.times.one(bare!.id)!.scramble, standIn.times.one(whole!.id)!.scramble]).toEqual([null, "R U2 F'"]);
});

test('lists practice by case, apart from the session', async ({ page, standIn }) => {
  for (const ms of [3000, 2000, 4000, 9000, 5000]) standIn.times.add({ ms, case: 'PLL T' });
  await open(page, 'Times');
  await expect(page.getByRole('button', { name: /^Delete time 41,/ })).toBeVisible();
  await page.getByText('Cases', { exact: true }).click();
  await expect(page.getByRole('row', { name: /^PLL T 5 2\.00 4\.00/ })).toBeVisible();
  await page.getByRole('button', { name: 'PLL T' }).click();
  await page.getByRole('button', { name: /^Delete time 5,/ }).click();
  await expect(page.getByRole('button', { name: /^Delete time 5,/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'All cases' }).click();
  await expect(page.getByRole('row', { name: /^PLL T 4/ })).toBeVisible();
});

test.describe('with thousands of times', () => {
  test.use({ options: { times: 3000 } });
  test('shows the newest, and older ones on request', async ({ page }) => {
    await open(page, 'Times');
    await expect(page.getByText('Average of 100')).toBeVisible();
    await expect(page.getByRole('button', { name: /^Delete/ })).toHaveCount(50);
    await page.getByRole('button', { name: 'Show older times' }).click();
    await expect(page.getByRole('button', { name: /^Delete/ })).toHaveCount(250);
    await expect(page.getByRole('button', { name: /^Delete time 2751,/ })).toBeAttached();
  });
});
