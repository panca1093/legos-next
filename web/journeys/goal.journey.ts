import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, send, test } from './studio';

const report = { mcp: 'issue_report', args: { status: 'done', summary: 'Added the file' } };

test('goal: proposed, started, repaired after a failed check, read and accepted as a pull request', async ({ page, studio }) => {
  await studio.agent('Kai', 'Builder');
  studio.script([[{ text: 'Ready.' }], [{ mcp: 'goal_propose', args: {
    title: 'Add a hello file', type: 'code', limits: { minutes: 5, tokens: 100000 },
    checks: [{ kind: 'command', spec: { run: 'test -f hello.txt' } }],
    issues: [{ key: 'impl', agent: 'Kai', kind: 'edit', source: 'repo', title: 'Add a hello file', brief: 'Create hello.txt.' }],
  } }]]);
  studio.script([[{ write: { path: 'wrong.txt', content: 'oops\n' } }, report]], 'Kai');
  studio.script([[{ write: { path: 'hello.txt', content: 'hello\n' } }, report]], 'Kai/home if Check failed');
  await studio.open(page);
  await studio.startSession(page, 'be ready');
  await expect(page.getByText('Ready.')).toBeVisible();

  await send(page, 'propose a hello file');
  await page.getByRole('button', { name: 'Start goal' }).click();
  const accept = page.getByRole('button', { name: 'Accept and open PR' });
  await expect(accept).toBeVisible({ timeout: 20_000 });
  expect(studio.git('ls-remote', '--heads', 'origin').trim().split('\n')).toHaveLength(1);

  const [goal] = (await studio.api(`/spaces/${studio.space}/goals`)).items;
  const stray = join(studio.worktrees().at(-1)!, 'stray.txt');
  writeFileSync(stray, 'made after the checks\n');
  await page.getByRole('button', { name: 'Preview diff' }).first().click();
  const files = page.getByRole('combobox').filter({ hasText: 'hello.txt' });
  await expect(files).toBeVisible();
  await expect(files).not.toContainText('stray.txt');
  rmSync(stray);

  await page.getByRole('tab', { name: /be ready/ }).click();
  await accept.click();
  await expect(page.getByText('PR #42 opened').first()).toBeVisible();
  const { candidate } = await studio.api(`/goals/${goal.id}`);
  const pushed = studio.git('ls-remote', '--heads', 'origin', candidate.branch).split('\t')[0];
  expect(pushed).toBe(candidate.sha);
  expect(studio.git('ls-tree', '--name-only', pushed)).toContain('hello.txt');
  const asked = readFileSync(join(studio.dir, 'gh.log'), 'utf8').split('\n').filter((line) => line.startsWith('pr create'));
  expect(asked).toHaveLength(1);
  expect(asked[0]).toContain(candidate.branch);
});
