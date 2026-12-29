import { fileURLToPath } from 'node:url';
import { test as base, expect, type Page } from '@playwright/test';
import type { Options } from '../dev/machine.ts';
import { serve, type StandIn } from '../dev/server.ts';

const pages = fileURLToPath(new URL('../dist', import.meta.url));

/** Every test gets a machine of its own. `options` changes how it begins. */
export const test = base.extend<{ options: Options; standIn: StandIn }>({
  options: [{ speed: 4 }, { option: true }],
  standIn: async ({ options }, use) => {
    const s = await serve({ ...options, pages });
    await use(s);
    await s.close();
  },
  page: async ({ page, standIn }, use) => {
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(standIn.url);
    await expect(page.getByRole('status').filter({ hasText: /Ready|Open/ })).toBeVisible();
    await use(page);
    expect(errors).toEqual([]);
  },
});

export { expect };

export async function open(page: Page, name: string): Promise<void> {
  const menu = page.getByRole('navigation', { name: 'Pages' });
  const link = menu.locator('a').filter({ hasText: name });
  // On a phone some pages are behind More.
  if (!(await link.isVisible())) await menu.getByRole('button', { name: 'More' }).click();
  await link.click();
  await expect(link).toHaveAttribute('aria-current', 'page');
}

export function tapStart(s: StandIn): void {
  s.machine.mock({ kind: 'start', pressed: true });
  s.machine.mock({ kind: 'start', pressed: false });
}

/** Opens the lid and the lever, as hands do before they reach in. */
export function openUp(s: StandIn): void {
  s.machine.mock({ kind: 'lid', closed: false });
  s.machine.mock({ kind: 'lever', closed: false });
}

/** The 3D cube shows exactly what is in the machine, and has stopped moving. */
export async function cubeMatches(page: Page, s: StandIn): Promise<void> {
  const cube = page.getByTestId('cube');
  await expect(cube).toHaveAttribute('data-drawing', 'false');
  await expect(cube).toHaveAttribute('data-cube', s.machine.trueCube!);
}
