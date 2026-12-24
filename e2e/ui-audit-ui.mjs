#!/usr/bin/env node
// Screenshots for the v0.2.0 UI audit fixes: markdown in a reply, the branch tree, the new-session form on an existing branch; light and dark.
// Usage: node e2e/ui-audit-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots] [--prototype http://127.0.0.1:3000]
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, mkdtempSync, mkdirSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
const prototype = arg('prototype', '');
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-audit-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
chmodSync(join(dir, 'bin'), 0o755);
const markdown = ['Worktrees', '', '| Worktree | Branch | Verdict |', '|---|---|---|', '| `~/loan-platform` | `feat/LOAN-2844` | **Unused**, merged in PR #490 |', '| `~/.legos/worktrees/wt_01` | `legos/ses_01M9` | Keep, 3 commits ahead |',
  '', '1. **List what exists.** Read the refs.', '   - uncommitted changes', '   - commits not merged into `main`', '2. **Ask you to confirm.** Nothing is deleted before you say yes.', '', '```', 'git worktree list', 'git branch -d feat/LOAN-2844', '```', 'Done looks like this: a table with evidence per row.'].join('\n');
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Rhea: [[
  { tool: { sessionUpdate: 'tool_call', toolCallId: 't1', kind: 'edit', title: 'payments-api/handlers/health.go', status: 'completed', rawOutput: '+22' } },
  { tool: { sessionUpdate: 'tool_call', toolCallId: 't2', kind: 'execute', status: 'completed', title: 'cd /Users/me/loan-platform && B=(feat/LOAN-2844 feat/LOAN-2822-impl feat/LOAN-2608 chore/LOAN-2599-uat-scale-and-wiki) && for b in "${B[@]}"; do echo "git branch $b $(git rev-parse $b)" >> $OUT; done; cat $OUT' } },
  { tool: { sessionUpdate: 'tool_call', toolCallId: 't3', kind: 'execute', status: 'completed', title: 'git status --porcelain' } },
  { text: markdown }]] }));

const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };
const remote = join(dir, 'remote.git');
const repo = join(dir, 'repo');
const git = (cwd, ...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd, env, stdio: 'ignore' });
mkdirSync(remote); git(remote, 'init', '--bare', '-b', 'main');
mkdirSync(repo); git(repo, 'init', '-b', 'main'); git(repo, 'commit', '--allow-empty', '-m', 'init');
git(repo, 'remote', 'add', 'origin', remote); git(repo, 'push', 'origin', 'main');
for (const name of ['chore/LOAN-2599-uat-scale-and-wiki', 'ci/LOAN-2693-disable-trd', 'docs/epic-planner-template', 'feat/LOAN-2608', 'feat/LOAN-2822-impl', 'fix/loan-2109', 'pipeline/LOAN-2217-sync']) git(repo, 'branch', name);
const picked = join(env.HOME, 'work', 'dialog-repo');
mkdirSync(picked, { recursive: true }); git(picked, 'init', '-b', 'main'); git(picked, 'commit', '--allow-empty', '-m', 'init');
const daemonPort = await freePort();
const webPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
];
const cleanup = () => procs.forEach((p) => p.kill());
process.on('exit', cleanup);
for (const url of [`http://127.0.0.1:${daemonPort}/api/v1/health`, `http://127.0.0.1:${webPort}/`]) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) break; } catch { /* not up yet */ }
    assert(i < 100, `${url} did not start`);
    await sleep(100);
  }
}

const origin = `http://127.0.0.1:${daemonPort}`;
let token = '';
const api = async (path, method = 'GET', body, headers = {}) => {
  const response = await fetch(`${origin}/api/v1${path}`, { method, body: body && JSON.stringify(body),
    headers: { 'content-type': 'application/json', ...headers, ...(token && { authorization: `Bearer ${token}` }) } });
  const data = await response.json().catch(() => null);
  assert(response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
  return data;
};
const paired = await api('/pair', 'POST', { code, device_name: 'F1 UI', platform: 'macos' });
token = paired.token;
const space = (await api('/spaces', 'POST', { name: 'Payments' })).id;
const lead = (await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [space] })).id;
await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: space });
const source = (await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'fixture', path: repo })).id;

const session = await api(`/spaces/${space}/sessions`, 'POST', { mode: 'branch', source_id: source, from_branch: 'main', branch: 'legos/ses_01M9DTWXWJRWSQ24H6DCK4CCE2', title: 'Markdown check', lead_agent_id: lead });
await api(`/sessions/${session.id}/messages`, 'POST', { text: 'List the worktrees' }, { 'idempotency-key': 'audit-1' });

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
const shot = async (name) => { for (const theme of ['light', 'dark']) {
  await page.evaluate((value) => { localStorage.setItem('legos.theme', value); document.documentElement.classList.toggle('dark', value === 'dark'); }, theme);
  await page.screenshot({ path: join(shots, `${name}-${theme}.png`) });
} await page.evaluate(() => { localStorage.setItem('legos.theme', 'light'); document.documentElement.classList.remove('dark'); }); };
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value),
    [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  page = await context.newPage();
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.locator('.markdown table').waitFor({ timeout: 60000 });
  assert.equal(await page.locator('.markdown th').count(), 3);
  assert.equal(await page.locator('.markdown ol > li').count(), 2);
  assert.equal(await page.locator('.markdown ol').first().getAttribute('start'), '1');
  assert.equal(await page.locator('.markdown pre').count(), 1);
  const outline = (selector) => page.locator(selector).evaluate((el) => getComputedStyle(el).borderTopWidth);
  assert.deepEqual([await outline('.md-table'), await outline('.md-code')], ['0px', '0px'], 'tables and code blocks have no outline');
  assert.equal(await page.locator('.md-code figcaption').evaluate((el) => getComputedStyle(el).borderBottomWidth), '1px', 'a line sits under the code title');
  const fill = (selector) => page.locator(selector).first().evaluate((el) => getComputedStyle(el).backgroundColor);
  const [head, odd, even] = [await fill('.md-table th'), await fill('.md-table tbody tr:nth-child(1) td'), await fill('.md-table tbody tr:nth-child(2) td')];
  assert.equal(new Set([head, odd, even]).size, 3, 'the header is filled and rows alternate');
  assert(await page.getByText('|---|').count() === 0, 'raw table syntax is visible');
  await page.locator('.tool-group-toggle').click();
  await page.locator('button.tool-step').first().click();
  await shot('markdown-reply');
  step('agent reply renders a table, ordered and bullet lists, a code fence and bold');

  await shot('tree-collapsed');
  const longName = 'chore/LOAN-2599-uat-scale-and-wiki';
  await page.getByRole('searchbox', { name: 'Filter workspace' }).fill('LOAN-2599');
  const longBranch = page.getByRole('button', { name: 'chore/LOAN-2599-uat-scale-and-wiki', exact: true }).first();
  await longBranch.waitFor();
  assert.equal(await longBranch.getAttribute('title'), 'chore/LOAN-2599-uat-scale-and-wiki');
  const label = longBranch.locator('span.truncate');
  assert.equal(await label.evaluate((el) => getComputedStyle(el).textOverflow), 'ellipsis');
  assert(await label.evaluate((el) => el.scrollWidth > el.clientWidth), 'long branch name is truncated with an ellipsis');
  await shot('tree-expanded');
  await page.getByRole('searchbox', { name: 'Filter workspace' }).fill('');
  await page.getByRole('button', { name: longName, exact: true }).waitFor({ state: 'hidden' });
  step('the tree lists worktree and default branches; other branches appear when filtered');

  await page.getByRole('searchbox', { name: 'Filter workspace' }).fill('LOAN-2608');
  await page.getByRole('button', { name: 'New session on feat/LOAN-2608 in fixture' }).click();
  await page.getByRole('heading', { name: /What.s next for|What should we look into in/ }).waitFor();
  assert.match(await page.getByRole('button', { name: 'Branch', exact: true }).innerText(), /feat\/LOAN-2608/);
  await shot('new-session-existing-branch');
  assert.match(await page.getByRole('button', { name: 'Worktree mode' }).innerText(), /On branch/);
  await shot('new-session-form-existing-branch');
  step('"+" on a branch row opens a session on that existing branch');

  await page.getByRole('button', { name: 'Add space or repository' }).click();
  const modal = page.getByRole('dialog', { name: 'New space' });
  await modal.getByLabel('Space name').waitFor();
  await modal.getByRole('group', { name: 'Assigned agents' }).waitFor();
  await modal.getByText('Monthly budget · No limit').waitFor();
  await shot('add-space-new-space');
  await modal.getByRole('button', { name: 'Add repository instead' }).click();
  const repoModal = page.getByRole('dialog', { name: 'Add repository' });
  await repoModal.getByLabel('Space').waitFor();
  const source = repoModal.getByRole('radiogroup', { name: 'Repository source' });
  assert.equal(await source.getByRole('radio').count(), 3);
  assert.equal(await source.getByRole('radio', { name: /Local folder/ }).getAttribute('aria-checked'), 'true');
  for (const name of [/Clone URL/, /New repo/]) assert.equal(await source.getByRole('radio', { name }).isDisabled(), false);
  assert.equal(await page.locator('.folder-picker').count(), 0, 'folder browser starts closed');
  await repoModal.getByRole('button', { name: 'Repository folder' }).click();
  const folderDialog = page.getByRole('dialog', { name: 'Choose repository folder' });
  await folderDialog.getByText('No sub-folders').or(folderDialog.locator('.folder-picker-list button').first()).first().waitFor();
  assert.equal(await folderDialog.getByRole('button', { name: 'Use this repository' }).count(), 0);
  await shot('add-space-folder-picker');
  await folderDialog.getByRole('button', { name: 'Cancel' }).click();
  await repoModal.getByRole('button', { name: 'Repository folder' }).waitFor();
  assert.equal(await page.getByLabel('Repository name').count() + (await page.getByRole('textbox', { name: 'Default branch' }).count()), 0, 'the repository name and branch come from the repo itself');
  await shot('add-space-add-repo');
  step('the add-space dialog browses the daemon machine for a repository');
  step('the add-space dialog follows the prototype for a new space and for a repo in an existing space');

  await repoModal.getByRole('button', { name: 'New space instead' }).click();
  await page.getByRole('dialog', { name: 'New space' }).getByLabel('Space name').fill('Dialog space');
  await page.getByLabel('Description (optional)').fill('Billing repos and runbooks');
  await page.getByRole('radio', { name: 'blue' }).click();
  await page.getByLabel(/Add a repository/).check();
  await modal.getByRole('button', { name: 'Repository folder' }).click();
  await folderDialog.waitFor();
  await page.keyboard.press('Escape');
  assert.equal(await modal.getByLabel('Space name').inputValue(), 'Dialog space');
  await modal.getByRole('button', { name: 'Repository folder' }).click();
  const choose = page.locator('.folder-picker-list');
  await choose.getByRole('button', { name: 'work', exact: false }).click();
  await choose.getByRole('button', { name: 'dialog-repo', exact: false }).click();
  await page.getByRole('button', { name: 'Use this repository' }).click();
  await page.getByText(picked, { exact: false }).first().waitFor();
  await modal.getByRole('button', { name: 'Repository folder' }).click();
  await folderDialog.getByRole('button', { name: 'Cancel' }).click();
  await modal.getByText(realpathSync(picked), { exact: true }).waitFor();
  await shot('add-space-folder-chosen');
  await page.getByRole('button', { name: 'Create space' }).click();
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  const made = (await api('/spaces')).items.find((item) => item.name === 'Dialog space');
  assert.ok(made, 'the space exists');
  assert.ok((made.agent_ids || []).length > 0, 'assigned agents were saved');
  assert.equal(made.description, 'Billing repos and runbooks');
  assert.equal(made.color, 'blue');
  await page.getByRole('searchbox', { name: 'Filter workspace' }).fill('');
  await page.locator('.space-mark[data-emblem="blue"]').first().waitFor({ timeout: 15_000 });
  assert.equal(await page.locator('.space-mark[data-emblem="blue"]').count(), 1, 'the sidebar mark uses the emblem color');
  const attached = (await api(`/spaces/${made.id}/sources`)).items;
  assert.equal(attached.length, 1, 'one repository attached');
  assert.equal(attached[0].name, 'dialog-repo', 'named after the folder');
  step('the dialog creates a space with its assigned agents and an initial repository');
} catch (error) {
  failed = true;
  console.error(error);
  if (page) await page.screenshot({ path: join(shots, 'ui-audit-failure.png') }).catch(() => {});
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
