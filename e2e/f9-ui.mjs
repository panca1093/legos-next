#!/usr/bin/env node
// F9 Onboarding UI + CLI verification against a fresh daemon with fakeengine.
// Usage: node e2e/f9-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots]
import { spawn, execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, readFileSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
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
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pass = (text) => console.log(`PASS ${text}`);

function writeScript(dir, name, content) {
  const target = join(dir, name);
  writeFileSync(target, content);
  chmodSync(target, 0o755);
  return target;
}

async function waitUrl(url) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) return; } catch { /* starting */ }
    assert(i < 120, `${url} did not start`);
    await sleep(100);
  }
}

async function shotBoth(page, name) {
  await page.evaluate(() => {
    document.documentElement.classList.remove('dark');
    localStorage.setItem('legos.theme', 'light');
  });
  await sleep(250);
  await page.screenshot({ path: join(shots, `${name}-light.png`) });
  await page.evaluate(() => {
    document.documentElement.classList.add('dark');
    localStorage.setItem('legos.theme', 'dark');
  });
  await sleep(250);
  await page.screenshot({ path: join(shots, `${name}-dark.png`) });
  await page.evaluate(() => {
    document.documentElement.classList.remove('dark');
    localStorage.setItem('legos.theme', 'light');
  });
  await sleep(250);
}

const dir = mkdtempSync(join(tmpdir(), 'legos-f9-ui-'));
const webPort = await freePort();
const procs = [
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
];
const cleanup = () => procs.forEach((p) => { try { p.kill(); } catch { /* already dead */ } });
process.on('exit', cleanup);

await waitUrl(`http://127.0.0.1:${webPort}/`);
const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;

try {
  // --- Scenario A: broken prerequisites (no engine + no gh auth) in doctor CLI and wizard ---
  const homeA = join(dir, 'home-a');
  const binA = join(dir, 'bin-a');
  mkdirSync(homeA); mkdirSync(binA);
  writeScript(binA, 'gh', '#!/bin/sh\necho "You are not logged into any GitHub hosts." >&2\nexit 1\n');
  const envA = { ...process.env, SHELL: '/usr/bin/false', HOME: homeA, PATH: `${binA}:/usr/bin:/bin` };
  const portA = await freePort();
  const initA = execFileSync(studio, ['init', '--port', String(portA)], { env: envA, encoding: 'utf8' });
  const codeA = initA.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];

  const docA = spawnSync(studio, ['doctor'], { env: envA, encoding: 'utf8' });
  assert.notEqual(docA.status, 0, 'doctor must exit non-zero with no engine and no gh auth');
  const docAFails = docA.stdout.split('\n').filter((line) => line.startsWith('fail '));
  assert.equal(docAFails.filter((l) => l.includes('no ACP engine installed')).length, 1, `doctor no-engine line: ${docA.stdout}`);
  assert.equal(docAFails.filter((l) => l.startsWith('fail gh auth:')).length, 1, `doctor gh-auth line: ${docA.stdout}`);
  pass('doctor CLI reports one fail line each for missing engine and missing gh auth');

  const daemonA = spawn(studio, ['serve'], { env: envA, stdio: 'ignore' });
  procs.push(daemonA);
  await waitUrl(`http://127.0.0.1:${portA}/api/v1/health`);

  const ctxA = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  const pageA = await ctxA.newPage();
  await pageA.goto(`http://127.0.0.1:${webPort}/`);
  await pageA.getByRole('button', { name: 'I have a pairing code' }).click();
  await pageA.getByLabel('Server address').fill(`http://127.0.0.1:${portA}`);
  await pageA.getByLabel('Code character 1').fill(codeA);
  await pageA.getByRole('button', { name: /^Pair/ }).click();
  await pageA.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
  await pageA.getByLabel('Harness').locator('option', { hasText: 'Codex' }).waitFor({ state: 'attached' });
  assert.ok(await pageA.getByRole('button', { name: /^Start with / }).isDisabled());
  pass('fresh install offers the Codex harness and blocks Start until the engine is signed in');
  await ctxA.close();
  daemonA.kill();

  // --- Scenario B: fresh HOME to first chat in < 5 minutes + unreachable remote ---
  const t0 = performance.now();
  const homeB = join(dir, 'home-b');
  const binB = join(dir, 'bin-b');
  mkdirSync(homeB); mkdirSync(binB);
  symlinkSync(fakeengine, join(binB, 'codex-acp'));
  writeScript(binB, 'gh', '#!/bin/sh\necho "Logged in to github.com"\nexit 0\n');
  writeScript(binB, 'codex', '#!/bin/sh\necho "Logged in using ChatGPT"\nexit 0\n');
  writeFileSync(join(dir, 'turns.json'), '{}');
  const envB = {
    ...process.env, SHELL: '/usr/bin/false',
    LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
    HOME: homeB,
    PATH: `${binB}:/usr/bin:/bin`,
  };

  const initRepo = (target, remoteUrl) => {
    mkdirSync(target);
    const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: target, env: envB, stdio: 'ignore' });
    git('init', '-b', 'main');
    git('commit', '--allow-empty', '-m', 'init');
    git('remote', 'add', 'origin', remoteUrl);
  };
  const badRepo = join(dir, 'bad-repo');
  initRepo(badRepo, `file://${join(dir, 'does-not-exist.git')}`);


  const portB = await freePort();
  const initB = execFileSync(studio, ['init', '--port', String(portB)], { env: envB, encoding: 'utf8' });
  const codeB = initB.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];

  const docB = spawnSync(studio, ['doctor'], { env: envB, encoding: 'utf8' });
  assert.equal(docB.status, 0, `doctor should pass on clean install: ${docB.stdout}\n${docB.stderr}`);
  pass('doctor CLI exits 0 on clean install with engine and gh auth');

  const daemonB = spawn(studio, ['serve'], { env: envB, stdio: 'ignore' });
  procs.push(daemonB);
  await waitUrl(`http://127.0.0.1:${portB}/api/v1/health`);

  const ctxB = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  const page = await ctxB.newPage();
  await page.route('http://127.0.0.1:7420/**', (route) => route.abort());
  await page.goto(`http://127.0.0.1:${webPort}/`);

  await page.getByRole('heading', { name: 'Hand off the work. Keep the decisions.' }).waitFor();
  await shotBoth(page, 'f9-onboarding-0-welcome');
  await page.getByRole('button', { name: /^Get started/ }).click();

  await page.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  await page.getByRole('button', { name: 'Remote server' }).click();
  await page.getByLabel('Server address').fill(`http://127.0.0.1:${portB}`);
  await shotBoth(page, 'f9-onboarding-2-connect');
  await page.getByLabel('Code character 1').fill(codeB);
  await page.getByRole('button', { name: /^Pair/ }).click();

  await page.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
  await page.getByLabel('Harness').selectOption({ label: 'Codex' });
  await page.getByRole('button', { name: /^Start with / }).click();
  await page.getByLabel('Direct agents').getByText('Rhea').waitFor();
  await shotBoth(page, 'f9-standing-chat');
  const elapsedSec = ((performance.now() - t0) / 1000).toFixed(2);
  assert(Number(elapsedSec) < 300, `fresh install to first chat took ${elapsedSec}s (>= 300s)`);
  pass(`fresh HOME to first chat completed in ${elapsedSec}s (< 300s)`);

  // Attach unreachable repo via paired API, stop daemon, and verify doctor CLI reports one fail line for it.
  const pairingRaw = await page.evaluate(() => sessionStorage.getItem('legos.pairing'));
  const stored = JSON.parse(pairingRaw);
  const active = stored.nodes ? stored.nodes[0] : stored;
  const spacesRes = await fetch(`http://127.0.0.1:${portB}/api/v1/spaces`, {
    headers: { Authorization: `Bearer ${active.token}` },
  });
  const spacesData = await spacesRes.json();
  assert.equal(spacesData.items.length, 0);
  const spaceRes = await fetch(`http://127.0.0.1:${portB}/api/v1/spaces`, {
    method: 'POST',
    headers: { Authorization: `Bearer ${active.token}`, 'Content-Type': 'application/json' },
    body: JSON.stringify({ name: 'Doctor fixture' }),
  });
  const spaceId = (await spaceRes.json()).id;
  const attachRes = await fetch(`http://127.0.0.1:${portB}/api/v1/spaces/${spaceId}/sources`, {
    method: 'POST',
    headers: { Authorization: `Bearer ${active.token}`, 'Content-Type': 'application/json' },
    body: JSON.stringify({ kind: 'repo', name: 'bad-repo', path: badRepo }),
  });
  assert.equal(attachRes.status, 201);
  const base = `http://127.0.0.1:${portB}/api/v1`;
  const localToken = readFileSync(join(homeB, '.legos', 'local.token'), 'utf8').trim();
  const pairLocal = (token, headers = {}) => fetch(`${base}/pair/local`, {
    method: 'POST', headers: { 'Content-Type': 'application/json', ...headers },
    body: JSON.stringify({ token, device_name: 'e2e', platform: 'cli' }),
  });
  assert.equal((await pairLocal('wrong')).status, 403);
  assert.equal((await pairLocal(localToken, { Origin: 'https://evil.example' })).status, 403);
  assert.equal((await pairLocal(localToken)).status, 201);
  pass('local.token pairs without a code; wrong token and foreign Origin are refused');
  const agentsB = await (await fetch(`${base}/agents`, { headers: { Authorization: `Bearer ${active.token}` } })).json();
  assert.ok(agentsB.items.length === 1 && agentsB.items[0].ready && agentsB.items[0].implicit_engine, 'onboarding creates only implicit engine agents');
  pass('onboarding created no custom agent, only the implicit engine agent');
  await ctxB.close();
  daemonB.kill();
  await sleep(300);

  const docRemote = spawnSync(studio, ['doctor'], { env: envB, encoding: 'utf8' });
  assert.notEqual(docRemote.status, 0, 'doctor must exit non-zero when attached repo remote is unreachable');
  const remoteFails = docRemote.stdout.split('\n').filter((line) => line.startsWith('fail remote bad-repo'));
  assert.equal(remoteFails.length, 1, `expected one unreachable-remote fail line, got:\n${docRemote.stdout}`);
  pass('doctor CLI reports one fail line for unreachable remote');

} catch (error) {
  failed = true;
  console.error(error);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
