import type { Page } from '@playwright/test';
import { expect, open, test } from './fixture.ts';

/** Has the shape of the real program. Draws, says 1 at the start and 2 on a touch, and shows what it hears. */
const PROGRAM = `
export default async function createScreen({ canvas, send }) {
  const paint = (color) => {
    const c = canvas.getContext('2d');
    c.fillStyle = color;
    c.fillRect(0, 0, 800, 480);
  };
  paint('#234');
  const timer = setInterval(() => send(new Uint8Array([1])), 50);
  canvas.addEventListener('pointerdown', () => send(new Uint8Array([2])));
  window.running = (window.running ?? 0) + 1;
  return {
    receive: (bytes) => (canvas.dataset.heard = [...bytes].join(' ')),
    destroy: () => { clearInterval(timer); window.running -= 1; },
  };
}`;

const provide = (page: Page) =>
  page.route('**/screen/screen.js', (r) => r.fulfill({ contentType: 'text/javascript', body: PROGRAM }));
const screenOf = (page: Page) => page.getByLabel('Touchscreen of the mock machine');
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });

async function plugIn(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'MOCK' }).click();
  await button(page, 'Plug in').click();
}

test('the touchscreen talks over its wire, and can be unplugged and plugged in', async ({ page, standIn }) => {
  await provide(page);
  await plugIn(page);
  const screen = screenOf(page);
  await expect(screen).toBeVisible();
  await expect.poll(() => standIn.screen.said).toContain(1);
  standIn.screen.send([7, 0, 9]);
  await expect(screen).toHaveAttribute('data-heard', '7 0 9');
  await screen.click();
  await expect.poll(() => standIn.screen.said).toContain(2);
  await open(page, 'System');
  await expect(page.getByRole('definition').filter({ hasText: 'web' })).toBeVisible();

  await button(page, 'Unplug').click();
  await expect.poll(() => standIn.screen.plugged()).toBe(false);
  await expect(screen).toBeVisible();
  await expect(page.getByText('not connected')).toBeVisible({ timeout: 8000 });
  standIn.screen.said.length = 0;
  await button(page, 'Plug in').click();
  await expect.poll(() => standIn.screen.said).toContain(1);
  expect(await page.evaluate('window.running')).toBe(1);

  await button(page, 'Close').click();
  await expect.poll(() => standIn.screen.plugged()).toBe(false);
  expect(await page.evaluate('window.running')).toBe(0);
});

test('the touchscreen is dark without power, and begins afresh with it', async ({ page, standIn }) => {
  await provide(page);
  await plugIn(page);
  const screen = screenOf(page);
  const corner = () => screen.evaluate((c: HTMLCanvasElement) => [...c.getContext('2d')!.getImageData(5, 5, 1, 1).data].slice(0, 3).join(' '));
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
  expect(await corner()).toBe('34 51 68');
  await page.getByText('Faults', { exact: true }).click();
  await button(page, 'Cut power now').click();
  await expect.poll(() => standIn.screen.plugged()).toBe(false);
  await expect(page.getByText('It is dark, since the power is off.')).toBeVisible();
  expect(await page.evaluate('window.running')).toBe(0);
  expect(await corner()).toBe('0 0 0');
  await expect(button(page, 'Restart Pi')).toBeDisabled();

  await button(page, 'Power off').click();
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
  expect(await page.evaluate('window.running')).toBe(1);
  await button(page, 'Switch off and on').click();
  await expect.poll(() => page.evaluate('window.running')).toBe(0);
  await expect.poll(() => page.evaluate('window.running')).toBe(1);
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
});

test('a start can be made to go wrong', async ({ page }) => {
  await provide(page);
  await plugIn(page);
  const next = page.getByLabel('How the next start goes');
  await next.selectOption('Memory card fails');
  await expect(next).toHaveValue('card_fails');
  await next.selectOption('The next start works');
  await expect(next).toHaveValue('');
  await button(page, 'Shut down Pi').click();
  await expect(button(page, 'Shut down Pi')).toBeDisabled();
});

test('the touchscreen comes back by itself after a lost connection', async ({ page, standIn }) => {
  await provide(page);
  await plugIn(page);
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
  standIn.setDown(true);
  await expect(page.getByRole('alert').filter({ hasText: 'No connection to the machine.' })).toBeVisible();
  standIn.setDown(false);
  await expect.poll(() => standIn.screen.plugged(), { timeout: 15_000 }).toBe(true);
  await expect(screenOf(page)).toBeVisible();
});

test('the touchscreen keeps its shape and fits the page', async ({ page }) => {
  await provide(page);
  await plugIn(page);
  await screenOf(page).scrollIntoViewIfNeeded();
  const box = (await screenOf(page).boundingBox())!;
  expect(box.width / box.height).toBeCloseTo(800 / 480, 1);
  const { width, height } = page.viewportSize()!;
  expect(box.width).toBeGreaterThan(Math.min(width * 0.8, 600));
  expect(box.height).toBeLessThan(height / 2);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
});

test('a second page takes the touchscreen over, and the first leaves it there', async ({ page, standIn, context }) => {
  await provide(page);
  await plugIn(page);
  await expect.poll(() => standIn.screen.plugged()).toBe(true);
  const second = await context.newPage();
  await provide(second);
  await second.goto(standIn.url);
  await plugIn(second);
  await expect(page.getByText('It is plugged in on another page now.')).toBeVisible();
  await page.waitForTimeout(1500);
  await expect(button(second, 'Unplug')).toBeVisible();
  await expect(button(page, 'Plug in')).toBeVisible();
});

test('without its program, the touchscreen says how to build it', async ({ page }) => {
  await page.route('**/screen/screen.js', (r) => r.fulfill({ status: 404 }));
  await plugIn(page);
  await expect(page.getByText('Run make screen, then make demo.')).toBeVisible();
  await expect(screenOf(page)).toBeHidden();
  await expect(button(page, 'Plug in')).toBeEnabled();
});
