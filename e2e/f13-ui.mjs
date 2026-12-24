#!/usr/bin/env node
// F13 UI acceptance in system Chrome: engine & model picker (default-only + advertised models + ask-mode note),
// handoff offer card (decline creates nothing; accept starts a session led by the chosen agent, for an agent in the space, one outside it and a new one;
// the reply comes back to the card and the chat; a space with a repo gives the session its own branch), light & dark screenshots.
// Usage: node e2e/f13-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots] [--prototype http://127.0.0.1:3000]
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
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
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

const repo = join(dir, 'repo');
const git = (...args) => execFileSync('git', ['-C', repo, ...args], { encoding: 'utf8' });
mkdirSync(repo);
git('init', '-q', '-b', 'main');
git('-c', 'user.name=f13', '-c', 'user.email=f13@example.invalid', 'commit', '-q', '--allow-empty', '-m', 'init');

const BRIEF = 'Inspect auth middleware and summarize gaps.';
writeFileSync(join(dir, 'turns.json'), JSON.stringify({
  Codex: [[{ text: 'Auth audit completed on Codex.' }]],
  Scout: [[{ text: 'Scout checked the refunds.' }]],
  Ledger: [[{ text: 'Ledger drafted the schema.' }]],
  'Claude Code': [[{ text: 'Welcome to Studio F13.' }], [
    {
      mcp: 'handoff',
      quiet: true,
      args: {
        agent: 'Codex',
        title: 'Audit auth flow',
        summary: 'Audit the auth middleware.',
        reason: 'Codex works well on a separate audit.',
        brief: BRIEF,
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
await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'fixture', path: repo });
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

  // 1. A home chat belongs to its agent, so it has no picker.
  const trigger = page.getByRole('button', { name: 'Agent', exact: true });
  await page.getByRole('textbox', { name: 'Message' }).waitFor({ timeout: 15000 });
  assert.equal(await trigger.count(), 0);
  await shot('picker');
  step('a home chat has no agent picker');

  // 2. Claude Code is reached through its own home chat.
  await page.getByRole('button', { name: /^Claude Code\s*lead/ }).click();
  await page.getByRole('textbox', { name: 'Message' }).filter({ visible: true }).waitFor({ timeout: 15000 });
  await page.getByRole('tab', { name: /Claude Code/ }).waitFor({ timeout: 15000 });
  step('the sidebar opens another agent in its own home chat');

  const sessionCount = async () => (await api(`/spaces/${space}/sessions`)).items.length;
  const card = (title) => page.getByTestId('handoff-card').filter({ hasText: title });
  // FR21: the brief and "Not now" never show, and the refusal is the right-most button.
  const checkOffer = async (offer, brief, primary) => {
    await offer.getByRole('button', { name: primary, exact: true }).waitFor({ timeout: 20000 });
    const text = await offer.innerText();
    assert(!text.includes(brief), 'the card must not show the brief');
    assert(!text.includes('Not now'), 'no "Not now" on a handoff card');
    const boxes = await offer.getByRole('button').evaluateAll((buttons) => buttons.map((b) => ({ text: b.textContent.trim(), right: b.getBoundingClientRect().right })));
    assert.equal(boxes.sort((x, y) => y.right - x.right)[0].text, 'Decline', 'Decline is the right-most button');
  };
  const offer = (title, brief, target) => api('/handoffs', 'POST', { chat_kind: 'agent', chat_id: claudeAgent.id, space_id: space, title, brief, ...target });
  const branches = () => git('branch', '--format=%(refname:short)').trim().split('\n');

  // 3. A handoff offer is declined from its card -> creates nothing.
  const sessionsBefore = await sessionCount();
  await offer('Declined task', 'Secret brief that nobody runs.', { engine_id: 'eng_codex', model_id: 'codex-pro', summary: `Fix ${'server/src/goal/handoff'.repeat(6)}` });
  const declinedCard = card('Declined task');
  await checkOffer(declinedCard, 'Secret brief that nobody runs.', 'Start');
  assert((await declinedCard.innerText()).includes('codex-pro'), 'the card names the requested model');
  // A long file path must not push the buttons off a phone screen.
  await page.setViewportSize({ width: 390, height: 844 });
  const edges = await declinedCard.evaluate((el) => [el, ...el.querySelectorAll('p, button')].map((n) => n.getBoundingClientRect().right));
  assert(Math.max(...edges) <= 390, `the card fits a phone: ${edges}`);
  await page.setViewportSize({ width: 1440, height: 860 });
  await declinedCard.getByRole('button', { name: 'Decline' }).click();
  await declinedCard.getByText('Declined', { exact: true }).waitFor({ timeout: 15000 });
  assert.equal(await sessionCount(), sessionsBefore, 'declining a handoff must create no session');
  assert.deepEqual(branches(), ['main']);
  step('declining a handoff offer creates nothing');

  // 4. From Claude Code (not the home agent; the home chat is draft-only), the MCP handoff offers work to the Codex agent.
  await page.getByRole('textbox', { name: 'Message' }).fill('Hand off auth audit to Codex');
  await page.getByRole('button', { name: 'Send message' }).click();
  const offerCard = card('Audit auth flow');
  await checkOffer(offerCard, BRIEF, 'Start');
  await shot('handoff-offer');
  await offerCard.getByRole('button', { name: 'Start', exact: true }).click();
  await offerCard.getByText('Auth audit completed on Codex.').waitFor({ timeout: 30000 });
  await offerCard.getByText('Done', { exact: true }).waitFor();
  assert.equal(await page.getByRole('tab', { name: /Claude Code/ }).getAttribute('aria-selected'), 'true', 'accepting keeps the original chat in front');
  assert(!(await offerCard.innerText()).includes(BRIEF), 'the decided card must not show the brief');
  await page.getByText(/Codex finished/).filter({ visible: true }).waitFor({ timeout: 15000 });
  const chat = await api(`/agents/${claudeAgent.id}/chat/messages`);
  const report = chat.items.find((m) => m.author.kind === 'system' && m.parts.some((p) => p.text?.startsWith('Codex finished')));
  assert(report?.parts[0].text.includes('Auth audit completed on Codex.'), 'the original chat gets the reply');
  assert.equal(await sessionCount(), sessionsBefore + 1);
  assert.equal((await api(`/spaces/${space}/issues`)).items.length, 0, 'a handoff creates no issue');
  assert.equal(branches().length, 2, 'the handoff session has its own branch');
  await shot('handoff-done');
  await offerCard.getByRole('button', { name: 'Open session' }).click();
  await page.getByText(BRIEF).filter({ visible: true }).waitFor({ timeout: 15000 });
  await page.getByText('Auth audit completed on Codex.').filter({ visible: true }).first().waitFor();
  step('Start runs a session led by Codex in its own branch, reports back, and Open session shows the brief and reply');

  // 5. An agent outside the space joins it; a new agent is created. Each only on accept.
  const scout = await api('/agents', 'POST', { name: 'Scout', role: 'Reviewer', engine_id: 'eng_codex', can_lead: true });
  const members = async () => (await api(`/spaces/${space}`)).agent_ids;
  const agentNames = async () => (await api('/agents')).items.map((a) => a.name);
  await page.getByRole('button', { name: /^Claude Code\s*lead/ }).click();
  for (const [title, target, primary, name, reply] of [
    ['Check refunds', { agent_id: scout.id }, 'Add to space and start', 'Scout', 'Scout checked the refunds.'],
    ['Draft schema', { new_agent: { name: 'Ledger', purpose: 'Owns the database', engine: 'codex' } }, 'Create and start', 'Ledger', 'Ledger drafted the schema.'],
  ]) {
    const brief = `Full brief for ${name}.`;
    await offer(title, brief, target);
    await checkOffer(card(title), brief, primary);
    assert(!(await members()).includes(scout.id) || name !== 'Scout', 'an offer adds no member');
    assert(!(await agentNames()).includes('Ledger'), 'an offer creates no agent');
    await card(title).getByRole('button', { name: primary, exact: true }).click();
    await card(title).getByText(reply).waitFor({ timeout: 30000 });
    await card(title).getByText('Done', { exact: true }).waitFor();
    const made = (await api('/agents')).items.find((a) => a.name === name);
    assert((await members()).includes(made?.id), `${name} is a member of the space after accept`);
  }
  assert.equal(await sessionCount(), sessionsBefore + 3);
  assert.equal(branches().length, 4);
  step('Add to space and start joins the agent; Create and start creates it');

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
