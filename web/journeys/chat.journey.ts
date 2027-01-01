import { expect, send, test } from './studio';

test('chat: a reply grows, one is stopped, and history is there once', async ({ page, studio }) => {
  studio.script([
    [{ text: 'First piece. ' }, studio.hold('second'), { text: 'Second piece. ' }, studio.hold('end'), { text: 'The end.' }],
    [{ text: 'Working on it. ' }, studio.hold('never'), { text: 'Should not be said.' }],
  ]);
  await studio.open(page);
  const { id } = await studio.startSession(page, 'explain the plan');
  const reply = page.locator('.agent-message').last();
  const working = page.getByRole('status').filter({ hasText: 'Responding' });

  await expect(reply).toContainText('First piece.');
  await expect(reply).not.toContainText('Second piece.');
  studio.release('second');
  await expect(reply).toContainText('First piece. Second piece.');
  await expect(working).toBeVisible();
  studio.release('end');
  await expect(reply).toContainText('First piece. Second piece. The end.');
  await expect(working).toBeHidden();

  await send(page, 'now do it');
  await expect(reply).toContainText('Working on it.');
  await page.getByRole('button', { name: /^Stop/ }).click();
  await expect(reply).toContainText('Stopped');
  // Stopping ends the engine; the next one starts its script again.
  studio.script([[{ text: 'Still here.' }]]);
  studio.release('never');

  await send(page, 'are you there?');
  await expect(reply).toContainText('Still here.');
  await expect(working).toBeHidden();

  // Words quoted from a reply stand above the message that quotes them.
  await reply.getByText('Still here.').selectText();
  await page.getByRole('toolbar', { name: 'Selection actions' }).getByRole('button', { name: /^Quote/ }).click();
  await send(page, 'what does that mean?');
  const quoting = page.locator('.user-message').filter({ hasText: 'what does that mean?' });
  await expect(quoting.getByRole('button', { name: 'Still here.' })).toBeVisible();
  await expect(working).toBeHidden();

  await page.reload();
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await page.getByRole('complementary', { name: 'Workspace tree' }).getByRole('button', { name: /explain the plan/ }).first().click();
  await expect(quoting.getByRole('button', { name: 'Still here.' })).toBeVisible();
  for (const text of ['explain the plan', 'now do it', 'are you there?', 'what does that mean?']) {
    await expect(page.locator('.user-message').getByText(text, { exact: true })).toHaveCount(1);
  }
  await expect(page.getByText('First piece. Second piece. The end.')).toHaveCount(1);
  await expect(page.getByText('Should not be said.')).toHaveCount(0);

  const saved = JSON.stringify(await studio.api(`/sessions/${id}/messages`));
  expect(saved.split('Second piece.')).toHaveLength(2);
  expect(saved).not.toContain('Should not be said.');
});

test('chat: a server that goes away while a chat loads is found again', async ({ page, studio }) => {
  studio.script([[{ text: 'Ready.' }]]);
  await studio.open(page);
  const { id } = await studio.startSession(page, 'before the crash');
  await expect(page.getByText('Ready.')).toBeVisible();
  await page.getByRole('button', { name: 'New session', exact: true }).first().click();
  await expect(page.getByLabel('First message')).toBeVisible();

  studio.freeze();
  const loading = page.waitForRequest((request) => request.url().includes(`/sessions/${id}/messages`));
  await page.getByRole('complementary', { name: 'Workspace tree' }).getByRole('button', { name: /before the crash/ }).first().click();
  await loading;
  // The engine went with the server; the next one starts its script again.
  studio.script([[{ text: 'Back again.' }]]);
  await studio.crash();

  await expect(page.getByTitle(/^Daemon · /)).not.toContainText(/offline|connecting/, { timeout: 15_000 });
  await expect(page.locator('.user-message').getByText('before the crash', { exact: true })).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await send(page, 'after the crash');
  await expect(page.locator('.agent-message').last()).toContainText('Back again.');
});

test('chat: context popover under the shared composer shows context, cache and counted tokens per conversation', async ({ page, studio }) => {
  studio.script([
    [
      { tool: { sessionUpdate: 'usage_update', used: 12000, size: 258400 } },
      { tool: { sessionUpdate: 'usage_update', used: 32872, size: 258400 } },
      { text: 'Checked the refunds.' },
      { usage: { inputTokens: 33045, outputTokens: 56, totalTokens: 65685, cachedReadTokens: 32584 } },
    ],
  ], 'Rhea');
  studio.script([
    [
      { text: 'Home chat reply.' },
      { usage: { inputTokens: 800, outputTokens: 200, totalTokens: 1000, cachedReadTokens: 0 } },
    ],
  ], 'Rhea/home');
  await studio.api('/home');
  await studio.request('/home/name', { method: 'PUT', body: { name: 'Owner' } });
  await studio.open(page);
  await studio.startSession(page, 'check refunds');
  await expect(page.locator('.agent-message').last()).toContainText('Checked the refunds.');

  const trigger = page.locator('.conversation .lx-ctx-trigger');
  await expect(trigger).toBeVisible();
  await trigger.click();
  const panel = page.getByRole('dialog', { name: 'Context usage' });
  await expect(panel).toContainText('13% used');
  await expect(panel).toContainText('32.9k / 258k');
  await expect(panel).toContainText('50%');
  await expect(panel).toContainText('36,359');
  await page.keyboard.press('Escape');
  await expect(panel).toBeHidden();

  // Agent chat (Home chat) keeps its own runs apart from the session's runs.
  await page.getByRole('complementary', { name: 'Workspace tree' }).getByRole('button', { name: 'Home chat' }).first().click();
  await send(page, 'hello home');
  await expect(page.locator('.agent-message').last()).toContainText('Home chat reply.');
  await page.locator('.conversation .lx-ctx-trigger').click();
  await expect(panel).toContainText('Context unknown');
  await expect(panel).toContainText('0%');
  await expect(panel).toContainText('1,000');
});
