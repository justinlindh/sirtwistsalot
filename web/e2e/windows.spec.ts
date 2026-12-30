import type { BrowserContext, Page } from '@playwright/test';
import { expect, test } from './fixture.ts';

const PROGRAM = `
export default async function createScreen({ canvas, send }) {
  canvas.getContext('2d').fillRect(0, 0, 800, 480);
  const timer = setInterval(() => send(new Uint8Array([1])), 50);
  return { receive: () => {}, destroy: () => clearInterval(timer) };
}`;

const provide = (context: BrowserContext) =>
  context.route('**/screen/screen.js', (r) => r.fulfill({ contentType: 'text/javascript', body: PROGRAM }));
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const panel = (page: Page) => page.getByRole('region', { name: 'Mock machine' });
const touchscreen = (page: Page) => page.getByRole('group', { name: /^Touchscreen/ });
const canvas = (page: Page) => page.getByLabel('Touchscreen of the mock machine');
const high = async (page: Page) => (await panel(page).boundingBox())!.height;

test('the mock panel can be dragged to another height, which the browser remembers', async ({ page }) => {
  await page.getByRole('button', { name: 'MOCK' }).click();
  const edge = page.getByRole('separator', { name: 'Height of the mock panel' });
  const usual = await high(page);
  const drag = async (by: number) => {
    const at = (await edge.boundingBox())!;
    await page.mouse.move(at.x + at.width / 2, at.y + 8);
    await page.mouse.down();
    await page.mouse.move(at.x + at.width / 2, at.y + 8 + by, { steps: 5 });
    await page.mouse.up();
  };
  await drag(150);
  expect(await high(page)).toBeCloseTo(usual - 150, -1);
  await page.reload();
  await page.getByRole('button', { name: 'MOCK' }).click();
  expect(await high(page)).toBeCloseTo(usual - 150, -1);
  await edge.press('ArrowUp');
  expect(await high(page)).toBeCloseTo(usual - 110, -1);
  // However far it's dragged, the top bar and the edge stay in reach.
  await drag(-3000);
  const top = (await edge.boundingBox())!.y;
  expect(top).toBeGreaterThan(60);
  expect(await high(page)).toBeGreaterThan(usual);
  await drag(3000);
  await expect(edge).toBeInViewport();
  expect(await high(page)).toBeGreaterThanOrEqual(119);
  await edge.dblclick();
  expect(await high(page)).toBeCloseTo(usual, -1);
});

test('the touchscreen gets its own window, and comes back from it', async ({ page, context, standIn }) => {
  await provide(context);
  await page.getByRole('button', { name: 'MOCK' }).click();
  const opened = context.waitForEvent('page');
  await touchscreen(page).getByRole('button', { name: 'Own window' }).click();
  const own = await opened;
  await expect(own).toHaveTitle(/^Touchscreen/);
  await expect(canvas(own)).toBeVisible();
  await expect(canvas(page)).toHaveCount(0);
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
  // What starts the machine anew stays at hand.
  await expect(button(page, 'Restart Pi')).toBeEnabled();
  for (const size of [{ width: 1000, height: 480 }, { width: 500, height: 900 }]) {
    await own.setViewportSize(size);
    const box = (await canvas(own).boundingBox())!;
    expect(box.width / box.height).toBeCloseTo(800 / 480, 1);
    expect(Math.max(box.width / size.width, box.height / size.height)).toBeCloseTo(1, 2);
  }

  // The page finds the window again after loading anew, and the other way round.
  await page.reload();
  await page.getByRole('button', { name: 'MOCK' }).click();
  await expect(button(page, 'Bring it back')).toBeVisible();
  await own.reload();
  await expect(canvas(own)).toBeVisible();
  await page.waitForTimeout(2000);
  await expect(button(page, 'Bring it back')).toBeVisible();

  const closed = own.waitForEvent('close');
  await button(page, 'Bring it back').click();
  await closed;
  await expect(button(page, 'Bring it back')).toHaveCount(0);
  await expect(touchscreen(page).getByRole('button', { name: 'Own window' })).toBeVisible();
});

test('closing its window puts the touchscreen back into the page, plugged in', async ({ page, context, standIn }) => {
  await provide(context);
  await page.getByRole('button', { name: 'MOCK' }).click();
  const opened = context.waitForEvent('page');
  await touchscreen(page).getByRole('button', { name: 'Own window' }).click();
  const own = await opened;
  await expect(canvas(own)).toBeVisible();
  await own.close({ runBeforeUnload: true });
  await expect(canvas(page)).toBeVisible();
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
});

test('the whole panel gets its own window, and takes the touchscreen along', async ({ page, context }) => {
  await provide(context);
  await page.getByRole('button', { name: 'MOCK' }).click();
  await button(page, 'Plug in').click();
  await expect(canvas(page)).toBeVisible();
  const opened = context.waitForEvent('page');
  await panel(page).getByRole('button', { name: 'Own window' }).first().click();
  const own = await opened;
  await expect(panel(page)).toHaveCount(0);
  await expect(canvas(own)).toBeVisible();
  await panel(own).getByRole('button', { name: /^Lid/ }).click();
  await expect(panel(own).getByRole('button', { name: /^Lid/ })).toHaveText(/open|closed/);

  // MOCK still finds it.
  await page.getByRole('button', { name: 'MOCK' }).click();
  await expect(page.getByText('It has a window of its own.')).toBeVisible();
  const closed = own.waitForEvent('close');
  await button(own, 'Back into the page').click();
  await closed;
  await expect(panel(page).getByRole('button', { name: /^Lid/ })).toBeVisible();
  await expect(canvas(page)).toBeVisible();
});
