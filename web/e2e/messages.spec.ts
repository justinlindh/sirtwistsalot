import type { Page, Route } from '@playwright/test';
import { expect, open, openUp, tapStart, test } from './fixture.ts';

// A message must never outlive its reason.

const refuse = (code: string, message: string, more = {}) => (route: Route) =>
  route.fulfill({ status: 409, json: { code, message, fix: null, ...more } });

/** Tries to put a cube in with the lid closed. */
async function reachIn(page: Page): Promise<void> {
  if (!(await page.getByRole('heading', { name: 'Mock machine' }).isVisible())) await page.getByRole('button', { name: 'MOCK' }).click();
  await page.getByRole('button', { name: 'Put in solved' }).click();
  await expect(page.getByText('The lid is closed.')).toBeVisible();
}

test.describe('a refusal', () => {
  test('is gone once the lid is open', async ({ page }) => {
    await reachIn(page);
    await page.getByRole('button', { name: 'Lid closed' }).click();
    await expect(page.getByRole('button', { name: 'Lid open' })).toBeVisible();
    await expect(page.getByText('The lid is closed.')).toHaveCount(0);
  });

  test('is gone when the lid is opened by someone else', async ({ page, standIn }) => {
    await reachIn(page);
    standIn.machine.mock({ kind: 'lid', closed: false });
    await expect(page.getByText('The lid is closed.')).toHaveCount(0);
  });

  test('is gone with the next thing the user does, sent or not', async ({ page }) => {
    await reachIn(page);
    // Changes nothing that the message is about.
    await page.getByRole('button', { name: 'Dim lights' }).click();
    await expect(page.getByText('The lid is closed.')).toHaveCount(0);
    await reachIn(page);
    await page.getByLabel('Letters').check();
    await expect(page.getByText('The lid is closed.')).toHaveCount(0);
    await reachIn(page);
    await open(page, 'History');
    await expect(page.getByText('The lid is closed.')).toHaveCount(0);
  });

  test('of START stays when START is let go', async ({ page }) => {
    await page.route('**/api/mock/actions', async (route) => {
      const press = route.request().postDataJSON() as { kind: string; pressed: boolean };
      if (press.kind === 'start' && press.pressed) await refuse('stuck', 'The button is stuck.')(route);
      else await route.continue();
    });
    await page.getByRole('button', { name: 'MOCK' }).click();
    const released = page.waitForResponse((r) => r.url().endsWith('/api/mock/actions') && r.status() === 204);
    await page.getByRole('button', { name: 'START' }).click();
    await released;
    await page.waitForTimeout(200);
    await expect(page.getByText('The button is stuck.')).toBeVisible();
    await page.getByRole('button', { name: 'Dim lights' }).click();
    await expect(page.getByText('The button is stuck.')).toHaveCount(0);
  });
});

test('Cameras: "no cube" is gone once a cube is in, and a photo comes back after a lost connection', async ({ page, standIn }) => {
  openUp(standIn);
  standIn.machine.mock({ kind: 'take_cube' });
  await open(page, 'Cameras');
  await page.getByRole('button', { name: 'Read now' }).click();
  await expect(page.getByText("There's no cube in the machine.")).toBeVisible();
  standIn.machine.mock({ kind: 'put_cube', scrambled: true, up: 'U', front: 'F' });
  await expect(page.getByText("There's no cube in the machine.")).toHaveCount(0);

  let down = true;
  await page.route('**/last/merged*', (route) => (down ? route.abort() : route.continue()));
  await page.getByText('Combined', { exact: true }).click();
  await page.getByRole('button', { name: 'Read now' }).click();
  await expect(page.getByText('This picture is gone.').first()).toBeVisible();
  down = false;
  standIn.setDown(true);
  await expect(page.getByRole('alert')).toContainText('No connection');
  standIn.setDown(false);
  await expect(page.getByRole('img', { name: 'Top camera, last photo' })).toBeVisible();
  await expect(page.getByText('This picture is gone.')).toHaveCount(0);
});

test('Cube: a mistake belongs to what was asked, and a refusal to the state it was about', async ({ page, standIn }) => {
  await page.route('**/api/actions/preview', async (route) => {
    const { kind } = route.request().postDataJSON() as { kind: string };
    if (kind === 'turns') await route.fulfill({ status: 422, json: { code: 'bad_notation', message: 'Not as plain turns.', fix: null, at: 0 } });
    else if (standIn.machine.state().mock!.lid_closed) await refuse('lid_closed', 'Not with the lid closed.')(route);
    else await route.continue();
  });
  await open(page, 'Cube');
  await page.getByText('Just do these turns').click();
  await page.getByLabel('Scramble or turns').fill('R U');
  await expect(page.getByText('Place 1: Not as plain turns.')).toBeVisible();
  await page.getByText('Make this scramble').click();
  await expect(page.locator('mark')).toHaveCount(0);
  await expect(page.getByText('Not with the lid closed.')).toBeVisible();
  standIn.machine.mock({ kind: 'lid', closed: false });
  await expect(page.getByText('Not with the lid closed.')).toHaveCount(0);
  await expect(page.getByText('The turns are worked out after the cube has been read.')).toBeVisible();
});

test('Tune: "a run is going" is gone when it has ended, and the tips reminder when they are swapped', async ({ page, standIn }) => {
  await open(page, 'Tune');
  await page.getByLabel('Tips', { exact: true }).selectOption('corner');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  tapStart(standIn);
  await expect.poll(() => standIn.machine.state().run?.stage).toBe('turn');
  await page.getByRole('button', { name: 'Save anyway' }).click();
  await expect(page.getByText("Settings can't change during a run.")).toBeVisible();
  standIn.machine.stop();
  await expect(page.getByText("Settings can't change during a run.")).toHaveCount(0);

  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'Save anyway' }).click();
  await expect(page.getByText('The program now expects corner tips, for ordinary cubes.')).toBeVisible();
  openUp(standIn);
  standIn.machine.mock({ kind: 'take_cube' });
  standIn.machine.mock({ kind: 'fit_tips', tips: 'corner' });
  await expect(page.getByText('The program now expects corner tips, for ordinary cubes.')).toHaveCount(0);
});

test('Tune: nothing is left to confirm when the risky change is taken back', async ({ page }) => {
  await open(page, 'Tune');
  await page.getByLabel('Search time, ms').fill('300');
  await page.getByLabel('Turn opposite faces together').check();
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Save anyway' })).toBeVisible();
  await page.getByLabel('Turn opposite faces together').uncheck();
  await expect(page.getByRole('button', { name: 'Save anyway' })).toHaveCount(0);
  await expect(page.getByText('One unsaved change')).toBeVisible();
});

test('Calibrate: a refusal is gone when the lid moves', async ({ page, standIn }) => {
  await page.route('**/api/calibration/*/start', refuse('lid_open', 'Not like this.'));
  await open(page, 'Calibrate');
  await page.getByRole('button', { name: 'Repeat Square' }).click();
  await expect(page.getByText('Not like this.')).toBeVisible();
  standIn.machine.mock({ kind: 'lid', closed: false });
  await expect(page.getByText('Not like this.')).toHaveCount(0);
});

test('System: "restarting" is gone when the program is back', async ({ page, standIn }) => {
  await open(page, 'System');
  await page.getByRole('button', { name: 'Restart program' }).click();
  await page.getByRole('button', { name: 'Restart', exact: true }).click();
  await expect(page.getByText('Restarting the program.')).toBeVisible();
  standIn.setDown(true);
  await expect(page.getByRole('status').filter({ hasText: 'Not connected' })).toBeVisible();
  await expect(page.getByText('Restarting the program.')).toBeVisible();
  standIn.setDown(false);
  await expect(page.getByRole('status').filter({ hasText: 'Ready' })).toBeVisible();
  await expect(page.getByText('Restarting the program.')).toHaveCount(0);
});

test('History: a list and a run that could not load do so when the machine is back', async ({ page, standIn }) => {
  let down = true;
  await page.route('**/api/runs**', (route) => (down ? route.abort() : route.continue()));
  await page.route('**/api/runs/**', (route) => (down ? route.abort() : route.continue()));
  const comeBack = async () => {
    standIn.setDown(true);
    await expect(page.getByRole('status').filter({ hasText: 'Not connected' })).toBeVisible();
    down = false;
    standIn.setDown(false);
  };
  await open(page, 'History');
  await expect(page.getByText("The machine didn't answer.")).toBeVisible();
  await comeBack();
  await expect(page.getByRole('link', { name: /^Solve/ }).first()).toBeVisible();
  await expect(page.getByText("The machine didn't answer.")).toHaveCount(0);
  down = true;
  await page.getByRole('link', { name: /^Solve/ }).first().click();
  await expect(page.getByText("The machine didn't answer.")).toBeVisible();
  await comeBack();
  await expect(page.getByRole('heading', { name: 'Solve' })).toBeVisible();
  await expect(page.getByText("The machine didn't answer.")).toHaveCount(0);
});

test('Machine: a stopped run says what happened, not what was to be done then', async ({ page, standIn }) => {
  tapStart(standIn);
  await expect.poll(() => standIn.machine.state().run?.stage).toBe('turn');
  standIn.machine.mock({ kind: 'lid', closed: false });
  await expect(page.getByText('The lid or lever was opened, so the motors went off.')).toBeVisible();
  await expect(page.getByText('Close both to start.')).toBeVisible();
  standIn.machine.mock({ kind: 'lid', closed: true });
  await expect(page.getByText(/Close both/)).toHaveCount(0);
  await expect(page.getByText('The lid or lever was opened, so the motors went off.')).toBeVisible();
});
