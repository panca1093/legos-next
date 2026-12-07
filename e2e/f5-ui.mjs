#!/usr/bin/env node
// F5 UI acceptance in system Chrome against two fresh daemons (Local + VPS) with scripted usage engines.
// Usage: node e2e/f5-ui.mjs --factory daemon-rs/target/debug/factory --fakeengine daemon-rs/target/fakeengine [--shots e2e/screenshots]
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
const factory = resolve(arg('factory', 'daemon-rs/target/debug/factory'));
const fakeengine = resolve(arg('fakeengine', 'daemon-rs/target/fakeengine'));
const shots = resolve(arg('shots', 'e2e/screenshots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => {
  const s = createServer().listen(0, '127.0.0.1', () => {
    const { port } = s.address();
    s.close(() => done(port));
  });
});
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

function makeUsageWrapper(binPath, usageFile, fallbackExe) {
  const script = `#!/bin/sh
for arg in "$@"; do
  if [ "$arg" = "--usage" ]; then
    cat "${usageFile}"
    exit 0
  fi
done
exec "${fallbackExe}" "$@"
`;
  writeFileSync(binPath, script);
  chmodSync(binPath, 0o755);
}

async function waitForUrl(url) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) return; } catch { /* not up yet */ }
    assert(i < 100, `${url} did not start`);
    await sleep(100);
  }
}

async function apiReq(origin, token, path, method = 'GET', body, headers = {}) {
  const res = await fetch(`${origin}/api/v1${path}`, {
    method,
    headers: {
      ...(token ? { authorization: `Bearer ${token}` } : {}),
      ...(body !== undefined ? { 'content-type': 'application/json' } : {}),
      ...headers,
    },
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const data = res.status === 204 ? undefined : await res.json().catch(() => ({}));
  return { status: res.status, data };
}

const dir = mkdtempSync(join(tmpdir(), 'legos-f5-ui-'));
const now = Date.now();
const isoIn = (ms) => new Date(now + ms).toISOString();

// Node A (Local): claude reports two windows (5h + weekly), codex reports none (fakeengine).
const dirA = join(dir, 'node-a');
mkdirSync(join(dirA, 'home'), { recursive: true });
mkdirSync(join(dirA, 'bin'), { recursive: true });
const usageFileA = join(dirA, 'claude-usage.json');
writeFileSync(usageFileA, JSON.stringify({
  plan: 'Max',
  windows: [
    { window: '5h', percent: 54, resets_at: isoIn(2 * 3600e3 + 34 * 60e3) },
    { window: 'weekly', percent: 39, resets_at: isoIn((5 * 24 + 21) * 3600e3) },
  ],
}));
makeUsageWrapper(join(dirA, 'bin/claude-agent-acp'), usageFileA, fakeengine);
symlinkSync(fakeengine, join(dirA, 'bin/codex-acp'));
writeFileSync(join(dirA, 'turns.json'), JSON.stringify({
  Rhea: [
    [{ text: 'Hello from Local node.' }],
    [{ text: 'Local follow-up reply.' }],
  ],
}));
const envA = {
  ...process.env,
  HOME: join(dirA, 'home'),
  PATH: `${join(dirA, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: join(dirA, 'turns.json'),
};

// Node B (VPS Jakarta): codex reports two windows (Plus, 11% / 6%).
const dirB = join(dir, 'node-b');
mkdirSync(join(dirB, 'home'), { recursive: true });
mkdirSync(join(dirB, 'bin'), { recursive: true });
const usageFileB = join(dirB, 'codex-usage.json');
writeFileSync(usageFileB, JSON.stringify({
  plan: 'Plus',
  windows: [
    { window: '5h', percent: 11, resets_at: isoIn(3 * 3600e3 + 35 * 60e3) },
    { window: 'weekly', percent: 6, resets_at: isoIn((6 * 24 + 2) * 3600e3) },
  ],
}));
makeUsageWrapper(join(dirB, 'bin/codex-acp'), usageFileB, fakeengine);
writeFileSync(join(dirB, 'turns.json'), JSON.stringify({
  Kai: [
    [{ text: 'Hello from VPS Jakarta.' }],
    [{ text: 'VPS isolated reply from Kai.' }],
  ],
}));
const envB = {
  ...process.env,
  HOME: join(dirB, 'home'),
  PATH: `${join(dirB, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: join(dirB, 'turns.json'),
};

const portA = await freePort();
const portB = await freePort();
const webPort = await freePort();

const initA = execFileSync(factory, ['init', '--port', String(portA), '--name', 'Local', '--kind', 'local'], { env: envA, encoding: 'utf8' });
const codeA = initA.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];

const initB = execFileSync(factory, ['init', '--port', String(portB), '--name', 'VPS Jakarta', '--kind', 'remote'], { env: envB, encoding: 'utf8' });
const codeB = initB.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];

const procs = [
  spawn(factory, ['serve'], { env: envA, stdio: 'ignore' }),
  spawn(factory, ['serve'], { env: envB, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
];
const cleanup = () => procs.forEach((p) => p.kill());
process.on('exit', cleanup);

const originA = `http://127.0.0.1:${portA}`;
const originB = `http://127.0.0.1:${portB}`;
await waitForUrl(`${originA}/api/v1/health`);
await waitForUrl(`${originB}/api/v1/health`);
await waitForUrl(`http://127.0.0.1:${webPort}/`);

// Pre-seed Node B (VPS Jakarta) with a space and ready agent Kai using a CLI-paired helper device,
// then mint a fresh pairing code for the browser UI.
const pairBAdmin = await apiReq(originB, null, '/pair', 'POST', { code: codeB, device_name: 'Admin', platform: 'cli' });
assert.equal(pairBAdmin.status, 201);
const tokenBAdmin = pairBAdmin.data.token;
const spaceB = await apiReq(originB, tokenBAdmin, '/spaces', 'POST', { name: 'VPS Space' });
assert.equal(spaceB.status, 201);
const agentB = await apiReq(originB, tokenBAdmin, '/agents', 'POST', {
  name: 'Kai', role: 'builder', title: 'VPS Builder', engine_id: 'eng_codex',
  space_ids: [spaceB.data.id], can_lead: true, access: 'edits',
});
assert.equal(agentB.status, 201);
const testB = await apiReq(originB, tokenBAdmin, '/engines/eng_codex/test', 'POST', {
  agent_id: agentB.data.id, space_id: spaceB.data.id,
});
assert.equal(testB.status, 200);
const nextCodeB = await apiReq(originB, tokenBAdmin, '/pairing-codes', 'POST', {});
assert.equal(nextCodeB.status, 201);
const browserCodeB = nextCodeB.data.code;

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  page = await context.newPage();

  // Track every Authorization header sent to each daemon origin to guarantee zero token mixing.
  const seenTokensByOrigin = new Map();
  page.on('request', (req) => {
    const url = req.url();
    const auth = req.headers()['authorization'];
    if (!auth) return;
    if (url.startsWith(originA)) {
      if (!seenTokensByOrigin.has(originA)) seenTokensByOrigin.set(originA, new Set());
      seenTokensByOrigin.get(originA).add(auth);
    } else if (url.startsWith(originB)) {
      if (!seenTokensByOrigin.has(originB)) seenTokensByOrigin.set(originB, new Set());
      seenTokensByOrigin.get(originB).add(auth);
    }
  });

  // 1. Onboard onto Node A (Local).
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'I have a pairing code' }).click();
  await page.getByLabel('Server address').fill(originA);
  await page.getByLabel('Code character 1').fill(codeA);
  await page.getByRole('button', { name: /^Pair/ }).click();
  await page.getByRole('heading', { name: 'Engines we found' }).waitFor();
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByRole('heading', { name: 'Your first agent' }).waitFor();
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByRole('heading', { name: 'Open a space' }).waitFor();
  await page.getByRole('button', { name: 'Create space' }).click();
  await page.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
  await page.getByRole('button', { name: /^Open Rhea/ }).click();
  await page.getByText('Hello from Local node.').first().waitFor();
  step('onboarded Local node with scripted Claude (2 windows) and Codex (none)');

  // 2. Verify StatusBar summary + Usage popover (2 windows + "not reported").
  const statusBar = page.getByRole('contentinfo', { name: 'Status bar' });
  const usageBtn = statusBar.getByRole('button', { name: /Used/ });
  await usageBtn.waitFor();
  assert.match(await usageBtn.innerText(), /54%/);
  assert.match(await usageBtn.innerText(), /—/);
  await usageBtn.click();

  const usageDialog = page.getByRole('dialog', { name: 'Subscription usage' });
  await usageDialog.waitFor();
  await usageDialog.getByText('Claude Code').waitFor();
  await usageDialog.getByText('Max').waitFor();
  await usageDialog.getByText('5h').waitFor();
  await usageDialog.getByText('Weekly').waitFor();
  await usageDialog.getByText('39%').waitFor();
  await usageDialog.getByText('Codex').waitFor();
  await usageDialog.getByText('not reported').waitFor();
  await page.screenshot({ path: join(shots, 'f5-usage-light.png') });
  step('usage popover shows Claude 5h (54%) and Weekly (39%) windows and Codex "not reported"');

  // 3. Update scripted usage file, click Refresh, verify updated percent + 429 cooldown on immediate second click.
  writeFileSync(usageFileA, JSON.stringify({
    plan: 'Max',
    windows: [
      { window: '5h', percent: 62, resets_at: isoIn(2 * 3600e3 + 10 * 60e3) },
      { window: 'weekly', percent: 41, resets_at: isoIn((5 * 24 + 20) * 3600e3) },
    ],
  }));
  await usageDialog.getByRole('button', { name: 'Refresh usage' }).click();
  await usageDialog.getByText('62%').first().waitFor();
  await usageDialog.getByText('41%').first().waitFor();
  await usageDialog.getByRole('button', { name: 'Refresh usage' }).click();
  await usageDialog.getByRole('status').waitFor();
  step('manual refresh updates usage (62% / 41%) and second refresh within 30s surfaces rate limit');

  // Close popover via Escape.
  await page.keyboard.press('Escape');
  assert.equal(await usageDialog.count(), 0);

  // 4. Pair Node B (VPS Jakarta) from StatusBar node switcher.
  const hostBtn = statusBar.getByRole('button', { name: /Local/ });
  await hostBtn.click();
  const hostDialog = page.getByRole('dialog', { name: 'Run agents on' });
  await hostDialog.waitFor();
  await hostDialog.getByRole('button', { name: 'Pair another node' }).click();
  await hostDialog.getByLabel('Node address').fill(originB);
  await hostDialog.getByLabel('Pairing code').fill(browserCodeB);
  await hostDialog.getByRole('button', { name: 'Pair node' }).click();

  // Workbench should switch cleanly to VPS Jakarta: Kai + VPS Space + 11% usage, no Local data.
  await page.getByText('Hello from VPS Jakarta.').first().waitFor();
  await statusBar.getByRole('button', { name: /VPS Jakarta/ }).waitFor();
  assert.equal(await page.getByText('Hello from Local node.').count(), 0, 'Local messages must not leak into VPS view');
  assert.match(await statusBar.getByRole('button', { name: /Used/ }).innerText(), /11%/);
  assert.doesNotMatch(await statusBar.getByRole('button', { name: /Used/ }).innerText(), /62%/);
  step('pairing and switching to VPS Jakarta loads VPS space, agent, and 11% usage cleanly');

  // 5. While on VPS Jakarta, send a message on Local via REST and verify it NEVER appears in VPS UI.
  const localCreds = await page.evaluate(() => {
    const raw = JSON.parse(sessionStorage.getItem('legos.pairing'));
    return raw.nodes.find((n) => n.name === 'Local');
  });
  const localAgents = await apiReq(originA, localCreds.token, '/agents');
  const localRheaId = localAgents.data.items[0].id;
  await apiReq(originA, localCreds.token, `/agents/${localRheaId}/chat/messages`, 'POST',
    { text: 'Background Local message' }, { 'Idempotency-Key': 'f5-local-bg-1' });
  await sleep(400);
  assert.equal(await page.getByText('Local follow-up reply.').count(), 0, 'Local stream events must not mix into VPS');

  // Send a message on VPS Jakarta and verify its reply streams on VPS.
  await page.getByRole('textbox', { name: 'Message' }).fill('Check VPS isolation');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.getByText('VPS isolated reply from Kai.').first().waitFor();
  step('events never mix across nodes while switched to VPS');

  // Screenshot Local/VPS switcher popover in light mode.
  await statusBar.getByRole('button', { name: /VPS Jakarta/ }).click();
  await hostDialog.waitFor();
  await page.screenshot({ path: join(shots, 'f5-nodes-light.png') });

  // 6. Switch back to Local and verify Local state + background message appear, VPS messages gone.
  await hostDialog.getByRole('button', { name: /Local/ }).click();
  await statusBar.getByRole('button', { name: /Local/ }).waitFor();
  await page.getByText('Local follow-up reply.').first().waitFor();
  assert.equal(await page.getByText('VPS isolated reply from Kai.').count(), 0, 'VPS messages must not leak back into Local');
  assert.match(await statusBar.getByRole('button', { name: /Used/ }).innerText(), /62%/);
  step('switching back to Local restores Local state, usage, and cursor cleanly');

  // 7. Verify zero token mixing and separate per-node cursors.
  const tokensA = seenTokensByOrigin.get(originA) || new Set();
  const tokensB = seenTokensByOrigin.get(originB) || new Set();
  assert.equal(tokensA.size, 1, `Expected 1 unique token for Local, got ${tokensA.size}`);
  assert.equal(tokensB.size, 1, `Expected 1 unique token for VPS, got ${tokensB.size}`);
  assert.notEqual([...tokensA][0], [...tokensB][0], 'Local and VPS tokens must be distinct and never mixed');
  const cursorKeys = await page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith('legos.cursor.')));
  assert.equal(cursorKeys.length, 2, `Expected 2 distinct per-node cursors, got ${cursorKeys.join(', ')}`);
  step('verified zero token mixing and separate per-node stream cursors');

  // 8. Dark theme screenshots for usage popover and node switcher.
  await page.evaluate(() => localStorage.setItem('legos.theme', 'dark'));
  await page.reload();
  await page.waitForSelector('html.dark');
  await page.getByText('Local follow-up reply.').first().waitFor();
  await statusBar.getByRole('button', { name: /Used/ }).click();
  await usageDialog.waitFor();
  await page.screenshot({ path: join(shots, 'f5-usage-dark.png') });
  await statusBar.getByRole('button', { name: /Local/ }).click();
  await hostDialog.waitFor();
  await page.screenshot({ path: join(shots, 'f5-nodes-dark.png') });
  step('captured dark theme screenshots for usage popover and node switcher');
} catch (error) {
  failed = true;
  console.error(error);
  await page?.screenshot({ path: join(shots, 'f5-ui-failure.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
