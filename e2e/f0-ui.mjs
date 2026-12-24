#!/usr/bin/env node
// F0 UI acceptance in system Chrome against a fresh daemon with the scripted fake engine.
// Usage: node e2e/f0-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots]
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { fakeCodexLogin, startCodex, addTestRepo } from './onboarding.mjs';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-f0-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
fakeCodexLogin(join(dir, 'bin'));
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Codex: [
  [{ text: 'Welcome to ' }, { permission: { kind: 'execute', title: 'Run test command' } }, { text: 'the F0 test space.' }],
  [{ text: 'Session reply. ' }, { permission: { kind: 'execute', title: 'Run session command' } }, { sleep_ms: 300 }, { text: 'Done after approval.' }],
] }));
const env = { ...process.env, SHELL: '/usr/bin/false', HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'), LEGOS_FAKE_PROMPT_LOG: join(dir, 'prompts') };

const repo = join(dir, 'repo');
mkdirSync(repo);
const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: repo, env, stdio: 'ignore' });
git('init', '-b', 'main');
git('commit', '--allow-empty', '-m', 'init');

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

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
try {
  page = await (await browser.newContext({ viewport: { width: 1440, height: 860 } })).newPage();
  await page.goto(`http://127.0.0.1:${webPort}/`);

  await page.getByRole('heading', { name: 'Hand off the work. Keep the decisions.' }).waitFor();
  await page.screenshot({ path: join(shots, 'f0-ui-onboarding-welcome.png') });
  await page.getByRole('button', { name: 'I have a pairing code' }).click();
  await page.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  await page.getByLabel('Server address').fill(`http://127.0.0.1:${daemonPort}`);
  await page.getByLabel('Code character 1').fill('ZZZZZZ');
  await page.screenshot({ path: join(shots, 'f0-ui-onboarding-connect.png') });
  await page.getByRole('button', { name: /^Pair/ }).click();
  await page.getByRole('alert').waitFor();
  step('a wrong pairing code is refused with a visible error');
  await page.getByLabel('Code character 1').fill(code);
  await page.getByRole('button', { name: /^Pair/ }).click();
  await startCodex(page);
  await page.getByRole('textbox', { name: 'Message' }).fill('Hello');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.getByText('the F0 test space.').first().waitFor();
  assert.match(await page.locator('time').first().innerText(), /^(just now|\d+ minutes? ago)$/);
  await page.screenshot({ path: join(shots, 'f0-ui-chat-light.png') });
  step('agent chat shows a streamed reply with a relative timestamp; read-only chats reject permissions');

  await addTestRepo(page, repo);
  await page.reload();
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await page.getByRole('button', { name: 'New session', exact: true }).click();
  await page.getByRole('heading', { name: /What.s next for/ }).waitFor();
  const mode = page.getByRole('button', { name: 'Worktree mode' });
  await mode.waitFor();
  await mode.click();
  assert.equal(await page.getByRole('menuitemradio', { name: /New worktree/ }).getAttribute('aria-checked'), 'true', 'new worktree is default');
  assert.equal(await page.getByRole('menuitemradio', { name: /On branch/ }).isDisabled(), false, 'on branch is available');
  await page.screenshot({ path: join(shots, 'f0-ui-new-session.png') });
  await page.getByRole('menuitemradio', { name: /On branch/ }).click();
  assert.match(await page.getByRole('button', { name: 'Branch', exact: true }).innerText(), /main/);
  await sleep(300);
  await page.screenshot({ path: join(shots, 'f0-ui-new-session-checkout.png') });
  await page.evaluate(() => document.documentElement.classList.add('dark'));
  await page.screenshot({ path: join(shots, 'f0-ui-new-session-checkout-dark.png') });
  await page.evaluate(() => document.documentElement.classList.remove('dark'));
  await mode.click();
  await page.getByRole('menuitemradio', { name: /New worktree/ }).click();
  await page.getByLabel('First message').fill('run the session command');
  await page.getByRole('button', { name: 'Start session' }).click();
  await page.getByText(/Allow Codex to .*\?/).first().waitFor();
  assert.equal(await page.getByText('Welcome to', { exact: false }).count() > 0, true, 'text streamed before the approval card');
  await page.screenshot({ path: join(shots, 'f0-ui-permission.png') });
  assert.equal(await page.locator('.permission-head').first().evaluate((el) => getComputedStyle(el).borderBottomWidth), '1px', 'a line sits under the approval title');
  await page.getByRole('button', { name: 'Allow once' }).first().click();
  await page.getByText('the F0 test space.').waitFor();
  assert.equal(await page.locator('.permission-card').count(), 0, 'the answered approval leaves no card or "Legos" message');
  step('repo card → worktree modes → new worktree session → approval card → allow once → reply completes');

  const reopen = async () => {
    await page.getByRole('button', { name: 'Sessions & code' }).click();
    const tree = page.getByRole('complementary', { name: 'Workspace tree' });
    const expand = tree.getByRole('button', { name: /^Expand conversations/ }).first();
    const row = tree.getByRole('button', { name: /run the session command/ }).first();
    await expand.or(row).first().waitFor();
    if (await expand.count()) await expand.click();
    await row.click();
    await page.locator('.user-message').getByText('run the session command', { exact: true }).waitFor();
    await page.getByText('the F0 test space.').waitFor();
  };
  await page.reload();
  await reopen();
  assert.equal(await page.getByText('the F0 test space.').count(), 1, 'history is not duplicated after reload');
  step('reload keeps history exactly once');

  await page.evaluate(() => localStorage.setItem('legos.theme', 'dark'));
  await page.reload();
  await page.waitForSelector('html.dark');
  await reopen();
  await page.screenshot({ path: join(shots, 'f0-ui-chat-dark.png') });
  step('dark theme renders the same session');

  const tree = page.getByRole('complementary', { name: 'Workspace tree' });
  git('branch', 'branch-from-git');
  // A poll that started before the branch existed must not count.
  const refreshed = page.waitForResponse(async (response) => /\/sources\/[^/]+\/branches/.test(response.url()) && response.ok()
    && (await response.text()).includes('branch-from-git'));
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await refreshed;
  await page.getByRole('searchbox', { name: 'Filter workspace' }).fill('branch-from-git');
  const externalBranch = tree.getByText('branch-from-git', { exact: true }).first();
  await externalBranch.waitFor();
  git('branch', '-d', 'branch-from-git');
  await externalBranch.waitFor({ state: 'hidden', timeout: 12_000 });
  await page.getByRole('searchbox', { name: 'Filter workspace' }).fill('');
  step('external Git branch changes update the open sidebar without reloading');

  await tree.getByRole('button', { name: 'New session', exact: true }).click();
  const attachments = page.getByRole('button', { name: 'Attachments' });
  await attachments.click();
  await page.getByRole('button', { name: 'Attach files', exact: true }).waitFor();
  await page.keyboard.press('Escape');
  assert.equal(await attachments.getAttribute('aria-expanded'), 'false');
  const file = page.locator('form.studio-composer input[type=file]').first();
  await file.setInputFiles({ name: 'oversize.txt', mimeType: 'text/plain', buffer: Buffer.alloc(8 * 1024 * 1024 + 1) });
  await page.getByText('Attach up to six selections, 128 files and 8 MiB total').waitFor();
  await file.setInputFiles({ name: 'first-turn.txt', mimeType: 'text/plain', buffer: Buffer.from('first attachment') });
  await page.getByRole('list', { name: 'Attached files' }).getByText('first-turn.txt').waitFor();
  const create = [];
  const turns = [];
  page.on('request', request => {
    if (request.method() === 'POST' && /\/spaces\/[^/]+\/sessions$/.test(request.url())) create.push(request.url());
  });
  await page.route('**/sessions/*/messages', async route => {
    const request = route.request();
    if (request.method() !== 'POST') return route.continue();
    turns.push({ url: request.url(), key: request.headers()['idempotency-key'], body: request.postDataJSON() });
    if (turns.length === 1) {
      const upstream = await route.fetch();
      assert.equal(upstream.ok(), true, `HTTP ${upstream.status()}: ${await upstream.text()}`);
      return route.fulfill({ status: 502, contentType: 'application/json', body: '{"message":"First turn response lost"}' });
    }
    return route.continue();
  });
  await page.getByRole('button', { name: 'Start session', exact: true }).click();
  await page.getByRole('button', { name: 'Retry message' }).waitFor();
  await page.getByRole('list', { name: 'Attached files' }).getByText('first-turn.txt').waitFor();
  await page.getByRole('button', { name: 'Retry message' }).click();
  await page.locator('.user-message').getByText('first-turn.txt', { exact: false }).waitFor();
  assert.equal(create.length, 1);
  assert.equal(turns.length, 2);
  assert.ok(turns[0].key);
  assert.equal(turns[0].body.text, undefined);
  assert.equal(turns[0].body.attachments[0].name, 'first-turn.txt');
  assert.deepEqual(turns[0], turns[1]);
  await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
  await page.screenshot({ path: join(shots, 'composer-attachment-retry.png') });
  step('first-turn attachment limit, picker Escape, attachment-only send, and same-session idempotent retry');
} catch (error) {
  failed = true;
  console.error(error);
  await page?.screenshot({ path: join(shots, 'f0-ui-failure.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
