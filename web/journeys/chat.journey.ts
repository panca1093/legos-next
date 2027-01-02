import { expect, openSettings, send, test } from './studio';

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
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([
    [
      { tool: { sessionUpdate: 'usage_update', used: 12000, size: 258400 } },
      { tool: { sessionUpdate: 'usage_update', used: 32872, size: 258400 } },
      { mcp: 'goal_propose', args: {
        title: 'Side task from session', type: 'research',
        done_criteria: ['Done'], checks: [],
        issues: [{ key: 'read', agent: 'Kai', kind: 'read', title: 'Read files', brief: 'Read.' }],
      } },
      { text: 'Checked the refunds.' },
      { usage: { inputTokens: 33045, outputTokens: 56, totalTokens: 65685, cachedReadTokens: 32584 } },
    ],
  ], 'Rhea');
  studio.script([
    [
      { tool: { sessionUpdate: 'usage_update', used: 32872, size: 258400 } },
      { text: 'Side task is ready.' },
      { usage: { inputTokens: 1000, outputTokens: 100, totalTokens: 1100, cachedReadTokens: 0 } },
    ],
  ], 'Rhea/home if Task report for the owner');
  studio.script([
    [
      { tool: { sessionUpdate: 'usage_update', used: 99000, size: 200000 } },
      { mcp: 'issue_report', args: { status: 'done', summary: 'Side task done.' } },
      { usage: { inputTokens: 9000, outputTokens: 999, totalTokens: 9999, cachedReadTokens: 0 } },
    ],
  ], 'Kai');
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

  // Start the proposed goal so its issue run shares this session_id; session popover must ignore issue runs.
  const [goal] = (await studio.api(`/spaces/${studio.space}/goals`)).items;
  expect(kai.id).toBeTruthy();
  await studio.api(`/goals/${goal.id}/start`, {});
  await expect.poll(async () => (await studio.api(`/goals/${goal.id}`)).status).toBe('review');
  await expect(page.locator('.agent-message').last()).toContainText('Side task is ready.');

  const trigger = page.locator('.conversation .lx-ctx-trigger');
  await expect(trigger).toBeVisible();
  await trigger.click();
  const panel = page.getByRole('dialog', { name: 'Context usage' });
  await expect(panel).toContainText('13% used');
  await expect(panel).toContainText('32.9k / 258k');
  await expect(panel).toContainText('49%');
  await expect(panel).toContainText('37,459');
  await expect(panel).not.toContainText('99k / 200k');
  await page.keyboard.press('Escape');
  await expect(panel).toBeHidden();

  // Agent chat (Home chat) keeps its own runs apart from the session's runs.
  await page.getByRole('complementary', { name: 'Workspace tree' }).getByRole('button', { name: 'Home chat' }).first().click();
  await expect(page.locator('.agent-message').last()).toContainText('Nice to meet you, Owner.');
  await send(page, 'hello home');
  await expect(page.locator('.agent-message').last()).toContainText('Home chat reply.');
  await page.locator('.conversation .lx-ctx-trigger').click();
  await expect(panel).toContainText('Context unknown');
  await expect(panel).toContainText('0%');
  await expect(panel).toContainText('1,000');
});

test('chat: the harness dropdown stays open on a click inside it', async ({ page, studio }) => {
  await studio.open(page);
  await openSettings(page, 'General');
  await page.getByRole('button', { name: /^Open/ }).click();
  await page.getByRole('button', { name: 'Edit', exact: true }).first().click();
  await page.getByRole('button', { name: /^Model/ }).click();
  const dropdown = page.getByRole('button', { name: /^Choose harness and model/ });
  await dropdown.click();
  // The empty edge of the list takes no focus of its own.
  await page.locator('[aria-label="Models"]').click({ position: { x: 1, y: 1 } });
  await expect(dropdown).toHaveAttribute('aria-expanded', 'true');
  await dropdown.click();
  await expect(dropdown).toHaveAttribute('aria-expanded', 'false');
});
