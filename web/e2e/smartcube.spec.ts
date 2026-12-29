import type { SmartCube } from '../src/lib/api/SmartCube';
import { applyTurns, SOLVED } from '../src/lib/cube/cube.ts';
import { parseNotation } from '../src/lib/cube/notation.ts';
import { schemeOf, toMachine } from '../src/lib/cube/scheme.ts';
import { cubeMatches, expect, open, openUp, test } from './fixture.ts';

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
  const clock = { id: CUBE.id, phase: 'ready' as const, ms: 0, unsure_ms: 0, time: null, splits: [] };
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
  standIn.machine.setSmartClocks([{ ...clock, phase: 'stopped', ms: 16_500, time: id, splits: splits.map(([name, ms, look_ms]) => ({ name, ms, look_ms })) }]);
  await expect(time).toHaveText('16.50');
  await expect(panel).toContainText('F2L');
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
  await puppet.click();
  await expect(page.getByText('Turn the cube in your hand.')).toBeVisible();
  standIn.machine.smartTurns(turns("R U R' F2"));
  await expect(page.getByText('4 turns so far')).toBeVisible();
  await cubeMatches(page, standIn);
  const hand = standIn.machine.state().smart_cubes.connected[0]!.cube;
  expect(standIn.machine.trueCube).toBe(toMachine(hand, schemeOf(standIn.machine.state().orientation)));
  openUp(standIn);
  await expect(page.getByText('Turn the cube in your hand.')).toHaveCount(0);
  await expect(page.getByText('Puppet: stopped', { exact: true })).toBeVisible();
  await expect(puppet).toBeDisabled();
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
