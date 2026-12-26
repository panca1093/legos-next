import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, openSettings, test } from './studio';

test('tools: a server and a skill reach the agent that has them, and no other', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([[{ text: 'Rhea is here.' }]]);
  studio.script([[{ text: 'Kai is here.' }]], 'Kai');
  const ran = join(studio.dir, 'notes-ran');
  const command = studio.program('notes-server', `touch '${ran}'
while IFS= read -r line; do case "$line" in
*initialize*) echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}';;
*tools/list*) echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"read_notes"}]}}';;
esac; done`);
  await studio.open(page);

  await openSettings(page, 'Apps & MCP');
  await page.getByRole('navigation', { name: 'Apps & MCP sections' }).getByRole('button', { name: 'Add app', exact: true }).click();
  await page.getByRole('button', { name: 'Add MCP server' }).click();
  await page.getByLabel('Server name').fill('Notes');
  await page.getByLabel('Transport').selectOption('stdio');
  await page.getByLabel('Shell command').fill(command);
  await page.getByRole('button', { name: 'Add server' }).click();
  await expect(page.getByText('Unconfirmed')).toBeVisible();
  expect(existsSync(ran)).toBe(false);
  await page.getByRole('button', { name: 'Review command' }).click();
  await page.getByRole('button', { name: 'Confirm command' }).click();
  await page.getByRole('button', { name: 'Test connection', exact: true }).first().click();
  await expect(page.getByText('read_notes')).toBeVisible();
  await page.getByRole('navigation', { name: 'Connection sections' }).getByRole('button', { name: 'Agent access' }).click();
  await page.getByLabel('Studio grant for Kai').selectOption('exclude');
  await expect(page.getByText('Excluded from Studio sessions')).toBeVisible();

  await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Skills', exact: true }).click();
  await page.getByRole('button', { name: /^Write one/ }).click();
  await page.getByLabel('Skill name').fill('Tidy Notes');
  await page.getByLabel('Instructions').fill('Keep the notes tidy.');
  await page.getByLabel(/Executable content requires/).uncheck();
  await page.getByRole('button', { name: 'Create skill', exact: true }).click();
  const access = (name: string) => page.getByRole('group', { name: `${name} access`, exact: true });
  await access('Rhea').getByRole('button', { name: 'Assign', exact: true }).click();
  await expect(access('Rhea').getByRole('button', { name: 'Unassign' })).toBeVisible();

  /** What the engine was given when the session of this agent started. */
  const given = async (lead?: string) => {
    const session = await studio.api(`/spaces/${studio.space}/sessions`, { mode: 'none', title: 'Tools', lead_agent_id: lead });
    await studio.api(`/sessions/${session.id}/messages`, { text: 'hello' });
    await expect.poll(async () => JSON.stringify(await studio.api(`/sessions/${session.id}/messages`))).toContain('is here.');
    return readFileSync(join(studio.dir, 'engine-sessions.log'), 'utf8').trim().split('\n').at(-1)!;
  };
  const rhea = (await studio.api('/agents')).items.find((agent: { name: string }) => agent.name === 'Rhea');
  const [hers, his] = [await given(rhea.id), await given(kai.id)];
  expect(hers).toContain('Notes');
  expect(hers).toContain('tidy-notes');
  expect(his).not.toContain('Notes');
  expect(his).not.toContain('tidy-notes');

  studio.quit();
  await access('Kai').getByRole('button', { name: 'Assign', exact: true }).click();
  await expect(page.getByRole('alert').first()).toBeVisible();
  await expect(access('Kai').getByText('Unassigned')).toBeVisible();
});
