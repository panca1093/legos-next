#!/usr/bin/env node
// F0 UI acceptance in system Chrome against a fresh daemon with the scripted fake engine.
// Usage: node e2e/f0-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine [--shots e2e/screenshots]
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'daemon/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'daemon/target/fakeengine'));
const shots = resolve(arg('shots', 'e2e/screenshots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-f0-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Codex: [
  [{ text: 'Welcome to ' }, { permission: { kind: 'execute', title: 'Run test command' } }, { text: 'the F0 test space.' }],
  [{ text: 'Session reply. ' }, { permission: { kind: 'execute', title: 'Run session command' } }, { sleep_ms: 300 }, { text: 'Done after approval.' }],
] }));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'), LEGOS_FAKE_PROMPT_LOG: join(dir, 'prompts') };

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
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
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

  // Onboarding follows the prototype: hand-off, connect, engines, first space (the lead engine's implicit agent is named after the engine).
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
  await page.getByRole('heading', { name: 'Engines we found' }).waitFor();
  await page.getByText('Detected').first().waitFor();
  await page.screenshot({ path: join(shots, 'f0-ui-onboarding-engines.png') });
  step('pairing code → engines found');
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByRole('heading', { name: 'Open a space' }).waitFor();
  await page.getByRole('button', { name: /A repo/ }).click();
  await page.getByLabel('Repository path').fill(repo);
  await page.screenshot({ path: join(shots, 'f0-ui-onboarding-space.png') });
  await page.getByRole('button', { name: 'Create space' }).click();
  await page.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
  await page.screenshot({ path: join(shots, 'f0-ui-onboarding-ready.png') });
  step('space → engine test → ready');
  await page.getByRole('button', { name: /^Open Codex/ }).click();
  await page.getByText('the F0 test space.').first().waitFor();
  assert.match(await page.locator('time').first().innerText(), /^\d\d:\d\d$/);
  await page.screenshot({ path: join(shots, 'f0-ui-chat-light.png') });
  step('agent chat shows the streamed welcome with a 24 h timestamp; read-only chats reject permissions');

  // New session: prototype's full form, then an approval round trip.
  await page.getByRole('button', { name: 'New session', exact: true }).click();
  await page.getByRole('heading', { name: 'Start a new session' }).waitFor();
  await page.getByText('Branch / worktree').waitFor();
  await page.getByRole('tab', { name: 'New isolated worktree' }).waitFor();
  assert.equal(await page.getByRole('tab', { name: 'Existing worktree' }).isDisabled(), true, 'no worktree exists yet');
  await page.screenshot({ path: join(shots, 'f0-ui-new-session.png') });
  await page.getByRole('tab', { name: 'Active checkout' }).click();
  assert.equal(await page.getByRole('button', { name: 'main', exact: true }).getAttribute('aria-pressed'), 'true');
  await sleep(300);
  await page.screenshot({ path: join(shots, 'f0-ui-new-session-checkout.png') });
  await page.getByRole('tab', { name: 'New isolated worktree' }).click();
  await page.getByLabel(/What should the team accomplish/).fill('run the session command');
  await page.getByRole('button', { name: /^Start session/ }).click();
  await page.getByText(/Allow Codex to .*\?/).first().waitFor();
  assert.equal(await page.getByText('Welcome to', { exact: false }).count() > 0, true, 'text streamed before the approval card');
  await page.screenshot({ path: join(shots, 'f0-ui-permission.png') });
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
  const session = tree.getByText('run the session command', { exact: true });
  await tree.getByRole('button', { name: 'Archive session run the session command' }).click({ timeout: 5_000 });
  await session.waitFor({ state: 'hidden' });
  await page.reload();
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  const archived = tree.getByRole('button', { name: 'Archived sessions' });
  await archived.waitFor();
  assert.equal(await session.count(), 0, 'archived session stays out of the open tree after reload');
  const openArchived = async () => {
    await archived.click();
    await session.click();
    const history = page.getByRole('region', { name: 'run the session command' }).locator('.chat-scroll');
    await history.getByText('run the session command', { exact: true }).waitFor();
    await history.getByText('the F0 test space.').waitFor();
  };
  await openArchived();
  await page.screenshot({ path: join(shots, 'f0-ui-archived-sessions-dark.png') });
  await page.evaluate(() => localStorage.setItem('legos.theme', 'light'));
  await page.reload();
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await openArchived();
  await page.screenshot({ path: join(shots, 'f0-ui-archived-sessions-light.png') });
  await tree.getByRole('button', { name: 'Restore session run the session command' }).click();
  await archived.waitFor({ state: 'hidden' });
  await reopen();
  step('archive hides a session across reload; history is readable and restore returns it');

  git('branch', 'branch-from-git');
  await tree.getByRole('button', { name: /^\d+ other branch(?:es)?$/ }).click({ timeout: 12_000 });
  const externalBranch = tree.getByText('branch-from-git', { exact: true }).first();
  await externalBranch.waitFor();
  git('branch', '-d', 'branch-from-git');
  await externalBranch.waitFor({ state: 'hidden', timeout: 12_000 });
  step('external Git branch changes update the open sidebar without reloading');
} catch (error) {
  failed = true;
  console.error(error);
  await page?.screenshot({ path: join(shots, 'f0-ui-failure.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
