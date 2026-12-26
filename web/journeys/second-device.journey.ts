import { expect, fileIn, forgetNode, openSettings, pair, test } from './studio';

test('second device: it is paired, answers a question, and is shut out when removed', async ({ page, studio, browser }) => {
  studio.script([[{ permission: { kind: 'execute', title: 'Write asked.txt', write: { path: 'asked.txt', content: 'written' } } }, { text: 'Thank you.' }]]);
  await studio.open(page);
  const phone = await (await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true })).newPage();
  const { code } = await (await studio.request('/pairing-codes', { method: 'POST' })).json();
  await pair(phone, studio, code);
  await expect(phone.getByRole('heading', { name: 'Home Chat' })).toBeVisible();
  const tab = await phone.context().newPage();
  await tab.goto(studio.origin);
  await expect(tab.getByRole('heading', { name: 'Home Chat' })).toBeVisible();
  await tab.close();

  const { folder } = await studio.startSession(page, 'ask me something');
  const question = /Allow Rhea to run a command\?/;
  await expect(page.getByText(question)).toBeVisible();
  await phone.getByRole('button', { name: /items? need you/ }).first().click();
  await phone.locator('.inspector-approval summary').filter({ hasText: 'ask me something' }).click();
  await expect(phone.getByText(question)).toBeVisible();
  await phone.getByRole('button', { name: 'Allow once' }).click();
  await expect(page.getByText('Thank you.')).toBeVisible();
  await expect(page.getByText(question)).toBeHidden();
  expect(fileIn(folder, 'asked.txt')).toBe('written');

  const token = await studio.tokenOf(phone);
  expect((await studio.request('/spaces', { token })).status).toBe(200);
  await openSettings(page, 'General');
  const devices = page.getByRole('region', { name: 'Devices and terminal' });
  await devices.getByRole('button', { name: '1 other device' }).click();
  const other = devices.getByRole('listitem');
  await other.getByRole('button', { name: /^Remove / }).first().click();
  await other.getByRole('button', { name: 'Remove device' }).click();
  await expect.poll(async () => (await studio.request('/spaces', { token })).status).toBe(401);
  expect((await studio.request('/spaces')).status).toBe(200);

  const laptop = await (await browser.newContext()).newPage();
  await pair(laptop, studio, (await (await studio.request('/pairing-codes', { method: 'POST' })).json()).code);
  await expect(laptop.getByRole('button', { name: 'Account menu' })).toBeVisible();
  const forgotten = await studio.tokenOf(laptop);
  expect((await studio.request('/spaces', { token: forgotten })).status).toBe(200);
  await forgetNode(laptop);
  await expect(laptop.getByRole('button', { name: 'I have a pairing code' })).toBeVisible();
  await expect.poll(async () => (await studio.request('/spaces', { token: forgotten })).status).toBe(401);
});
