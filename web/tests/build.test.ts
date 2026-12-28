import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

const src = new URL('../src', import.meta.url).pathname;

it('never pulls the stand-in into the page', () => {
  expect(existsSync(src)).toBe(true);
  for (const file of readdirSync(src, { recursive: true, encoding: 'utf8' })) {
    if (!/\.(ts|svelte)$/.test(file)) continue;
    expect(readFileSync(join(src, file), 'utf8'), file).not.toMatch(/from ['"][^'"]*\/dev\//);
  }
});
