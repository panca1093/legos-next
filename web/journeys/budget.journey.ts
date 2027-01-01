import { expect, send, test } from './studio';

test('budget: work stops at the limit, asks, and goes on once when the limit is raised', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([[{ mcp: 'goal_propose', args: {
    title: 'Add a hello file', type: 'code', done_criteria: ['hello.txt exists with greeting'], limits: { minutes: 5, tokens: 100000 },
    checks: [{ kind: 'command', spec: { run: 'test -f hello.txt' } }],
    issues: [{ key: 'impl', agent: 'Kai', kind: 'edit', source: 'repo', title: 'Add a hello file', brief: 'Create hello.txt.' }],
  } }, { cost: 0.75 }]]);
  studio.script([[{ write: { path: 'hello.txt', content: 'hello\n' } }, { mcp: 'issue_report', args: { status: 'done', summary: 'Added' } }]], 'Kai');
  const settings = '/workspace/settings';
  const match = (await studio.request(settings)).headers.get('etag') ?? '';
  expect((await studio.request(settings, { method: 'PATCH', body: { monthly_spend_limit_usd: 0.75 }, match })).ok).toBe(true);
  const runs = async () => (await studio.api(`/runs?agent_id=${kai.id}`)).items.length;

  await studio.open(page);
  const { id } = await studio.startSession(page, 'propose a hello file');
  await page.getByRole('button', { name: 'Start task' }).click();
  await page.getByRole('button', { name: /need you/ }).first().click();
  const card = page.getByRole('button', { name: /Workspace budget exhausted/ });
  await expect(card).toBeVisible();
  await send(page, 'one more thing');
  await expect(page.getByRole('alert').filter({ hasText: /budget/i })).toBeVisible();
  expect(JSON.stringify(await studio.api(`/sessions/${id}/messages`))).not.toContain('one more thing');
  await expect.poll(() => studio.waitingForBudget()).toBe(1);
  expect(await runs()).toBe(0);

  await card.click();
  const editor = page.getByRole('dialog', { name: 'Workspace budget' });
  await editor.getByLabel('Monthly cap (USD)').fill('5');
  await editor.getByRole('button', { name: 'Save budget' }).click();
  await expect(editor).toBeHidden();
  await expect(card).toBeHidden();
  await expect(page.getByRole('button', { name: /^Accept/ }).first()).toBeVisible({ timeout: 20_000 });
  expect(await runs()).toBe(1);
});
