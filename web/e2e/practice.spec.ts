import type { Page } from '@playwright/test';
import { SOLVED } from '../src/lib/cube/cube.ts';
import { schemeOf, toMachine, toUsual } from '../src/lib/cube/scheme.ts';
import { expect, open, openUp, test } from './fixture.ts';

const next = (page: Page) => page.getByRole('button', { name: 'Next', exact: true });
const theCase = (page: Page, name: string) => page.getByRole('button', { name, exact: true });

test('one tap brings a chosen case, and its name only when asked', async ({ page, standIn }) => {
  await open(page, 'Practice');
  await expect(page.getByText('All 21 cases, at random.')).toBeVisible();
  await theCase(page, 'PLL T').click();
  await expect(page.getByText('1 of 21 picked.')).toBeVisible();
  await expect(theCase(page, 'Which case?')).toBeDisabled();

  await next(page).click();
  await expect(page.getByText(/^Turning, \d+ of \d+/)).toBeVisible();
  await expect(page.getByText('Take it out like this:')).toBeVisible();
  expect(standIn.posts.get('/api/actions')).toBe(1);
  await expect(page.getByRole('main').getByText('PLL T')).toHaveCount(0);
  await theCase(page, 'Which case?').click();
  await expect(theCase(page, 'PLL T').last()).toBeVisible();
  await expect(theCase(page, 'Which case?')).toHaveCount(0);

  // The next one is a secret again.
  await next(page).click();
  await expect(page.getByText('Take it out like this:')).toBeVisible();
  await expect(theCase(page, 'Which case?')).toBeEnabled();
});

test('a choice from another screen shows at once', async ({ page, standIn }) => {
  await open(page, 'Practice');
  await theCase(page, 'PLL T').click();
  const choice = { set: 'pll', pll: ['T', 'H', 'Z'], oll: [], f2l: [], color: 'U', stage: 'f2l' };
  await page.request.put(`${standIn.url}/api/practice/choice`, { data: choice });
  await expect(page.getByText('3 of 21 picked.')).toBeVisible();
  // Quick taps all count, though each of them is heard of as well.
  for (const name of ['Aa', 'Ab', 'E', 'F']) await theCase(page, `PLL ${name}`).click();
  await expect(page.getByText('7 of 21 picked.')).toBeVisible();
  await page.waitForTimeout(500);
  await expect(page.getByText('7 of 21 picked.')).toBeVisible();
});

test('the choice is still there after a reload', async ({ page }) => {
  await open(page, 'Practice');
  await page.getByRole('group', { name: 'What to practice' }).getByRole('button', { name: 'OLL' }).click();
  await theCase(page, 'OLL 21').click();
  await theCase(page, 'OLL 57').click();
  await page.getByTitle('Green').click();
  await expect(page.getByText('2 of 57 picked.')).toBeVisible();
  await page.reload();
  await expect(theCase(page, 'OLL 21')).toHaveAttribute('aria-pressed', 'true');
  await expect(theCase(page, 'OLL 20')).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByRole('radio', { name: 'Green' })).toBeChecked();
  await page.getByRole('button', { name: 'Use all' }).click();
  await expect(page.getByText('All 57 cases, at random.')).toBeVisible();
});

test('the cube stays in view as it should be held once it is taken out', async ({ page, standIn }) => {
  await open(page, 'Practice');
  await next(page).click();
  await expect(page.getByText('Take it out like this:')).toBeVisible();
  const cube = page.getByTestId('cube').first();
  await expect(cube).toHaveAttribute('data-drawing', 'false');
  const { last_run, orientation } = standIn.machine.state();
  if (last_run?.action.kind !== 'practice') throw new Error('that was no practice');
  const { cube: usual, hold } = last_run.action.handover!;
  expect(toUsual(standIn.machine.trueCube!, schemeOf(orientation))).toBe(usual);
  await expect(cube).toHaveAttribute('data-cube', standIn.machine.trueCube!);

  openUp(standIn);
  standIn.machine.mock({ kind: 'take_cube' });
  await expect(page.getByText("Put it back in when you're done.")).toBeVisible();
  await expect(cube).toHaveAttribute('data-cube', toMachine(usual, schemeOf(orientation)));
  // A page that wasn't there shows it the same way up.
  await page.reload();
  await expect(page.getByTestId('cube').first()).toHaveAttribute('data-cube', toMachine(usual, schemeOf(hold)));
  expect(usual).not.toBe(SOLVED);
});

test('solves up to a chosen stop, says what is left, and keeps the stop', async ({ page, standIn }) => {
  await open(page, 'Practice');
  await expect(page.getByText('The last layer is yours.')).toBeVisible();
  await theCase(page, 'Two pairs').click();
  await expect(page.getByText('Two pairs and the last layer are yours.')).toBeVisible();
  await page.getByRole('button', { name: 'Solve up to two pairs' }).click();
  await expect(page.getByText('Take it out like this:')).toHaveCount(1);
  const { last_run } = standIn.machine.state();
  expect(last_run?.action).toMatchObject({ kind: 'solve_up_to', stage: 'two_pairs', handover: { case: 'After two pairs' } });
  // There is no case to guess here.
  await expect(theCase(page, 'Which case?')).toBeDisabled();
  await page.reload();
  await expect(theCase(page, 'Two pairs')).toHaveAttribute('aria-pressed', 'true');
  await open(page, 'History');
  await expect(page.getByRole('link', { name: /After two pairs/ })).toBeVisible();
});

test('once the cube is solved, its time and the average with that case are there', async ({ page, standIn }) => {
  await open(page, 'Practice');
  await theCase(page, 'PLL T').click();
  // Earlier ones, and one with another case.
  for (const ms of [3100, 2900, 3300]) standIn.times.add({ ms, case: 'PLL T' });
  standIn.times.add({ ms: 1500, case: 'PLL H' });
  await next(page).click();
  const words = page.getByRole('main').getByRole('status').first();
  await expect(words).toContainText('Take it out like this:');
  const time = page.getByText('3.05', { exact: true });
  await expect(time).toHaveCount(0);
  standIn.times.add({ ms: 3057, case: 'PLL T' });
  await expect(time).toBeVisible();
  await expect(words).toHaveText(/^3\.05\s+Best: 2\.90\s*$/);
  // It's no secret any more.
  await expect(theCase(page, 'Which case?')).toHaveCount(0);
  await expect(page.getByRole('strong').getByText('PLL T')).toBeVisible();

  await next(page).click();
  await expect(words).toContainText('Take it out like this:');
  await expect(theCase(page, 'Which case?')).toBeEnabled();
  standIn.machine.setSmartClocks([{ id: 'x', phase: 'running', ms: 100, unsure_ms: 0, time: null, splits: [], turns: 0 }]);
  await expect(page.getByText('Average of 5: 3.05')).toHaveCount(0);
  standIn.machine.setSmartClocks([]);
  standIn.times.add({ ms: 2500, case: 'PLL T', source: 'smart_cube', look_ms: 2440 });
  await expect(page.getByText('First turn 2.4 s after you opened the machine')).toBeVisible();
  // Without the best and the worst: 3.10, 2.90 and 3.05.
  await expect(words).toHaveText(/^2\.50\s+Your best yet\.\s+Average of 5: 3\.0[12]\s+First turn 2\.4 s/);
});
