// Cuts the crowned cube out of the name plate, for the browser tab and the home screen: `npm run icons`.
import { readFileSync, writeFileSync } from 'node:fs';
import { chromium } from '@playwright/test';

const web = new URL('..', import.meta.url).pathname;
const plate = readFileSync(`${web}src/assets/name-plate.svg`, 'utf8');

/** The cube and its crown lie left of this, and the name right of it. */
const NAME_STARTS = 21;
const CENTER = [12.8, 12.2] as const;
const PLATE = /<g id="plate"><path fill="(#\w+)"/.exec(plate)![1]!;

const parts = [...plate.matchAll(/<g id="(\w+)"><path fill="(#\w+)" fill-rule="evenodd" d="([^"]+)"/g)]
  .filter(([, id]) => id !== 'plate')
  .map(([, , fill, d]) => {
    // Each closed outline is on its own, so the ones of the name can be left out.
    const outlines = d!.split(/(?=M)/).filter((o) => Number(/^M\s*([\d.]+)/.exec(o)?.[1]) < NAME_STARTS);
    return `<path fill="${fill}" fill-rule="evenodd" d="${outlines.join('')}"/>`;
  })
  .join('');

/** `room` is the size of the square around the cube, which is 19.8 high. */
function icon(room: number, radius: number): string {
  const [x, y] = [CENTER[0] - room / 2, CENTER[1] - room / 2];
  const box = `x="${x.toFixed(2)}" y="${y.toFixed(2)}" width="${room}" height="${room}"`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${x.toFixed(2)} ${y.toFixed(2)} ${room} ${room}"><rect ${box} rx="${radius}" fill="${PLATE}"/>${parts}</svg>`;
}

writeFileSync(`${web}public/icon.svg`, icon(21.2, 3.2));
const browser = await chromium.launch();
for (const [name, size, room] of [
  ['icon-192', 192, 25.3],
  ['icon-512', 512, 25.3],
  // Phones cut these to their own shape, and keep only the middle four fifths for certain.
  ['icon-maskable-512', 512, 32.9],
  ['apple-touch-icon', 180, 26.6],
] as const) {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  await page.setContent(`<style>body{margin:0}svg{display:block;width:100vw}</style>${icon(room, 0)}`);
  await page.screenshot({ path: `${web}public/${name}.png` });
  await page.close();
}
await browser.close();
