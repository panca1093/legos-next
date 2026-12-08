#!/usr/bin/env node
// F9 Onboarding UI + CLI verification against a fresh daemon with fakeengine.
// Usage: node e2e/f9-ui.mjs --studio daemon-rs/target/debug/studio --fakeengine daemon-rs/target/fakeengine [--shots e2e/screenshots]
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
const studio = resolve(arg('studio', 'daemon-rs/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'daemon-rs/target/fakeengine'));
const shots = resolve(arg('shots', 'e2e/screenshots'));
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
const protoPort = await freePort();
const procs = [
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
  spawn(join(root, 'prototype/node_modules/.bin/vite'), ['--port', String(protoPort), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, 'prototype'), stdio: 'ignore' }),
];
const cleanup = () => procs.forEach((p) => { try { p.kill(); } catch { /* already dead */ } });
process.on('exit', cleanup);

await waitUrl(`http://127.0.0.1:${webPort}/`);
await waitUrl(`http://127.0.0.1:${protoPort}/`);
const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;

try {
  // --- Scenario A: broken prerequisites (no engine + no gh auth) in doctor CLI and wizard ---
  const homeA = join(dir, 'home-a');
  const binA = join(dir, 'bin-a');
  mkdirSync(homeA); mkdirSync(binA);
  writeScript(binA, 'gh', '#!/bin/sh\necho "You are not logged into any GitHub hosts." >&2\nexit 1\n');
  const envA = { ...process.env, HOME: homeA, PATH: `${binA}:/usr/bin:/bin` };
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
  await pageA.getByRole('heading', { name: 'Engines we found' }).waitFor();
  const noEngineNotice = pageA.locator('[data-doctor-check="engines"]');
  const noGhNotice = pageA.locator('[data-doctor-check="gh_auth"]');
  await noEngineNotice.waitFor();
  await noGhNotice.waitFor();
  assert.equal((await noEngineNotice.innerText()).includes('\n'), false, 'no-engine notice must be one line');
  assert.equal((await noGhNotice.innerText()).includes('\n'), false, 'gh-auth notice must be one line');
  await pageA.getByText('npm i -g @zed-industries/claude-agent-acp').waitFor();
  await pageA.getByRole('button', { name: 'Copy install command for Claude Code' }).waitFor();
  assert.equal(await pageA.getByRole('button', { name: /^Continue/ }).isDisabled(), true, 'cannot continue without an installed engine');
  pass('wizard displays one line each for missing engine and missing gh auth, plus copyable install commands');
  await ctxA.close();
  daemonA.kill();

  // --- Scenario B: fresh HOME to streamed welcome in < 5 minutes + 4 steps + unreachable remote ---
  const t0 = performance.now();
  const homeB = join(dir, 'home-b');
  const binB = join(dir, 'bin-b');
  mkdirSync(homeB); mkdirSync(binB);
  symlinkSync(fakeengine, join(binB, 'codex-acp'));
  writeScript(binB, 'gh', '#!/bin/sh\necho "Logged in to github.com"\nexit 0\n');
  writeFileSync(join(dir, 'turns.json'), JSON.stringify({
    Codex: [
      [{ text: 'Welcome to My first space! Ready when you are.' }],
    ],
  }));
  const envB = {
    ...process.env,
    HOME: homeB,
    PATH: `${binB}:/usr/bin:/bin`,
    LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
  };

  // Repos: one with unreachable remote, one with reachable bare remote.
  const bare = join(dir, 'remote.git');
  mkdirSync(bare);
  execFileSync('git', ['init', '--bare'], { cwd: bare, env: envB, stdio: 'ignore' });
  const initRepo = (target, remoteUrl) => {
    mkdirSync(target);
    const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: target, env: envB, stdio: 'ignore' });
    git('init', '-b', 'main');
    git('commit', '--allow-empty', '-m', 'init');
    git('remote', 'add', 'origin', remoteUrl);
  };
  const badRepo = join(dir, 'bad-repo');
  const goodRepo = join(dir, 'good-repo');
  initRepo(badRepo, `file://${join(dir, 'does-not-exist.git')}`);
  initRepo(goodRepo, bare);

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
  await page.goto(`http://127.0.0.1:${webPort}/`);

  // Step 0: Welcome
  await page.getByRole('heading', { name: 'Hand off the work. Keep the decisions.' }).waitFor();
  await shotBoth(page, 'f9-onboarding-0-welcome');
  await page.getByRole('button', { name: /^Get started/ }).click();

  // Step 1 of 4: What will you hand off?
  await page.getByText('Step 1 of 4').waitFor();
  await page.getByRole('heading', { name: 'What will you hand off?' }).waitFor();
  await shotBoth(page, 'f9-onboarding-1-handoff');
  await page.getByRole('button', { name: /^Continue/ }).click();

  // Step 2 of 4: Connect
  await page.getByText('Step 2 of 4').waitFor();
  await page.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  await page.getByRole('button', { name: 'Remote server' }).click();
  await page.getByLabel('Server address').fill(`http://127.0.0.1:${portB}`);
  await page.getByLabel('Code character 1').fill(codeB);
  await shotBoth(page, 'f9-onboarding-2-connect');
  await page.getByRole('button', { name: /^Pair/ }).click();

  // Step 3 of 4: Engines
  await page.getByText('Step 3 of 4').waitFor();
  await page.getByRole('heading', { name: 'Engines we found' }).waitFor();
  await page.getByText('Detected').first().waitFor();
  const codexSwitch = page.getByRole('switch', { name: 'Use Codex' });
  assert.equal(await codexSwitch.getAttribute('aria-checked'), 'true');
  await codexSwitch.click();
  assert.equal(await page.getByRole('button', { name: /^Continue/ }).isDisabled(), true, 'disabling all engines disables Continue');
  await codexSwitch.click();
  assert.equal(await codexSwitch.getAttribute('aria-checked'), 'true');
  assert.equal(await page.locator('[data-doctor-check]').count(), 0, 'clean node has no doctor failures');
  await shotBoth(page, 'f9-onboarding-3-engines');
  await page.getByRole('button', { name: /^Continue/ }).click();

  // Step 4 of 4: First space + unreachable remote prerequisite check
  await page.getByText('Step 4 of 4').waitFor();
  await page.getByRole('heading', { name: 'Open a space' }).waitFor();
  await page.getByRole('button', { name: /A repo/ }).click();
  await page.getByLabel('Repository path').fill(badRepo);
  const badRemoteNotice = page.locator('[data-doctor-check="remote:candidate"]');
  await badRemoteNotice.waitFor();
  const badRemoteText = await badRemoteNotice.innerText();
  assert.match(badRemoteText, /unreachable/i);
  assert.equal(badRemoteText.includes('\n'), false, 'unreachable remote notice must be one line');
  pass('wizard displays one fail line for unreachable remote in Step 4');

  // Switch to reachable repo and finish onboarding
  await page.getByLabel('Repository path').fill(goodRepo);
  await badRemoteNotice.waitFor({ state: 'detached' });
  await shotBoth(page, 'f9-onboarding-4-space');
  await page.getByRole('button', { name: /^Create space/ }).click();

  // Ready (after engine probe)
  await page.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
  await shotBoth(page, 'f9-onboarding-5-ready');
  await page.getByRole('button', { name: /^Open Codex/ }).click();

  // Chat-first ending: streamed welcome
  await page.getByText('Welcome to My first space! Ready when you are.').first().waitFor();
  const elapsedSec = ((performance.now() - t0) / 1000).toFixed(2);
  assert(Number(elapsedSec) < 300, `fresh install to streamed welcome took ${elapsedSec}s (>= 300s)`);
  pass(`fresh HOME to streamed welcome completed in ${elapsedSec}s (< 300s)`);

  // Attach unreachable repo via paired API, stop daemon, and verify doctor CLI reports one fail line for it.
  const pairingRaw = await page.evaluate(() => sessionStorage.getItem('legos.pairing'));
  const stored = JSON.parse(pairingRaw);
  const active = stored.nodes ? stored.nodes[0] : stored;
  const spacesRes = await fetch(`http://127.0.0.1:${portB}/api/v1/spaces`, {
    headers: { Authorization: `Bearer ${active.token}` },
  });
  const spacesData = await spacesRes.json();
  const spaceId = spacesData.items[0].id;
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
  assert.ok(agentsB.items.length >= 1 && agentsB.items.every((agent) => agent.implicit_engine), 'onboarding creates only implicit engine agents');
  pass('onboarding created no custom agent, only the implicit engine agent');
  await ctxB.close();
  daemonB.kill();
  await sleep(300);

  const docRemote = spawnSync(studio, ['doctor'], { env: envB, encoding: 'utf8' });
  assert.notEqual(docRemote.status, 0, 'doctor must exit non-zero when attached repo remote is unreachable');
  const remoteFails = docRemote.stdout.split('\n').filter((line) => line.startsWith('fail remote bad-repo'));
  assert.equal(remoteFails.length, 1, `expected one unreachable-remote fail line, got:\n${docRemote.stdout}`);
  pass('doctor CLI reports one fail line for unreachable remote');

  // --- Scenario C: Capture prototype onboarding screenshots (light + dark) for side-by-side comparison ---
  const ctxP = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  const pageP = await ctxP.newPage();
  await pageP.goto(`http://127.0.0.1:${protoPort}/`);
  await pageP.getByRole('heading', { name: 'Hand off the work. Keep the decisions.' }).waitFor();
  await shotBoth(pageP, 'f9-prototype-0-welcome');
  await pageP.getByRole('button', { name: /^Get started/ }).click();
  await pageP.getByRole('heading', { name: 'What will you hand off?' }).waitFor();
  await shotBoth(pageP, 'f9-prototype-1-handoff');
  await pageP.getByRole('button', { name: /^Continue/ }).click();
  await pageP.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  await pageP.getByRole('button', { name: 'Remote server' }).click();
  await pageP.getByLabel('Code character 1').fill('A');
  await pageP.getByLabel('Code character 2').fill('B');
  await pageP.getByLabel('Code character 3').fill('C');
  await pageP.getByLabel('Code character 4').fill('1');
  await pageP.getByLabel('Code character 5').fill('2');
  await pageP.getByLabel('Code character 6').fill('3');
  await shotBoth(pageP, 'f9-prototype-2-connect');
  await pageP.getByRole('button', { name: /^Pair/ }).click();
  await pageP.getByRole('heading', { name: 'Engines we found' }).waitFor();
  await shotBoth(pageP, 'f9-prototype-3-engines');
  await pageP.getByRole('button', { name: /^Continue/ }).click();
  await pageP.getByRole('heading', { name: 'Your first agent' }).waitFor();
  await shotBoth(pageP, 'f9-prototype-4-agent');
  await pageP.getByRole('button', { name: /^Continue/ }).click();
  await pageP.getByRole('heading', { name: 'Open a space' }).waitFor();
  await pageP.getByRole('button', { name: /A repo/ }).click();
  await shotBoth(pageP, 'f9-prototype-5-space');
  await pageP.getByRole('button', { name: /^Create space/ }).click();
  await pageP.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
  await shotBoth(pageP, 'f9-prototype-6-ready');
  await ctxP.close();
  pass('captured light and dark screenshots for all onboarding steps and prototype');
} catch (error) {
  failed = true;
  console.error(error);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
