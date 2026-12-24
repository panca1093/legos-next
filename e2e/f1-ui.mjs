#!/usr/bin/env node
// F1 UI acceptance in system Chrome: session goal proposal card → start → review → accept → PR, then the Board, in light and dark.
// Usage: node e2e/f1-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots] [--prototype http://127.0.0.1:3000]
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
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

const dir = mkdtempSync(join(tmpdir(), 'legos-f1-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(dir, 'bin/gh'), '#!/bin/sh\ncase "$1 $2" in\n"pr view") exit 1;;\n"pr create") echo "https://github.com/acme/fixture/pull/42";;\n*) exit 2;;\nesac\n');
chmodSync(join(dir, 'bin/gh'), 0o755);
const plan = (title) => ({ title, type: 'code', limits: { minutes: 5, tokens: 100000 },
  checks: [{ kind: 'command', spec: { run: 'test -f hello.txt' } }, { kind: 'review', spec: { agent: 'Iris' } }],
  issues: [{ key: 'impl', agent: 'Kai', kind: 'edit', source: 'fixture', title, brief: 'Create hello.txt, then call issue_report.' }] });
writeFileSync(join(dir, 'turns.json'), JSON.stringify({
  Rhea: [[{ mcp: 'goal_propose', args: plan('Add a hello file') }, { text: 'Proposed.' }]],
  Kai: [[{ write: { path: 'hello.txt', content: 'hello\n' } }, { mcp: 'issue_report', args: { status: 'done', summary: 'hello.txt added' } }]],
  Iris: [[{ mcp: 'issue_report', args: { status: 'done', summary: 'Looks right', verdict: 'approve' } }]],
}));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };

const remote = join(dir, 'remote.git');
const repo = join(dir, 'repo');
const git = (cwd, ...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd, env, stdio: 'ignore' });
mkdirSync(remote); git(remote, 'init', '--bare', '-b', 'main');
mkdirSync(repo); git(repo, 'init', '-b', 'main'); git(repo, 'commit', '--allow-empty', '-m', 'init');
git(repo, 'remote', 'add', 'origin', remote); git(repo, 'push', 'origin', 'main');

const daemonPort = await freePort();
const webPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1', '--bypass-lock'], { cwd: join(root, 'web'), stdio: 'ignore' }),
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
const api = async (path, method = 'GET', body) => {
  const response = await fetch(`${origin}/api/v1${path}`, { method, body: body && JSON.stringify(body),
    headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) } });
  const data = await response.json().catch(() => null);
  assert(response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
  return data;
};
const paired = await api('/pair', 'POST', { code, device_name: 'F1 UI', platform: 'macos' });
token = paired.token;
const space = (await api('/spaces', 'POST', { name: 'Payments' })).id;
const lead = (await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [space] })).id;
await api('/agents', 'POST', { name: 'Kai', role: 'Builder', engine_id: 'eng_codex', space_ids: [space] });
await api('/agents', 'POST', { name: 'Iris', role: 'Reviewer', engine_id: 'eng_codex', space_ids: [space] });
await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: space });
await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'fixture', path: repo });
await api(`/spaces/${space}/sessions`, 'POST', { mode: 'none', title: 'Hello goal', lead_agent_id: lead });

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
const shot = async (name) => { for (const theme of ['light', 'dark']) {
  await page.evaluate((value) => { localStorage.setItem('legos.theme', value); document.documentElement.classList.toggle('dark', value === 'dark'); }, theme);
  await page.screenshot({ path: join(shots, `f1-ui-${name}-${theme}.png`) });
} await page.evaluate(() => { localStorage.setItem('legos.theme', 'light'); document.documentElement.classList.remove('dark'); }); };
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value),
    [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  page = await context.newPage();
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  assert.equal(await page.getByRole('button', { name: 'Goals chat' }).count(), 0, 'no Goals chat row in sidebar');
  await page.getByRole('button', { name: 'Hello goal' }).click();

  await page.getByRole('textbox', { name: 'Message' }).fill('Propose a hello file goal');
  await page.getByRole('button', { name: 'Send message' }).click();
  const card = page.getByRole('region', { name: 'Add a hello file' }).first();
  const result = page.getByRole('region', { name: 'Add a hello file' }).filter({ hasText: 'Result' });
  await card.getByRole('button', { name: 'Start goal' }).waitFor();
  assert.equal(await card.getByText('Proposed goal').count(), 1);
  assert.equal(await card.getByText('test -f hello.txt').count(), 1);
  assert.equal(await page.locator('.lx-card-head').first().evaluate((el) => getComputedStyle(el).borderBottomWidth), '1px', 'a line sits under the goal title');
  await shot('session-proposal');
  step('the lead proposes a goal in the session as a card with its checks and issues');

  await card.getByRole('button', { name: 'Start goal' }).click();
  await result.getByRole('button', { name: 'Accept and open PR' }).waitFor({ timeout: 60000 });
  assert.equal(await card.getByLabel('met').count(), 2);
  await shot('session-review');
  step('start → the goal waits in review with both checks passed; nothing was pushed');

  await page.getByRole('button', { name: 'Work Items' }).click();
  await page.getByRole('region', { name: 'Needs you' }).getByRole('button', { name: 'Add a hello file' }).waitFor();
  await shot('board-needs');
  await page.getByRole('region', { name: 'Needs you' }).getByRole('button', { name: 'Add a hello file' }).click();
  await result.getByRole('button', { name: 'Accept and open PR' }).click();
  await result.getByText('PR #42 opened').waitFor();
  await shot('session-done');
  step('accept → done with PR #42 on the card');

  await page.getByRole('button', { name: 'Work Items' }).click();
  await page.getByRole('region', { name: 'Done' }).getByRole('button', { name: 'Add a hello file' }).waitFor();
  assert.equal(await page.getByRole('region', { name: 'Needs you' }).getByText('Nothing waiting on you.').count(), 1);
  await shot('board');
  step('the Board moves the goal from Needs you to Done');

  const tablist = page.getByRole('tablist', { name: 'Open conversations' });
  const railActivity = page.getByRole('button', { name: 'Needs you & activity' });
  const activity = page.getByRole('complementary', { name: 'Activity' });
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await tablist.getByRole('button', { name: 'Close Hello goal' }).click();
  await tablist.getByRole('tab', { name: 'Hello goal' }).waitFor({ state: 'hidden' });
  const feed = '**/api/v1/activity?*';
  await page.route(feed, (route) => route.fulfill({ status: 500, json: { detail: 'feed down' },
    headers: { 'access-control-allow-origin': new URL(page.url()).origin } }));
  await railActivity.click();
  await activity.getByRole('alert').filter({ hasText: 'Activity unavailable' }).waitFor();
  await page.unroute(feed);
  await page.route(feed, (route) => route.fulfill({ json: { items: [] },
    headers: { 'access-control-allow-origin': new URL(page.url()).origin } }));
  await activity.getByRole('button', { name: 'Workspace' }).click();
  await railActivity.click();
  await activity.getByText('No completed work yet.').waitFor();
  await page.unroute(feed);
  await activity.getByRole('button', { name: 'Workspace' }).click();
  await railActivity.click();
  const finished = activity.getByRole('button', { name: /Add a hello file.*Accepted/ });
  await finished.waitFor();
  await finished.focus();
  await shot('activity-completed');
  await page.keyboard.press('Enter');
  assert.equal(await tablist.getByRole('tab', { name: 'Hello goal' }).getAttribute('aria-selected'), 'true');
  step('Activity lists completed work from the feed with its chat closed and opens its session');

  if (prototype) {
    const reference = await context.newPage();
    await reference.setViewportSize({ width: 1440, height: 860 });
    await reference.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
    await reference.goto(prototype);
    await reference.getByRole('button', { name: 'Work Items' }).click();
    await reference.getByRole('heading', { name: 'Board' }).waitFor();
    await reference.screenshot({ path: join(shots, 'f1-prototype-board-light.png') });
    await reference.evaluate(() => document.documentElement.classList.add('dark'));
    await reference.screenshot({ path: join(shots, 'f1-prototype-board-dark.png') });
    step('prototype Board captured for comparison');
  }
} catch (error) {
  failed = true;
  console.error(error);
  await page?.screenshot({ path: join(shots, 'f1-ui-failure.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
