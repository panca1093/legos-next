import { expect, pair, send, test } from './studio';

test.use({ fresh: true });

test('first start: pair, make the first agent, and get its first reply', async ({ page, studio }) => {
  studio.script([[{ text: 'Hello, I am Nova.' }]], 'Nova');
  await pair(page, studio, studio.code);
  await expect(page.getByRole('heading', { name: 'Meet your first agent' })).toBeVisible();
  await page.getByLabel('Agent name').fill('Nova');
  await page.getByLabel('Harness').selectOption({ label: 'Codex' });
  await page.getByRole('button', { name: 'Start with Nova' }).click();

  await expect(page.getByLabel('Direct agents').getByText('Nova')).toBeVisible();
  await send(page, 'who are you?');
  await expect(page.getByText('Hello, I am Nova.').first()).toBeVisible();

  const again = await studio.request('/pair', { body: { code: studio.code, device_name: 'Thief', platform: 'macos' }, token: '' });
  expect(again.ok).toBe(false);
  await studio.askAs(page);
  const { items: agents } = await studio.api('/agents');
  expect(agents).toEqual([expect.objectContaining({ name: 'Nova', engine_id: 'eng_codex' })]);
  expect(JSON.stringify(await studio.api(`/agents/${agents[0].id}/chat/messages`))).toContain('Hello, I am Nova.');
});
