#!/usr/bin/env node
// F13 UI acceptance in system Chrome: engine & model picker (default-only + advertised models + ask-mode note),
// handoff offer card (decline creates nothing; accept creates one issue on the other engine and reports back), light & dark screenshots.
// Usage: node e2e/f13-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine [--shots e2e/screenshots] [--prototype http://127.0.0.1:3000]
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
const prototype = arg('prototype', '');
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-f13-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
// Three fake engines:
// 1. codex-acp: reports two models
// 2. claude-agent-acp: reports NO models (default only)
// 3. agy: cannot enforce read-only mode ("asks before every change")
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
symlinkSync(fakeengine, join(dir, 'bin/claude-agent-acp'));
symlinkSync(fakeengine, join(dir, 'bin/agy'));

writeFileSync(join(dir, 'turns.json'), JSON.stringify({
  Codex: [[
    {
      mcp: 'issue_report',
      args: {
        status: 'done',
        summary: 'Auth audit completed on Codex.',
      },
    },
  ]],
  'Claude Code': [[{ text: 'Welcome to Studio F13.' }], [
    {
      mcp: 'handoff',
      args: {
        engine: 'codex',
        title: 'Audit auth flow',
        brief: 'Inspect auth middleware and summarize gaps.',
      },
    },
    { text: 'I prepared a handoff offer for Codex.' },
  ]],
}));

const env = {
  ...process.env,
  HOME: join(dir, 'home'),
  PATH: `${join(dir, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
  LEGOS_FAKE_MODELS_CODEX_ACP: JSON.stringify([
    { id: 'codex-fast', name: 'Codex Fast' },
    { id: 'codex-pro', name: 'Codex Pro' },
  ]),
};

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

const origin = `http://127.0.0.1:${daemonPort}`;
let token = '';
const api = async (path, method = 'GET', body) => {
  const response = await fetch(`${origin}/api/v1${path}`, {
    method,
    body: body && JSON.stringify(body),
    headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) },
  });
  const data = await response.json().catch(() => null);
  assert(response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
  return data;
};

const paired = await api('/pair', 'POST', { code, device_name: 'F13 UI', platform: 'macos' });
token = paired.token;
const space = (await api('/spaces', 'POST', { name: 'Studio F13' })).id;
// Probe all three engines so they are "ready" without creating any custom agents.
const codexAgent = await api('/engines/eng_codex/agent', 'POST', { space_id: space });
await api('/engines/eng_codex/test', 'POST', { agent_id: codexAgent.id, space_id: space });
const claudeAgent = await api('/engines/eng_claude/agent', 'POST', { space_id: space });
await api('/engines/eng_claude/test', 'POST', { agent_id: claudeAgent.id, space_id: space });
const agyAgent = await api('/engines/eng_antigravity/agent', 'POST', { space_id: space });
await api('/engines/eng_antigravity/test', 'POST', { agent_id: agyAgent.id, space_id: space });

// Engine agents are hidden from the picker; a character makes each one pickable.
const showAgent = async (id) => {
  const current = await fetch(`${origin}/api/v1/agents/${id}`, { headers: { authorization: `Bearer ${token}` } });
  const response = await fetch(`${origin}/api/v1/agents/${id}`, {
    method: 'PATCH', body: JSON.stringify({ character: 'maker' }),
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', 'if-match': current.headers.get('etag') },
  });
  assert(response.ok, `PATCH /agents/${id}: ${response.status} ${await response.text()}`);
};
await showAgent(codexAgent.id);
await showAgent(claudeAgent.id);
await showAgent(agyAgent.id);

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
const shot = async (name) => {
  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => {
      localStorage.setItem('legos.theme', value);
      document.documentElement.classList.toggle('dark', value === 'dark');
    }, theme);
    await sleep(200);
    await page.screenshot({ path: join(shots, `f13-ui-${name}-${theme}.png`) });
  }
  await page.evaluate(() => {
    localStorage.setItem('legos.theme', 'light');
    document.documentElement.classList.remove('dark');
  });
  await sleep(200);
};

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value),
    [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  page = await context.newPage();
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Sessions & code' }).click();

  // 1. Open the agent picker: the named agents, the ask-mode note on agy, and the model list.
  const trigger = page.getByRole('button', { name: 'Agent', exact: true });
  await trigger.waitFor({ timeout: 15000 });
  await trigger.click();
  const popover = page.getByRole('listbox', { name: 'Agents' });
  await popover.waitFor();
  await popover.getByText('asks before every change').waitFor();
  await popover.getByRole('option', { name: /Codex/ }).click();
  await trigger.filter({ hasText: 'Codex' }).waitFor({ timeout: 15000 });
  await trigger.click();
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Load models' }).or(page.getByRole('group', { name: 'Model' })).first().waitFor({ timeout: 15000 });
  const models = page.getByRole('group', { name: 'Model' });
  const pro = models.getByRole('button', { name: 'Codex Pro' });
  await pro.click({ timeout: 15000 });
  await models.getByRole('button', { name: 'Codex Pro', pressed: true }).waitFor({ timeout: 15000 });
  await shot('picker');
  await trigger.click();
  assert.equal(await popover.getByRole('button', { name: /Hand off/ }).count(), 0);
  step('agent picker shows the agents, the ask-mode note on agy, and the models of the current agent');

  // 2. Switch to the Claude agent (reports no models -> shows Default only).
  await popover.getByRole('option', { name: /Claude Code/ }).click();
  await trigger.filter({ hasText: 'Claude Code' }).waitFor({ timeout: 15000 });
  await trigger.click();
  await page.getByRole('status').filter({ hasText: 'Default' }).waitFor({ timeout: 15000 });
  await page.keyboard.press('Escape');
  step('an agent whose engine reports no models shows Default only');

  // 3. A handoff offer is declined from its card -> creates nothing.
  await api('/handoffs', 'POST', { chat_kind: 'agent', chat_id: claudeAgent.id, space_id: space, engine_id: 'eng_codex', title: 'Declined task', brief: 'Should not create an issue.' });
  const declinedCard = page.getByTestId('handoff-card').filter({ hasText: 'Declined task' });
  await declinedCard.waitFor({ timeout: 15000 });
  await declinedCard.getByRole('button', { name: 'Decline' }).click();
  await declinedCard.getByText('Declined').waitFor({ timeout: 15000 });
  const issuesAfterDecline = await api(`/spaces/${space}/issues`);
  assert.equal(issuesAfterDecline.items.length, 0, 'declining handoff must create no issue');
  step('declining a handoff offer creates nothing');

  // 4. From Claude Code (not the home agent; the home chat is draft-only), the MCP handoff offers work to Codex; ACCEPT it and verify report-back.
  await page.getByRole('textbox', { name: 'Message' }).fill('Hand off auth audit to Codex');
  await page.getByRole('button', { name: 'Send message' }).click();
  const offerCard = page.getByTestId('handoff-card').filter({ hasText: 'Audit auth flow' });
  await offerCard.getByRole('button', { name: 'Accept' }).waitFor({ timeout: 20000 });
  await shot('handoff-offer');
  await offerCard.getByRole('button', { name: 'Accept' }).click();
  await page.getByText('Auth audit completed on Codex.').first().waitFor({ timeout: 30000 });
  const issuesAfterAccept = await api(`/spaces/${space}/issues`);
  assert.equal(issuesAfterAccept.items.length, 1, 'accepting handoff must create exactly one issue');
  await shot('handoff-done');
  step('accepting MCP handoff offer runs one issue on Codex and reports back');

  if (prototype) {
    const proto = await browser.newPage({ viewport: { width: 1440, height: 860 } });
    await proto.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
    await proto.goto(prototype);
    await proto.waitForLoadState('networkidle');
    await proto.screenshot({ path: join(shots, 'f13-prototype-light.png') });
    await proto.evaluate(() => document.documentElement.classList.add('dark'));
    await proto.screenshot({ path: join(shots, 'f13-prototype-dark.png') });
    await proto.close();
    step('prototype light and dark screenshots captured');
  }
} catch (err) {
  failed = true;
  console.error(err);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
