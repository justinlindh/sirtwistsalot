import jpeg from 'jpeg-js';
import { applyTurns, SOLVED } from '../src/lib/cube/cube.ts';
import { COLOR_NAMES } from '../src/lib/cube/colors.ts';
import { parseNotation } from '../src/lib/cube/notation.ts';
import { schemeOf, toUsual } from '../src/lib/cube/scheme.ts';
import type { Face } from '../src/lib/api/Face';
import { cubeMatches, expect, open, openUp, test } from './fixture.ts';

const held = { up: 'D', front: 'R' } as const;
const scheme = schemeOf(held);
const typed = (text: string) => {
  const p = parseNotation(text);
  if (!p.ok) throw new Error(p.mistake.message);
  return applyTurns(SOLVED, p.turns);
};

test.describe('a cube with yellow up and red in front', () => {
  test.use({ options: { speed: 4, held } });

  test('has its real colors on every page', async ({ page, standIn }) => {
    await open(page, 'Cameras');
    await page.getByRole('button', { name: 'Read now' }).click();
    const cube = standIn.machine.trueCube!;
    const color = (i: number) => COLOR_NAMES[scheme[cube[i] as Face]];
    await expect(page.getByRole('button', { name: `Up 5, ${COLOR_NAMES.D}` })).toBeVisible();
    await expect(page.getByRole('button', { name: `Front 5, ${COLOR_NAMES.R}` })).toBeVisible();
    await expect(page.getByRole('button', { name: `Left 1, ${color(36)}` })).toBeVisible();

    await open(page, 'Cube');
    await page.getByText('Paint', { exact: true }).click();
    await page.getByRole('button', { name: 'Cube in the machine' }).click();
    await expect(page.getByLabel(/^As 54 letters/)).toHaveValue(toUsual(cube, scheme));
    await expect(page.getByText('This is a possible cube.')).toBeVisible();
  });

  test('is drawn in 3D with yellow on top', async ({ page, standIn }) => {
    standIn.machine.start({ kind: 'solve' });
    await expect(page.getByRole('status').filter({ hasText: 'Solved' })).toBeVisible();
    await cubeMatches(page, standIn);
    const cube = page.getByTestId('cube');
    await cube.scrollIntoViewIfNeeded();
    const shot = jpeg.decode(await cube.screenshot({ type: 'jpeg', quality: 95 }));
    /** How much of an area, given in parts of the width and height, passes a test of its color. */
    const share = (x: [number, number], y: [number, number], is: (r: number, g: number, b: number) => boolean) => {
      let [hits, all] = [0, 0];
      for (let py = Math.round(shot.height * y[0]); py < shot.height * y[1]; py++) {
        for (let px = Math.round(shot.width * x[0]); px < shot.width * x[1]; px++) {
          const i = (py * shot.width + px) * 4;
          all++;
          if (is(shot.data[i]!, shot.data[i + 1]!, shot.data[i + 2]!)) hits++;
        }
      }
      return hits / all;
    };
    expect(share([0.45, 0.55], [0.12, 0.25], (r, g, b) => Math.min(r, g) > b + 80)).toBeGreaterThan(0.5);
    expect(share([0.36, 0.5], [0.45, 0.75], (r, g, b) => r > Math.max(g, b) + 60)).toBeGreaterThan(0.5);
  });

  test('gets the scramble that was shown, and the one that was typed', async ({ page, standIn }) => {
    await page.getByRole('button', { name: 'Scramble', exact: true }).click();
    const list = page.getByRole('list', { name: 'Scramble' });
    await expect(list).toBeVisible();
    const shown = (await list.locator('li').allInnerTexts()).join(' ');
    await page.getByRole('button', { name: 'Go', exact: true }).click();
    await expect(page.getByText(/^Scrambled in/)).toBeVisible();
    expect(toUsual(standIn.machine.trueCube!, scheme)).toBe(typed(shown));

    await open(page, 'Cube');
    await page.getByLabel('Scramble or turns').fill("R U2 F' D");
    await expect(page.getByText(/The cube sits with yellow up and red in front/)).toBeVisible();
    await page.getByRole('button', { name: 'Go', exact: true }).click();
    await expect(page.getByText(/^Done in/)).toBeVisible();
    expect(toUsual(standIn.machine.trueCube!, scheme)).toBe(typed("R U2 F' D"));
  });

  test('takes a correction in the color that was picked', async ({ page, standIn }) => {
    standIn.machine.mock({ kind: 'fault', fault: { kind: 'misread_sticker', index: 2 }, on: true });
    await open(page, 'Cameras');
    await page.getByRole('button', { name: 'Read now' }).click();
    await page.getByRole('button', { name: /^Up 3, .*marked/ }).click();
    const right = COLOR_NAMES[scheme[standIn.machine.trueCube![2] as Face]];
    await page.getByRole('button', { name: right, exact: true }).click();
    await expect(page.getByText('Set by you.')).toBeVisible();
    expect(standIn.machine.state().cube).toBe(standIn.machine.trueCube);
  });
});

test('names the tips that the machine sees, and offers nothing to set', async ({ page, standIn }) => {
  await expect(page.getByText('Robot tips, for cubes with robot caps')).toBeVisible();
  openUp(standIn);
  standIn.machine.mock({ kind: 'take_cube' });
  standIn.machine.mock({ kind: 'fit_tips', tips: 'corner' });
  await expect(page.getByText('Standard tips, for ordinary cubes')).toBeVisible();
  // The machine switched to a profile that these tips can use, and the fast ones are gone.
  const speed = page.getByLabel('Speed', { exact: true });
  await expect(speed).toHaveValue('Standard tips');
  await expect(speed.locator('option')).toHaveText(['First run', 'Standard tips']);
  await open(page, 'Tune');
  await expect(page.getByText('With an overshoot of 8° and a return of 11.5°, usual for the fitted tips, not measured yet.')).toBeVisible();
  await expect(page.getByLabel('Tips', { exact: true })).toHaveCount(0);
});

test.describe('a notice', () => {
  test.use({ options: { notice: { code: 'alike', message: 'All the caps look alike.', fix: 'Put white up and green in front.' } } });
  test('is shown and blocks nothing', async ({ page }) => {
    await expect(page.getByText('All the caps look alike.')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Solve', exact: true })).toBeEnabled();
  });
});

test('the mock takes a cube any way round, and swaps the tips', async ({ page, standIn }) => {
  await page.getByRole('button', { name: 'MOCK' }).click();
  openUp(standIn);
  await page.getByLabel('Which way round to put it in').selectOption('yellow up, red in front');
  await page.getByRole('button', { name: 'Put in solved' }).click();
  await expect(page.getByText('Cube: yellow up, red in front')).toBeVisible();
  expect(standIn.machine.state().mock).toMatchObject({ cube: SOLVED, up: 'D', front: 'R' });
  // The cameras see how it sits once everything is closed.
  expect(standIn.machine.state().orientation).toBeNull();
  await page.getByRole('button', { name: 'Lever out' }).click();
  await page.getByRole('button', { name: 'Lid open' }).click();
  await expect.poll(() => standIn.machine.state().orientation).toEqual({ up: 'D', front: 'R' });
  await expect(page.getByRole('button', { name: 'Swap tips robot' })).toBeDisabled();
  await expect(page.getByText('To swap the tips, take the cube out and leave everything open.')).toBeVisible();
  await page.getByRole('button', { name: 'Lid closed' }).click();
  await page.getByRole('button', { name: 'Lever in' }).click();
  await page.getByRole('button', { name: 'Take out' }).click();
  await page.getByRole('button', { name: 'Swap tips robot' }).click();
  await expect(page.getByRole('button', { name: 'Swap tips standard' })).toBeVisible();
  await page.getByLabel('Printed in').selectOption('avocado green');
  await expect.poll(() => standIn.machine.state().mock?.filament).toBe('avocado_green');
  await expect(page.getByText('Standard tips, for ordinary cubes')).toBeVisible();
});

test('carries the machine’s name plate, and can be put on a home screen', async ({ page, request, standIn }) => {
  const plate = page.getByRole('link', { name: 'Sir Twists-a-Lot' });
  await expect(plate.getByRole('img')).toBeVisible();
  const [logo, stop] = [(await plate.boundingBox())!, (await page.getByRole('button', { name: 'STOP' }).boundingBox())!];
  expect(logo.width).toBeGreaterThanOrEqual(200);
  expect(logo.x + logo.width).toBeLessThan(stop.x);
  await open(page, 'System');
  await plate.click();
  await expect(page).toHaveURL(/#\/machine$/);
  const manifest = (await (await request.get(`${standIn.url}/manifest.webmanifest`)).json()) as { name: string; icons: { src: string }[] };
  expect(manifest.name).toBe('Sir Twists-a-Lot');
  for (const { src } of manifest.icons) expect((await request.get(standIn.url + src)).status(), src).toBe(200);
});

test.describe('camera pictures', () => {
  test('say that the lights are off, and turn them on', async ({ page, standIn }) => {
    const cameras = page.getByRole('region', { name: 'Cameras' });
    await expect(cameras.getByText('The lights are off.')).toHaveCount(2);
    expect(standIn.streams()).toBe(0);
    await cameras.getByRole('button', { name: 'Lights on for 30 s' }).first().click();
    await expect(page.getByRole('img', { name: 'Top camera, live' })).toBeVisible();
    await expect(cameras.getByText('The lights are off.')).toHaveCount(0);
    expect(standIn.streams()).toBe(2);
    await open(page, 'Tune');
    await expect.poll(() => standIn.streams()).toBe(0);
  });

  test('change between the last photo and video without a gap or a jump', async ({ page, standIn }) => {
    standIn.machine.read();
    const cameras = page.getByRole('region', { name: 'Cameras' });
    await expect(page.getByRole('img', { name: 'Top camera, last photo' })).toBeVisible();
    await expect(cameras.getByText('Last photo')).toHaveCount(2);
    expect(standIn.streams()).toBe(0);
    // Looks at every frame that is drawn, from here to the end.
    await page.evaluate(() => {
      const frame = document.querySelector('.cameras .frame')!;
      const seen = { gaps: 0, heights: new Set<number>(), frames: 0 };
      (window as unknown as { seen: typeof seen }).seen = seen;
      const look = () => {
        seen.frames++;
        seen.heights.add(Math.round(frame.getBoundingClientRect().height));
        const shown = [...frame.querySelectorAll('img')].some((i) => i.naturalWidth > 0 && getComputedStyle(i).visibility === 'visible');
        if (!shown) seen.gaps++;
        requestAnimationFrame(look);
      };
      look();
    });
    const frames = () => page.evaluate(() => (window as unknown as { seen: { frames: number } }).seen.frames);
    const moreFrames = async () => {
      const before = await frames();
      await expect.poll(frames).toBeGreaterThan(before + 10);
    };
    standIn.machine.lights(30);
    await expect(page.getByRole('img', { name: 'Top camera, live' })).toBeVisible();
    await expect(cameras.getByText('Last photo')).toHaveCount(0);
    expect(standIn.streams()).toBe(2);
    await moreFrames();
    standIn.machine.lights(0);
    await expect(cameras.getByText('Last photo')).toHaveCount(2);
    await expect.poll(() => standIn.streams()).toBe(0);
    await moreFrames();
    const seen = await page.evaluate(() => {
      const { seen } = window as unknown as { seen: { gaps: number; heights: Set<number>; frames: number } };
      return { gaps: seen.gaps, heights: seen.heights.size };
    });
    expect(seen).toEqual({ gaps: 0, heights: 1 });
  });

  test('stop while the page is hidden', async ({ page, standIn }) => {
    standIn.machine.lights(30);
    await expect.poll(() => standIn.streams()).toBe(2);
    await page.evaluate(() => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await expect.poll(() => standIn.streams()).toBe(0);
  });
});
