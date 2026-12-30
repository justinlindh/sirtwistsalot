import type { SmartCube } from '../src/lib/api/SmartCube';
import { applyTurns, SOLVED } from '../src/lib/cube/cube.ts';
import { parseNotation } from '../src/lib/cube/notation.ts';
import { expect, open, openUp, test } from './fixture.ts';

const CUBE: SmartCube = { id: 'C0:00:00:00:00:01', model: 'GAN i3', name: 'GANi3-01', cube: SOLVED, battery: 80, held: null, in_machine: false };
const turns = (text: string) => {
  const p = parseNotation(text);
  if (!p.ok) throw new Error(p.mistake.message);
  return p.turns;
};

test('the Machine page says nothing about smart cubes until there is one', async ({ page, standIn }) => {
  await expect(page.getByText(/smart|bluetooth/i)).toHaveCount(0);
  standIn.machine.setSmartCubes({ radio: false });
  await expect(page.getByText(/smart|bluetooth/i)).toHaveCount(0);
});

test('a smart cube shows up by itself and follows each turn', async ({ page, standIn }) => {
  const solve = page.getByRole('button', { name: 'Solve', exact: true });
  const before = await solve.boundingBox();
  standIn.machine.setSmartCubes({ connected: [CUBE] });
  const panel = page.getByRole('region', { name: 'Smart cube' });
  await expect(panel).toContainText('In your hand');
  await expect(panel).toContainText('GAN i3, battery 80 %');
  // It takes nothing's place that somebody may be about to press.
  expect(await solve.boundingBox()).toEqual(before);

  const cube = page.getByTestId('smart-cube');
  await expect(cube).toHaveAttribute('data-cube', SOLVED);
  standIn.machine.smartTurns(turns("R U R' U' F2"));
  await expect(cube).toHaveAttribute('data-cube', applyTurns(SOLVED, turns("R U R' U' F2")));

  await expect(panel.getByRole('button', { name: 'Straighten' })).toHaveCount(0);
  standIn.machine.smartHeld([0, 0.7071, 0, 0.7071]);
  await panel.getByRole('button', { name: 'Straighten' }).click();
  standIn.machine.setSmartCubes({ connected: [] });
  await expect(panel).toHaveCount(0);
});

test('its clock starts and stops by itself, and shows where the time went', async ({ page, standIn }) => {
  const clock = { id: CUBE.id, phase: 'ready' as const, ms: 0, unsure_ms: 0, time: null, splits: [], turns: 0 };
  standIn.machine.setSmartCubes({ connected: [CUBE] });
  const panel = page.getByRole('region', { name: 'Smart cube' });
  await expect(page.getByTestId('smart-clock')).toHaveCount(0);
  standIn.machine.setSmartClocks([clock]);
  await expect(panel).toContainText('Your first turn starts it');
  standIn.machine.setSmartClocks([{ ...clock, phase: 'running', ms: 40 }]);
  const time = panel.getByRole('timer');
  await expect.poll(async () => Number(await time.textContent())).toBeGreaterThan(0.2);
  const splits = [['Cross', 2100, 0], ['F2L', 8400, 3000], ['OLL', 3100, 900], ['PLL', 2900, 800]] as const;
  const id = standIn.times.add({ ms: 16_500, source: 'smart_cube' });
  standIn.machine.setSmartClocks([{ ...clock, phase: 'stopped', ms: 16_500, time: id, turns: 58, splits: splits.map(([name, ms, look_ms]) => ({ name, ms, look_ms })) }]);
  await expect(time).toHaveText('16.50');
  await expect(panel).toContainText('F2L');
  await panel.getByRole('button', { name: 'Watch yourself' }).click();
  await expect(page.getByText('Repeat: Your solve')).toBeVisible();
  await page.keyboard.press('Escape');
  // The page of times has room for the bars.
  await open(page, 'Times');
  await expect(page.getByTestId('smart-clock').getByText('Looking Turning')).toBeVisible();
  await page.getByRole('button', { name: /^Delete time 42,/ }).click();
  await expect(page.getByTestId('smart-clock')).toHaveCount(0);
});

test('the machine follows the smart cube with one tap, until it is stopped', async ({ page, standIn }) => {
  const puppet = page.getByRole('button', { name: 'Puppet' });
  await expect(puppet).toHaveCount(0);
  standIn.machine.setSmartCubes({ connected: [CUBE] });
  // Right beside the cube that it is about.
  await expect(page.getByRole('region', { name: 'Smart cube' }).getByRole('button', { name: 'Puppet' })).toBeEnabled();
  // Puppet ends by itself after half a minute without a turn, which must not pass faster than for the page.
  standIn.machine.mock({ kind: 'speed', factor: 1 });
  await puppet.click();
  const [hand, inside] = [page.getByTestId('puppet-hand'), page.getByTestId('puppet-inside')];
  const status = page.getByRole('region', { name: 'Puppet' }).getByRole('status');
  await expect(status).toHaveText(/Both are alike/);
  // It stays behind until that was seen, however slowly the page is drawn.
  standIn.machine.mock({ kind: 'speed', factor: 0.1 });
  standIn.machine.smartTurns(turns("R U R' F2 D L"));
  const there = applyTurns(SOLVED, turns("R U R' F2 D L"));
  await expect(hand).toHaveAttribute('data-cube', there);
  await expect(status).toHaveText(/[2-6] turns behind/);
  standIn.machine.mock({ kind: 'speed', factor: 1 });
  await expect(inside).toHaveAttribute('data-cube', there);
  await expect(status).toHaveText(/Both are alike/);

  // Two cubes of one size beside each other, and the pictures of both cameras, all in view at once.
  const [a, b] = [(await hand.boundingBox())!, (await inside.boundingBox())!];
  expect([b.width, b.height]).toEqual([a.width, a.height]);
  const { width, height } = page.viewportSize()!;
  expect([b.y, b.x >= a.x + a.width]).toEqual([a.y, true]);
  expect(await page.evaluate(() => window.scrollY)).toBe(0);
  const navigation = (await page.getByRole('navigation', { name: 'Pages' }).boundingBox())!;
  const free = width < 700 ? navigation.y : height;
  expect(a.height).toBeGreaterThan(width < 700 ? 120 : 200);
  for (const name of ['Top camera, live', 'Lower camera, live']) {
    const picture = page.getByRole('region', { name: 'Puppet' }).getByRole('img', { name });
    await expect(picture).toBeVisible();
    const at = (await picture.boundingBox())!;
    expect(at.y).toBeGreaterThanOrEqual(b.y + b.height);
    expect(at.y + at.height).toBeLessThanOrEqual(free);
    expect(at.height).toBeGreaterThan(width < 700 ? 140 : 300);
  }

  openUp(standIn);
  await expect(hand).toHaveCount(0);
  await expect(page.getByText('Puppet: stopped', { exact: true })).toBeVisible();
  await expect(puppet).toBeDisabled();
});

test('the small cube never covers the large one or any words, however wide the page is', async ({ page, standIn }) => {
  test.setTimeout(120_000);
  // With all that can stand beside it.
  const splits = ['Cross', 'F2L', 'OLL', 'PLL'].map((name) => ({ name, ms: 12_340, look_ms: 0 }));
  const clock = { id: CUBE.id, phase: 'stopped' as const, ms: 62_340, unsure_ms: 0, time: 1, splits, turns: 58 };
  standIn.machine.setSmartCubes({ connected: [{ ...CUBE, model: 'GAN i Carry 4', battery: 9 }] });
  standIn.machine.setSmartClocks([clock]);
  await expect(page.getByTestId('smart-cube')).toHaveAttribute('data-drawing', 'false');
  standIn.machine.smartHeld([0, 0.7071, 0, 0.7071]);
  const panel = page.getByRole('region', { name: 'Smart cube' });
  await expect(panel.getByRole('button', { name: 'Straighten' })).toBeVisible();
  for (const height of [700, 1050]) {
    for (let width = 360; width <= 1600; width += 40) {
      await page.setViewportSize({ width, height });
      const covered = await panel.evaluate((panel) => {
        const large = document.querySelector('[data-testid=cube]')!.closest('section')!;
        const small = panel.querySelector('[data-testid=smart-cube]')!;
        const words = [...panel.querySelectorAll('h2, p, dt, dd, button')].filter((e) => !small.contains(e));
        const apart = (a: Element, b: Element) => {
          const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
          return p.right <= q.left || q.right <= p.left || p.bottom <= q.top || q.bottom <= p.top;
        };
        const wide = words.filter((e) => e.getBoundingClientRect().right > panel.getBoundingClientRect().right + 1);
        return [...[small, ...words].filter((e) => !apart(e, large)), ...words.filter((e) => !apart(e, small)), ...wide].map((e) => e.textContent);
      });
      expect(covered, `at ${width} × ${height}`).toEqual([]);
    }
  }
});

test('a low battery is said in a line that goes away by itself', async ({ page, standIn }) => {
  await page.clock.install();
  standIn.machine.setSmartCubes({ connected: [{ ...CUBE, battery: 9 }] });
  const line = page.getByText('Its battery is nearly empty.');
  await expect(line).toBeVisible();
  await page.clock.fastForward(11_000);
  await expect(line).toHaveCount(0);
  await expect(page.getByText('battery 9 %')).toBeVisible();
});

test('the System page lists the cubes and lets somebody choose', async ({ page, standIn }) => {
  await open(page, 'System');
  await expect(page.getByText('Turn a side of a GAN smart cube, and it connects by itself.')).toBeVisible();
  const name = ({ id, model, name }: typeof CUBE) => ({ id, model, name });
  standIn.machine.setSmartCubes({ nearby: [name(CUBE), { id: 'b', model: 'GAN i Carry 4', name: 'GANic4-02' }] });
  await page.getByRole('button', { name: 'GAN i3: Use this one' }).click();
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: "GAN i3: It's solved now" }).click();
  await page.getByRole('button', { name: 'GAN i3: Forget' }).click();
  await expect(page.getByText('Connected', { exact: true })).toHaveCount(0);
  standIn.machine.setSmartCubes({ radio: false, nearby: [] });
  await expect(page.getByText(/no Bluetooth right now/)).toBeVisible();
});

test('only the System page tells what listens for real mats and cubes, and why it can\'t', async ({ page, standIn }) => {
  const why = "/dev/ttyAMA3 can't be opened: No such file or directory (os error 2)";
  standIn.receivers.push({ name: 'Mat 1', trouble: null }, { name: 'Mat 2', trouble: why }, { name: 'Bluetooth', trouble: 'there is no Bluetooth' });
  await expect(page.getByText(/bluetooth|Mat 1/i)).toHaveCount(0);
  await open(page, 'System');
  const line = (name: string) => page.locator('dl > div').filter({ hasText: name });
  await expect(line('Mat 1')).toContainText('ready');
  await expect(line('Mat 2')).toContainText(why);
  await expect(line('Bluetooth')).toContainText('there is no Bluetooth');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});
