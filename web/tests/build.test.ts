import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

const src = new URL('../src', import.meta.url).pathname;

it('carries the name plate of the design, unchanged', () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
  expect(read('../src/assets/name-plate.svg')).toBe(read('../../docs/images/name-plate.svg'));
});

it('never pulls the stand-in into the page', () => {
  expect(existsSync(src)).toBe(true);
  for (const file of readdirSync(src, { recursive: true, encoding: 'utf8' })) {
    if (!/\.(ts|svelte)$/.test(file)) continue;
    expect(readFileSync(join(src, file), 'utf8'), file).not.toMatch(/from ['"][^'"]*\/dev\//);
  }
});
