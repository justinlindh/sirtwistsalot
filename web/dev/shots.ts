// Takes a picture of every page and the main states, at both widths: `npm run shots -- <folder>`.
import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import type { Options } from './machine.ts';
import { serve, type StandIn } from './server.ts';

const out = resolve(process.argv[2] ?? 'test-results/shots');
const only = process.argv[3];
mkdirSync(out, { recursive: true });
const pages = new URL('../dist', import.meta.url).pathname;
const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader'] });

type Shot = [name: string, options: Options, act: (page: Page, s: StandIn) => Promise<void>];
const open = (hash: string) => async (page: Page) => {
  await page.evaluate((h) => (location.hash = h), hash);
  await page.waitForTimeout(900);
};
const press = (s: StandIn) => {
  s.machine.mock({ kind: 'start', pressed: true });
  s.machine.mock({ kind: 'start', pressed: false });
};

const SHOTS: Shot[] = [
  ['machine-ready', {}, async () => {}],
  ['machine-photo', { held: { up: 'D', front: 'R' } }, async (page, s) => {
    s.machine.read();
    await page.waitForTimeout(500);
  }],
  ['machine-notice', { notice: { code: 'alike', message: 'All the caps look alike, so the cameras can\'t tell how the cube sits.', fix: 'Put white up and green in front.' } }, async (_, s) => {
    s.machine.lights(30);
  }],
  ['machine-empty', { fresh: true }, async () => {}],
  ['machine-waiting', {}, async (page) => {
    await page.getByRole('button', { name: 'Solve', exact: true }).click();
  }],
  ['machine-running', {}, async (page, s) => {
    press(s);
    await page.waitForTimeout(3000);
  }],
  ['machine-solved', { speed: 4 }, async (page, s) => {
    s.machine.runs.length = 0;
    await page.reload();
    press(s);
    await page.getByText(/^Solved in/).waitFor();
  }],
  ['machine-stopped', {}, async (page, s) => {
    press(s);
    await page.waitForTimeout(2500);
    s.machine.mock({ kind: 'lid', closed: false });
    await page.waitForTimeout(500);
  }],
  ['machine-failed', { speed: 3 }, async (page, s) => {
    s.machine.mock({ kind: 'fault', fault: { kind: 'misread_sticker', index: 2 }, on: true });
    press(s);
    await page.waitForTimeout(1500);
  }],
  ['machine-scramble', {}, async (page) => {
    await page.getByRole('button', { name: 'Scramble' }).click();
    await page.waitForTimeout(400);
  }],
  ['machine-pattern', {}, async (page) => {
    await page.getByRole('button', { name: 'Pattern' }).click();
    await page.waitForTimeout(400);
  }],
  ['machine-turns', {}, async (page) => {
    await page.getByRole('button', { name: 'Turn faces' }).click();
  }],
  ['machine-lost', {}, async (page, s) => {
    s.setDown(true);
    await page.getByRole('alert').waitFor();
  }],
  ['connecting', {}, async (page) => {
    // Accepts the connection and then says nothing.
    await page.routeWebSocket('**/api/ws', () => {});
    await page.reload();
    await page.waitForTimeout(400);
  }],
  ['mock-panel', {}, async (page) => {
    await page.getByRole('button', { name: 'MOCK' }).click();
    await page.waitForTimeout(300);
  }],
  ['cameras-empty', {}, open('#/cameras')],
  ['cameras-lit', {}, async (page, s) => {
    s.machine.lights(30);
    await open('#/cameras')(page);
  }],
  ['cameras-read', {}, async (page, s) => {
    s.machine.mock({ kind: 'fault', fault: { kind: 'misread_sticker', index: 2 }, on: true });
    await open('#/cameras')(page);
    await page.getByRole('button', { name: 'Read now' }).click();
    await page.getByRole('button', { name: /^Up 3/ }).click();
    await page.getByLabel('Colors').check();
    await page.waitForTimeout(500);
  }],
  ['cube-type', {}, async (page, s) => {
    s.machine.read();
    await open('#/cube')(page);
    await page.getByLabel('Scramble or turns').fill("R U2 F' L D' B2 (R U R' U')2");
    await page.waitForTimeout(1200);
  }],
  ['cube-mistake', {}, async (page) => {
    await open('#/cube')(page);
    await page.getByLabel('Scramble or turns').fill("R U2 F' Q D' B2");
    await page.waitForTimeout(300);
  }],
  ['cube-paint', {}, async (page) => {
    await open('#/cube')(page);
    await page.getByText('Paint', { exact: true }).click();
    await page.getByRole('button', { name: /^Up 1,/ }).click();
    await page.getByText('Red', { exact: true }).locator('..').locator('..').click();
    await page.getByRole('button', { name: /^Front 1,/ }).click();
    await page.waitForTimeout(500);
  }],
  ['cube-pattern', {}, async (page) => {
    await open('#/cube')(page);
    await page.getByText('Pattern', { exact: true }).click();
    await page.getByRole('button', { name: 'Superflip' }).click();
    await page.waitForTimeout(900);
  }],
  ['tune', {}, async (page) => {
    await open('#/tune')(page);
    await page.getByRole('button', { name: 'Copy' }).click();
    await page.getByLabel('Top speed').fill('1500');
  }],
  ['tune-confirm', {}, async (page) => {
    await open('#/tune')(page);
    await page.getByLabel('Turn opposite faces together').check();
    await page.getByRole('button', { name: 'Save' }).click();
  }],
  ['tune-tips', {}, async (page) => {
    await open('#/tune')(page);
    await page.getByLabel('Tips', { exact: true }).selectOption('corner');
    await page.getByRole('button', { name: 'Save' }).click();
  }],
  ['calibrate', {}, open('#/calibrate')],
  ['calibrate-cameras', {}, async (page) => {
    await open('#/calibrate')(page);
    await page.getByRole('button', { name: 'Repeat Cameras' }).click();
    await page.waitForTimeout(800);
  }],
  ['calibrate-cutoffs', { fresh: true }, async (page) => {
    await open('#/calibrate')(page);
    await page.getByRole('button', { name: 'Start Cutoffs' }).click();
    await page.waitForTimeout(300);
  }],
  ['history', {}, open('#/history')],
  ['history-empty', { history: 0 }, open('#/history')],
  ['history-run', {}, async (page) => {
    await open('#/history/30')(page);
    await page.getByRole('button', { name: 'Replay' }).click();
    await page.waitForTimeout(1500);
  }],
  ['system', {}, open('#/system')],
];

for (const [name, options, act] of SHOTS.filter(([n]) => !only || n.startsWith(only))) {
  for (const [width, height] of [[1440, 900], [390, 844]] as const) {
    const s = await serve({ ...options, pages });
    const context = await browser.newContext({ viewport: { width, height }, hasTouch: width < 500, isMobile: width < 500 });
    const page = await context.newPage();
    page.on('pageerror', (e) => console.log(`${name} ${width}: ${e.message}`));
    page.on('console', (m) => {
      if (m.type() === 'error' && !/lost|connecting/.test(name)) console.log(`${name} ${width}: ${m.text()}`);
    });
    try {
      await page.goto(s.url);
      await page.getByRole('heading', { level: 1 }).waitFor();
      await page.waitForTimeout(700);
      await act(page, s);
      await page.waitForTimeout(250);
    } catch (e) {
      console.log(`${name} ${width}: ${(e as Error).message.split('\n').slice(0, 4).join(' ')}`);
    }
    const wide = await page.evaluate(() => document.documentElement.scrollWidth) - width;
    if (wide > 0) console.log(`${name} ${width}: ${wide} px too wide`);
    const full = !/lost|mock|connecting/.test(name);
    await page.screenshot({ path: `${out}/${name}-${width}.png`, fullPage: full });
    await context.close();
    await s.close();
  }
}
await browser.close();
