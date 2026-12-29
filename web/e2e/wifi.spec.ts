import AxeBuilder from '@axe-core/playwright';
import { expect, open, test } from './fixture.ts';

test('joins a network, and says beforehand where to find the machine', async ({ page }) => {
  await open(page, 'System');
  await expect(page.getByText('Connected to Twist Home')).toBeVisible();
  await page.getByRole('button', { name: /Neighbor's Wi-Fi/ }).click();
  await expect(page.getByText(/Put this device on "Neighbor's Wi-Fi" too, and open http:\/\/sirtwist\.local/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Connect' })).toBeDisabled();
  await page.getByRole('textbox', { name: 'Password' }).fill('speedcube');
  await page.keyboard.press('Enter');
  await expect(page.getByText("Connecting to Neighbor's Wi-Fi")).toBeVisible();
  await expect(page.getByText("Connected to Neighbor's Wi-Fi")).toBeVisible();
});

test('a wrong password leaves it where it was, and is quickly mended', async ({ page }) => {
  await open(page, 'System');
  await page.getByRole('button', { name: /Neighbor's Wi-Fi/ }).click();
  await page.getByRole('textbox', { name: 'Password' }).fill('speedcupe');
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText('The password for "Neighbor\'s Wi-Fi" is wrong.')).toBeVisible();
  await expect(page.getByText('Connected to Twist Home')).toBeVisible();
  // The row is open again, with what was typed.
  await expect(page.getByRole('textbox', { name: 'Password' })).toHaveValue('speedcupe');
  await page.getByRole('textbox', { name: 'Password' }).fill('speedcube');
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText("Connected to Neighbor's Wi-Fi")).toBeVisible();
  await expect(page.getByText(/is wrong/)).toHaveCount(0);
});

test('open and known networks need one press, and others can be named', async ({ page }) => {
  await open(page, 'System');
  await page.getByRole('button', { name: /Open Sesame/ }).click();
  await expect(page.getByRole('textbox', { name: 'Password' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText('Connected to Open Sesame')).toBeVisible();
  await page.getByRole('button', { name: /Twist Home.*known/ }).click();
  await expect(page.getByRole('textbox', { name: 'Password' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('button', { name: /Campus/ })).toBeDisabled();
  await page.getByRole('button', { name: 'Another network' }).click();
  await page.getByLabel('Name', { exact: true }).fill('Secret Lair');
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText('"Secret Lair" is out of reach.')).toBeVisible();
});

test('forgets a network, but never the one in use', async ({ page, standIn }) => {
  await open(page, 'System');
  await expect(page.getByRole('button', { name: 'Forget Twist Home' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Forget Grandma' }).click();
  await expect(page.getByText('Grandma')).toHaveCount(0);
  expect(standIn.machine.wifi.state.known).toEqual(['Twist Home']);
});

test('when the page loses the machine on the way, it says where to go', async ({ page, standIn }) => {
  await open(page, 'System');
  await page.getByRole('button', { name: /Neighbor's Wi-Fi/ }).click();
  await page.getByRole('textbox', { name: 'Password' }).fill('speedcube');
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText("Connecting to Neighbor's Wi-Fi")).toBeVisible();
  standIn.setDown(true);
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('The machine is changing its Wi-Fi.');
  await expect(alert).toContainText('Put this device on "Neighbor\'s Wi-Fi" too, then open http://sirtwist.local');
  await expect(alert).toContainText('back on "Twist Home" within a minute');
  standIn.setDown(false);
  await expect(page.getByText("Connected to Neighbor's Wi-Fi")).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a phone in its own network sees the Wi-Fi and nothing else', async ({ page, standIn }) => {
  standIn.machine.mock({ kind: 'carry', away: true });
  await page.goto(`${standIn.url}/#/wifi`);
  await expect(page.getByRole('heading', { level: 1, name: 'Put the machine on your Wi-Fi' })).toBeVisible();
  await expect(page.getByText(/opened its own, Sir Twists-a-Lot/)).toBeVisible();
  const width = page.viewportSize()!.width;
  await page.getByRole('button', { name: /Cube Shop/ }).click();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations.map((v) => v.id)).toEqual([]);
  await page.getByRole('textbox', { name: 'Password' }).fill('speedcube');
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText('Connected to Cube Shop')).toBeVisible();
});

test('its own network can be used on purpose, and shows how to join it', async ({ page, standIn }) => {
  await open(page, 'System');
  await expect(page.getByText('hq7mkx3fwp')).toBeVisible();
  await expect(page.getByRole('img', { name: 'Code for joining Sir Twists-a-Lot' })).toBeVisible();
  await page.getByRole('button', { name: 'Use its own network here' }).click();
  await expect(page.getByText('Opening Sir Twists-a-Lot')).toBeVisible();
  standIn.setDown(true);
  await expect(page.getByRole('alert')).toContainText('Put this device on "Sir Twists-a-Lot" too, with the password hq7mkx3fwp, then open');
  standIn.setDown(false);
  await expect(page.getByText('uses its own network, Sir Twists-a-Lot, until you choose another one')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Use its own network here' })).toHaveCount(0);
  await page.getByRole('button', { name: /Twist Home.*known/ }).click();
  await page.getByRole('button', { name: 'Connect' }).click();
  await expect(page.getByText('Connected to Twist Home')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Use its own network here' })).toBeVisible();
});

test('a phone in its own network can stay there', async ({ page, standIn }) => {
  standIn.machine.mock({ kind: 'carry', away: true });
  await page.goto(`${standIn.url}/#/wifi`);
  await page.getByRole('button', { name: 'Use its own network here' }).click();
  await expect(page.getByText(/uses its own network/)).toBeVisible();
  expect(standIn.machine.wifi.state.own.chosen).toBe(true);
});

test('nothing about Wi-Fi where the machine has none to look after', async ({ page }) => {
  await page.route('**/api/wifi', (route) =>
    route.fulfill({ status: 404, json: { code: 'not_found', message: 'There is no such address.', fix: 'Reload the page.' } }),
  );
  await open(page, 'System');
  await expect(page.getByRole('heading', { name: 'Health' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Wi-Fi' })).toHaveCount(0);
});
