import { expect, send, test } from './studio';

const offer = (title: string) => ({ mcp: 'handoff', args: { agent: 'Kai', title, summary: `${title}.`, reason: 'Kai knows it.', brief: `${title} and report.` } });

test('handoff: a declined offer starts nothing, an accepted one works apart and reports back', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([[offer('Paint the shed')], [offer('Audit the login')]]);
  studio.script([[{ text: 'The login is sound.' }]], 'Kai');
  await studio.open(page);
  const { id } = await studio.startSession(page, 'give work away');
  const card = (title: string) => page.getByTestId('handoff-card').filter({ hasText: title });
  const sessions = async () => (await studio.api(`/spaces/${studio.space}/sessions`)).items;

  await card('Paint the shed').getByRole('button', { name: 'Decline' }).click();
  await expect(card('Paint the shed')).toContainText('Declined');
  expect(await sessions()).toHaveLength(1);

  await send(page, 'offer the audit');
  await card('Audit the login').getByRole('button', { name: 'Start', exact: true }).click();
  await expect(card('Audit the login')).toContainText('The login is sound.');
  await expect(page.getByText(/^Kai finished/)).toBeVisible();

  const made = (await sessions()).filter((session: { id: string }) => session.id !== id);
  expect(made).toEqual([expect.objectContaining({ lead_agent_id: kai.id })]);
  // Only the handoff works apart; the chat that offered it is in the repository folder.
  expect(studio.worktrees()).toHaveLength(1);
  expect(JSON.stringify(await studio.api(`/sessions/${id}/messages`))).toContain('Kai finished');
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
