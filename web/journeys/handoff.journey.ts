import { expect, send, test } from './studio';

const offer = (title: string) => ({ mcp: 'handoff', args: { agent: 'Kai', title, summary: `${title}.`, reason: 'Kai knows it.', brief: `${title} and report.` } });

test('handoff: a declined offer starts nothing, an accepted one works apart and reports back', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([
    [offer('Paint the shed'), { text: 'Kai can paint the shed in a separate session.' }],
    [offer('Audit the login'), { text: 'Let Kai audit the login flow.' }],
  ]);
  studio.script([[{ text: 'The login is sound.' }]], 'Kai');
  studio.script([[{ text: 'I checked Kai’s audit. The login is sound.' }]], 'Rhea/home if Task report for the owner');
  await studio.open(page);
  const { id } = await studio.startSession(page, 'give work away');
  const card = (title: string) => page.getByTestId('handoff-card').filter({ hasText: title });
  const sessions = async () => (await studio.api(`/spaces/${studio.space}/sessions`)).items;

  const firstReply = page.locator('.agent-message').filter({ hasText: 'Kai can paint the shed in a separate session.' });
  await expect(firstReply.getByTestId('handoff-card')).toContainText('Paint the shed');
  await expect(page.locator('.chat-column header', { hasText: 'Legos' })).toHaveCount(0);
  await card('Paint the shed').getByRole('button', { name: 'Decline' }).click();
  await expect(card('Paint the shed')).toContainText('Declined');
  expect(await sessions()).toHaveLength(1);

  await send(page, 'offer the audit');
  await card('Audit the login').getByRole('button', { name: 'Start', exact: true }).click();
  await expect(card('Audit the login')).toContainText('The login is sound.');
  await expect(page.locator('.agent-message').getByText('I checked Kai’s audit. The login is sound.')).toBeVisible();

  const made = (await sessions()).filter((session: { id: string }) => session.id !== id);
  expect(made).toEqual([expect.objectContaining({ lead_agent_id: kai.id })]);
  // Only the handoff works apart; the chat that offered it is in the repository folder.
  expect(studio.worktrees()).toHaveLength(1);
  const messages = JSON.stringify(await studio.api(`/sessions/${id}/messages`));
  expect(messages).toContain('I checked Kai’s audit. The login is sound.');
  expect(messages).not.toContain('Kai finished');
});

test('handoff: the Activity of a long conversation ends with its newest message', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([[{ text: 'Noted.' }]], 'Kai');
  const from = await studio.api(`/spaces/${studio.space}/sessions`, { mode: 'none' });
  const { id } = await studio.api('/handoffs', { chat_kind: 'session', chat_id: from.id, title: 'Audit the login', brief: 'Audit it.', agent_id: kai.id });
  await studio.api(`/handoffs/${id}/accept`, {});
  const session = async () => (await studio.api(`/handoffs/${id}`)).session_id;
  const idle = () => expect.poll(async () => (await studio.api(`/sessions/${await session()}`)).busy).toBeFalsy();
  await idle();
  // More than one page of the server, which holds 50 messages.
  for (let turn = 1; turn <= 26; turn++) {
    await studio.api(`/sessions/${await session()}/messages`, { text: `question ${turn}` });
    await idle();
  }
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: /Audit the login/ }).first().click();
  await expect(page.getByRole('region', { name: 'Activity' })).toContainText('question 26');
});

test('handoff: an open handoff TaskPage refreshes its Context popover when a new turn finishes', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([
    [
      { tool: { sessionUpdate: 'usage_update', used: 10000, size: 200000 } },
      { text: 'First audit pass.' },
      { usage: { inputTokens: 800, outputTokens: 200, totalTokens: 1000, cachedReadTokens: 0 } },
    ],
  ], 'Kai');
  studio.script([
    [
      { tool: { sessionUpdate: 'usage_update', used: 42000, size: 200000 } },
      { text: 'Follow-up pass done.' },
      { usage: { inputTokens: 1000, outputTokens: 200, totalTokens: 6200, cachedReadTokens: 5000 } },
    ],
  ], 'Kai/home if check one more endpoint');
  studio.script([[{ text: 'Audit reported.' }]], 'Rhea/home if Task report for the owner');
  const from = await studio.api(`/spaces/${studio.space}/sessions`, { mode: 'none' });
  const { id } = await studio.api('/handoffs', { chat_kind: 'session', chat_id: from.id, title: 'Live handoff usage', brief: 'Audit live.', agent_id: kai.id });
  await studio.api(`/handoffs/${id}/accept`, {});
  const session = (await studio.api(`/handoffs/${id}`)).session_id;
  await expect.poll(async () => (await studio.api(`/sessions/${session}`)).busy).toBeFalsy();

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: /Live handoff usage/ }).first().click();
  await expect(page.getByRole('region', { name: 'Activity' })).toContainText('First audit pass.');

  // Trigger a second turn in the handoff's session while the TaskPage stays open.
  await studio.api(`/sessions/${session}/messages`, { text: 'check one more endpoint' });
  await expect(page.getByRole('region', { name: 'Activity' })).toContainText('Follow-up pass done.');

  const trigger = page.locator('.task-page .lx-ctx-trigger');
  await expect(trigger).toBeVisible();
  await trigger.click();
  const panel = page.getByRole('dialog', { name: 'Context usage' });
  await expect(panel).toContainText('21% used');
  await expect(panel).toContainText('42k / 200k');
  await expect(panel).toContainText('2,700');
});
