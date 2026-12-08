#!/usr/bin/env node
// F10 cutover UI: onboarding to streamed welcome, cross-surface Needs-you equality, quick session without a new branch.
// Usage: node e2e/f10-ui.mjs [--studio daemon/target/debug/studio] [--fakeengine daemon/target/fakeengine] [--shots e2e/screenshots]
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'daemon/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'daemon/target/fakeengine'));
const shots = resolve(arg('shots', 'e2e/screenshots'));
mkdirSync(shots, { recursive: true });

const dir = mkdtempSync(join(tmpdir(), 'legos-f10-ui-'));
const children = [];
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pass = (text) => console.log(`PASS ${text}`);
const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const writeScript = (d, name, content) => { const t = join(d, name); writeFileSync(t, content); chmodSync(t, 0o755); };

async function waitUrl(url) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) return; } catch { /* starting */ }
    assert(i < 200, `${url} did not start`);
    await sleep(100);
  }
}
async function waitFor(read, ready, label) {
  for (let i = 0; i < 150; i++) { const v = await read(); if (ready(v)) return v; await sleep(100); }
  throw new Error(label);
}

const webPort = await freePort();
children.push(spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }));
const web = `http://127.0.0.1:${webPort}`;
await waitUrl(`${web}/`);

const viewport = { width: 1440, height: 860 };
let browser;
let page;
const shot = async (name) => { await page?.screenshot({ path: join(shots, `f10-${name}.png`) }); };

function makeEnv(name, turns) {
  const home = join(dir, `home-${name}`);
  const bin = join(dir, `bin-${name}`);
  mkdirSync(home); mkdirSync(bin);
  symlinkSync(fakeengine, join(bin, 'codex-acp'));
  writeScript(bin, 'gh', '#!/bin/sh\necho "Logged in to github.com"\nexit 0\n');
  writeFileSync(join(dir, `turns-${name}.json`), JSON.stringify(turns));
  return { ...process.env, HOME: home, PATH: `${bin}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, `turns-${name}.json`) };
}
async function startDaemon(env) {
  const port = await freePort();
  const init = execFileSync(studio, ['init', '--port', String(port)], { env, encoding: 'utf8' });
  const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
  children.push(spawn(studio, ['serve'], { env, stdio: 'ignore' }));
  await waitUrl(`http://127.0.0.1:${port}/api/v1/health`);
  return { port, origin: `http://127.0.0.1:${port}`, code };
}
const git = (cwd, env, ...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd, env, encoding: 'utf8' });

try {
  browser = await chromium.launch({ channel: 'chrome', headless: true });

  // --- 1. Fresh HOME onboarding (4 steps) to streamed welcome ---
  {
    const env = makeEnv('onboard', { Codex: [[{ text: 'Welcome to My first space! Ready when you are.' }]] });
    const d = await startDaemon(env);
    const repo = join(dir, 'onboard-repo');
    mkdirSync(repo);
    git(repo, env, 'init', '-b', 'main');
    git(repo, env, 'commit', '--allow-empty', '-m', 'init');
    const context = await browser.newContext({ viewport });
    page = await context.newPage();
    await page.goto(web);
    await page.getByRole('button', { name: /^Get started/ }).click();
    await page.getByText('Step 1 of 4').waitFor();
    await page.getByRole('button', { name: /^Continue/ }).click();
    await page.getByText('Step 2 of 4').waitFor();
    await page.getByRole('button', { name: 'Remote server' }).click();
    await page.getByLabel('Server address').fill(d.origin);
    await page.getByLabel('Code character 1').fill(d.code);
    await page.getByRole('button', { name: /^Pair/ }).click();
    await page.getByText('Step 3 of 4').waitFor();
    await page.getByRole('switch', { name: 'Use Codex' }).waitFor();
    await page.getByRole('button', { name: /^Continue/ }).click();
    await page.getByText('Step 4 of 4').waitFor();
    await page.getByRole('button', { name: /A repo/ }).click();
    await page.getByLabel('Repository path').fill(repo);
    await shot('onboarding-step4');
    await page.getByRole('button', { name: /^Create space/ }).click();
    await page.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
    await page.getByRole('button', { name: /^Open Codex/ }).click();
    await page.getByText('Welcome to My first space! Ready when you are.').first().waitFor();
    await shot('onboarding-welcome');
    pass('fresh HOME: 4-step wizard ends in a streamed welcome');
    await context.close();
  }

  // --- 2 + 3. Fixture daemon: review goal, cross-surface counts, quick session ---
  const env = makeEnv('fixture', {
    Kai: [
      [{ mcp: 'goal_propose', args: { title: 'Check platform notes', type: 'research', checks: [],
        issues: [{ key: 'read', agent: 'Iris', kind: 'read', title: 'Read platform notes', brief: 'Summarize the notes.' }] } },
      { usage: { inputTokens: 300, outputTokens: 200, totalTokens: 500 } }],
    ],
    Iris: [[{ mcp: 'issue_report', args: { status: 'done', summary: 'Notes reviewed' } }, { usage: { inputTokens: 100, outputTokens: 100, totalTokens: 200 } }]],
  });
  const d = await startDaemon(env);
  let token;
  async function request(path, { method = 'GET', body, expect = 200, headers = {} } = {}) {
    const response = await fetch(`${d.origin}/api/v1${path}`, {
      method, body: body && JSON.stringify(body),
      headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }), ...headers },
    });
    const data = await response.json().catch(() => null);
    assert.equal(response.status, expect, `${method} ${path}: ${JSON.stringify(data)}`);
    return data;
  }
  const pair = await request('/pair', { method: 'POST', body: { code: d.code, device_name: 'F10 UI', platform: 'macos' }, expect: 201 });
  token = pair.token;
  const repo = join(dir, 'fixture-repo');
  mkdirSync(repo);
  git(repo, env, 'init', '-b', 'main');
  git(repo, env, 'commit', '--allow-empty', '-m', 'init');
  const space = await request('/spaces', { method: 'POST', body: { name: 'Platform' }, expect: 201 });
  const source = await request(`/spaces/${space.id}/sources`, { method: 'POST', body: { kind: 'repo', name: 'fixture-repo', path: repo, base_branch: 'main' }, expect: 201 });
  for (const [name, role] of [['Kai', 'Builder'], ['Iris', 'Reviewer']]) {
    await request('/agents', { method: 'POST', body: { name, role, engine_id: 'eng_codex', can_lead: true, space_ids: [space.id] }, expect: 201 });
  }
  await request('/engines/eng_codex/test', { method: 'POST', body: {} });
  await request(`/spaces/${space.id}/goals-chat/messages`, { method: 'POST', body: { text: 'Plan a review of the platform notes' }, headers: { 'idempotency-key': 'f10-goal' }, expect: 202 });
  const [goal] = await waitFor(async () => (await request(`/spaces/${space.id}/goals`)).items, (items) => items.length, 'goal did not appear');
  await request(`/goals/${goal.id}/start`, { method: 'POST', expect: 202 });
  await waitFor(async () => request(`/goals/${goal.id}`), (item) => item.status === 'review', 'goal did not reach review');

  const context = await browser.newContext({ viewport });
  await context.addInitScript((value) => sessionStorage.setItem('legos.pairing', value), JSON.stringify({ origin: d.origin, token, deviceId: pair.device.id }));
  page = await context.newPage();
  await page.goto(web);

  const statusBar = page.getByRole('contentinfo', { name: 'Status bar' });
  const statusButton = statusBar.getByRole('button', { name: /items? need you/ });
  await statusButton.waitFor();
  const statusCount = Number((await statusButton.getAttribute('aria-label')).match(/^(\d+)/)[1]);

  await page.getByRole('button', { name: 'Board · all goals' }).click();
  const needsColumn = page.getByRole('region', { name: 'Needs you' }).or(page.locator('section[aria-label="Needs you"]'));
  await needsColumn.locator('.board-card').first().waitFor();
  const boardCount = await needsColumn.locator('.board-card').count();
  await shot('board');

  await page.getByRole('button', { name: 'Home dashboard' }).click();
  const tile = page.getByRole('region', { name: 'Home dashboard' }).locator('.home-tile', { hasText: 'Needs approval' });
  await tile.waitFor();
  const homeCount = Number((await tile.locator('strong').innerText()).trim());
  await shot('home');

  await statusButton.click();
  const inspector = page.getByRole('complementary', { name: 'Workspace inspector' });
  await inspector.waitFor();
  await shot('needs-list');

  assert.equal(boardCount, 1, 'board needs column shows the review goal');
  assert.equal(homeCount, boardCount, `Home Needs count ${homeCount} != Board Needs column ${boardCount}`);
  assert.equal(statusCount, boardCount, `status bar count ${statusCount} != Board Needs column ${boardCount}`);
  pass(`Board Needs column, Home Needs tile and status bar all show ${boardCount}`);

  // Quick session on existing branch main (checked out at the repo path).
  const sessionsBefore = (await request(`/spaces/${space.id}/sessions`)).items.length;
  const branchesBefore = git(repo, env, 'branch', '--list', '--format=%(refname:short)').trim().split('\n').sort();
  const apiBranchesBefore = (await request(`/sources/${source.id}/branches`)).items.map((b) => b.name).sort();
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  const tree = page.getByRole('complementary', { name: 'Workspace tree' });
  await tree.getByRole('button', { name: 'New session on main in fixture-repo' }).click();
  await page.getByRole('heading', { name: 'New session' }).waitFor();
  await page.getByLabel('First message').fill('Say hello from the quick session');
  await shot('quick-session');
  await page.getByRole('button', { name: 'Start session' }).click();
  await page.getByText(/MCP ok/).first().waitFor();
  const sessionsAfter = (await request(`/spaces/${space.id}/sessions`)).items;
  const branchesAfter = git(repo, env, 'branch', '--list', '--format=%(refname:short)').trim().split('\n').sort();
  const apiBranchesAfter = (await request(`/sources/${source.id}/branches`)).items.map((b) => b.name).sort();
  assert.equal(sessionsAfter.length - sessionsBefore, 1, 'quick session creates exactly one session');
  assert.deepEqual(branchesAfter, branchesBefore, 'quick session creates no git branch');
  assert.deepEqual(apiBranchesAfter, apiBranchesBefore, 'quick session creates no branch in the API list');
  pass('quick session on main: exactly one session, no new branch (git and API)');
} catch (error) {
  process.exitCode = 1;
  console.error(error);
  await shot('failure').catch(() => undefined);
} finally {
  await browser?.close();
  for (const child of children) { try { child.kill(); } catch { /* dead */ } }
  rmSync(dir, { recursive: true, force: true });
}
