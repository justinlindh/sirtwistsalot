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
  ...[0, 1, 4, 12, 150, 10_000].map((times): Shot => [`times-${times}`, { times }, open('#/times')]),
  ['times-open', { times: 60 }, async (page, s) => {
    s.times.add({ ms: 20_330, source: 'smart_cube', machine_ms: 1420 });
    await open('#/times')(page);
    await page.getByRole('button', { name: '20.33' }).first().click();
    await page.waitForTimeout(1200);
  }],
  ['times-odd', { times: 98 }, async (page, s) => {
    for (const ms of [583_210, 21_000, 9100, 22_000]) s.times.add({ ms });
    for (let n = 1; n <= 40; n++) s.times.rename(s.times.newSession(), `Session ${n}`);
    s.times.choose(1);
    s.times.rename(1, 'One-handed with the old stickerless cube, every evening 2030');
    await open('#/times')(page);
    await page.getByRole('button', { name: /^Delete/ }).nth(4).click();
  }],
  ['times-practice', {}, async (page, s) => {
    for (let n = 0; n < 40; n++) s.times.add({ ms: 1500 + ((n * 7919) % 2500), case: ['PLL T', 'PLL Ja', 'OLL 21', 'F2L 5'][n % 4]! });
    await open('#/times')(page);
    await page.getByText('Cases', { exact: true }).click();
    await page.waitForTimeout(300);
  }],
  ['wifi-password', {}, async (page) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: /Neighbor's Wi-Fi/ }).click();
    await page.getByRole('textbox', { name: 'Password' }).fill('speedcube');
  }],
  ['wifi-joining', {}, async (page) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: /Open Sesame/ }).click();
    await page.getByRole('button', { name: 'Connect' }).click();
    await page.getByText('Connecting to').waitFor();
  }],
  ['wifi-wrong', {}, async (page) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: /Neighbor's Wi-Fi/ }).click();
    await page.getByRole('textbox', { name: 'Password' }).fill('speedcupe');
    await page.getByRole('button', { name: 'Connect' }).click();
    await page.getByText(/is wrong/).waitFor();
  }],
  ['wifi-other', {}, async (page) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: 'Another network' }).click();
  }],
  ['wifi-chosen', {}, async (page) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: 'Use its own network here' }).click();
    await page.getByText(/uses its own network/).waitFor();
  }],
  ['wifi-chosen-lost', {}, async (page, s) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: 'Use its own network here' }).click();
    await page.getByText('Opening').waitFor();
    s.setDown(true);
    await page.getByText('is changing its Wi-Fi').waitFor();
  }],
  ['wifi-cable', {}, async (page, s) => {
    s.machine.wifi.state = { ...s.machine.wifi.state, cable: true, now: { kind: 'alone' } };
    await open('#/system')(page);
  }],
  ['wifi-missing', {}, async (page, s) => {
    s.machine.wifi.state = { ...s.machine.wifi.state, now: { kind: 'missing' } };
    await open('#/system')(page);
  }],
  ['wifi-lost', {}, async (page, s) => {
    await open('#/system')(page);
    await page.getByRole('button', { name: /Open Sesame/ }).click();
    await page.getByRole('button', { name: 'Connect' }).click();
    await page.getByText('Connecting to').waitFor();
    s.setDown(true);
    await page.getByText('is changing its Wi-Fi').waitFor();
  }],
  ['wifi-own', {}, async (page, s) => {
    s.machine.mock({ kind: 'carry', away: true });
    await page.waitForTimeout(1600);
    await open('#/wifi')(page);
  }],
  ['wifi-own-password', {}, async (page, s) => {
    s.machine.mock({ kind: 'carry', away: true });
    await page.waitForTimeout(1600);
    await open('#/wifi')(page);
    await page.getByRole('button', { name: /Cube Shop/ }).click();
  }],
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
