#!/usr/bin/env node
// G5 opening-chat UI verification (spec §5): fresh isolated daemons, fakeengine as codex-acp, no real tokens or engines.
// Usage: node e2e/g5-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots dir] [--only opening|drafts|approval]
// Counts prompts from the fakeengine prompt log and usage from /runs, so "no model call" is checked, not assumed.
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { startCodex } from './onboarding.mjs';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const only = arg('only', '');
const shots = resolve(arg('shots', '/tmp/legos-shots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
let passed = 0;
const failures = [];
const pass = (text) => { passed += 1; console.log(`PASS ${text}`); };
let current;
async function check(name, fn) {
  try { await fn(); pass(name); } catch (error) {
    failures.push(name);
    console.error(`FAIL ${name}\n`, String(error.message ?? error).split('\n').slice(0, 6).join('\n'));
    await current?.screenshot({ path: join(shots, `fail-${failures.length}.png`) }).catch(() => {});
    await current?.keyboard.press('Escape').catch(() => {});
  }
}
async function waitUrl(url) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) return; } catch { /* starting */ }
    assert(i < 200, `${url} did not start`);
    await sleep(100);
  }
}

const webPort = await freePort();
const vite = spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1', '--bypass-lock'], { cwd: join(root, 'web'), stdio: 'ignore' });
const procs = [vite];
const cleanup = () => procs.forEach((p) => { try { p.kill(); } catch { /* already dead */ } });
process.on('exit', cleanup);
await waitUrl(`http://127.0.0.1:${webPort}/`);
const web = `http://127.0.0.1:${webPort}/`;

// One isolated daemon: own HOME, own prompt log. `script` is the fakeengine script (agent key "Codex"; "Codex/home" scripts the home chat).
async function boot(label, script) {
  const dir = mkdtempSync(join(tmpdir(), `legos-g5-${label}-`));
  mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
  symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
  writeFileSync(join(dir, 'bin/codex'), '#!/bin/sh\n[ "$*" = "login status" ] && { echo "Logged in using ChatGPT"; exit 0; }\nexit 1\n');
  chmodSync(join(dir, 'bin/codex'), 0o755);
  const scriptPath = join(dir, 'turns.json');
  const prompts = join(dir, 'prompts');
  writeFileSync(scriptPath, JSON.stringify(script));
  const env = { ...process.env, SHELL: '/usr/bin/false', HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: scriptPath, LEGOS_FAKE_PROMPT_LOG: prompts };
  const port = await freePort();
  const init = execFileSync(studio, ['init', '--port', String(port)], { env, encoding: 'utf8' });
  const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
  procs.push(spawn(studio, ['serve'], { env, stdio: 'ignore' }));
  const origin = `http://127.0.0.1:${port}`;
  await waitUrl(`${origin}/api/v1/health`);
  const node = { dir, origin, code, token: '', deviceId: '', env, scriptPath, prompts };
  node.prompted = () => (existsSync(prompts) ? readFileSync(prompts, 'utf8').split('\n').filter(Boolean).length : 0);
  node.api = async (path, method = 'GET', body, want = [200, 201, 202]) => {
    const response = await fetch(`${origin}/api/v1${path}`, {
      method, body: body && JSON.stringify(body),
      headers: { 'content-type': 'application/json', ...(node.token && { authorization: `Bearer ${node.token}` }) },
    });
    const data = await response.json().catch(() => null);
    assert(want.includes(response.status), `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
    return Object.assign(data ?? {}, { _status: response.status });
  };
  node.items = async (path) => (await node.api(path)).items;
  // Work created anywhere on the node: spaces, goals, issues, handoffs and agents.
  node.counts = async () => {
    const spaces = await node.items('/spaces');
    const issues = (await Promise.all(spaces.map((space) => node.items(`/spaces/${space.id}/issues`)))).flat();
    return { spaces: spaces.length, goals: (await node.items('/goals')).length, issues: issues.length, agents: (await node.items('/agents')).length, handoffs: (await node.items('/handoffs')).length };
  };
  node.runs = async () => (await node.items('/runs')).length;
  node.pair = async () => {
    const paired = await node.api('/pair', 'POST', { code: node.code, device_name: 'G5 UI', platform: 'macos' });
    node.token = paired.token; node.deviceId = paired.device.id;
  };
  // The engine test spawns the fakeengine, which reads its script once: write the script first. Probing without agent_id keeps the chat empty.
  node.teammate = async () => {
    const agent = await node.api('/engines/eng_codex/agent', 'POST', { name: 'Codex', character: 'planner' });
    node.agentId = agent.id;
    return agent;
  };
  node.probe = () => node.api('/engines/eng_codex/test', 'POST', {});
  return node;
}

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const open = async (node, viewport = { width: 1440, height: 900 }) => {
  const context = await browser.newContext({ viewport });
  await context.addInitScript(([value]) => { if (!sessionStorage.getItem('legos.pairing')) sessionStorage.setItem('legos.pairing', value); },
    [JSON.stringify({ origin: node.origin, token: node.token, deviceId: node.deviceId })]);
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  current = page;
  await page.goto(web);
  return page;
};
const shotBoth = async (page, name) => {
  for (const mode of ['light', 'dark']) {
    await page.evaluate((m) => { document.documentElement.classList.toggle('dark', m === 'dark'); localStorage.setItem('legos.theme', m); }, mode);
    await sleep(350);
    await page.screenshot({ path: join(shots, `${name}-${mode}.png`) });
  }
  await page.evaluate(() => { document.documentElement.classList.remove('dark'); localStorage.setItem('legos.theme', 'light'); });
  await sleep(150);
};
const say = async (page, text) => {
  await page.getByRole('textbox', { name: 'Message' }).fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
};
const cardsOf = async (node, chat) => (await node.items(`/agents/${node.agentId}/chat/messages`))
  .flatMap((m) => m.parts).filter((p) => p.card).map((p) => p.card);
const homeMessages = (node) => node.items(`/agents/${node.agentId}/chat/messages`);
const replies = (page) => page.getByLabel('Suggested replies').getByRole('button');
const replyLabels = async (page) => (await replies(page).allInnerTexts()).map((t) => t.trim());
const draftCard = (page, title) => page.getByTestId('draft-card').filter({ hasText: title });
const idle = async (node, page) => { await page.locator('button[aria-label="Stop turn"]').waitFor({ state: 'hidden' }).catch(() => {}); await sleep(400); };
const goalsBy = async (node, ids) => Promise.all(ids.map((id) => node.api(`/goals/${id}`)));
const waitGoal = async (node, id, states, ms = 40000) => {
  for (let t = 0; t < ms; t += 250) {
    const goal = await node.api(`/goals/${id}`);
    if (states.includes(goal.status)) return goal;
    await sleep(250);
  }
  throw new Error(`goal ${id} never reached ${states}`);
};
const finishGoal = async (node, id) => {
  const goal = await waitGoal(node, id, ['review', 'done']);
  if (goal.status === 'review') await node.api(`/goals/${id}/accept`, 'POST', {});
  return waitGoal(node, id, ['done']);
};

const turn = (...steps) => steps;
const text = (value) => ({ text: value });
const propose = (kind, title, payload) => ({ mcp: 'draft_propose', args: { kind, title, payload } });
const goalSpec = (title, extra = {}) => ({ title, outcome: `A finished ${title.toLowerCase()}`, scope: 'Only what the title says', done_criteria: ['It is one page', 'It names the risks'], type: 'doc', ...extra });
const worker = [[{ mcp: 'issue_report', args: { status: 'done', summary: 'Finished the work.' } }]];

let failed = false;
try {
  if (!only || only === 'opening') {
    // ---------------------------------------------------------------- N1: fresh UI onboarding, intro, name, entries, tour, ten turns
    const n1 = await boot('n1', { 'Codex/home': Array.from({ length: 12 }, (_, i) => turn(text(`Noted (${i + 1}). Tell me more.`))), Codex: worker });
    const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
    page.setDefaultTimeout(10000);
    current = page;
    await page.goto(web);
    await page.getByRole('button', { name: 'I have a pairing code' }).click();
    await page.getByLabel('Server address').fill(n1.origin);
    await page.getByLabel('Code character 1').fill(n1.code);
    await page.getByRole('button', { name: /^Pair/ }).click();
    await page.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
    await page.getByRole('textbox', { name: /^Agent name/ }).fill('Codex');
    await page.getByLabel('Harness').selectOption({ label: 'Codex' });
    const started = performance.now();
    await page.getByRole('button', { name: /^Start with / }).click();
    const intro = page.getByText(/I'm your first teammate/);
    await intro.waitFor({ timeout: 10000 });
    const introMs = Math.round(performance.now() - started);
    await page.getByText('What should I call you?').first().waitFor();
    const store = JSON.parse(await page.evaluate(() => sessionStorage.getItem('legos.pairing')));
    const active = store.nodes ? store.nodes.find((n) => n.id === store.activeId) : store;
    n1.token = active.token;
    n1.agentId = (await n1.items('/agents'))[0].id;

    await check('N1 intro, name question appear after Start with zero prompts and zero usage', async () => {
      console.log(`  intro visible ${introMs} ms after Start (includes agent creation + app render)`);
      assert.equal(n1.prompted(), 0, 'prompt log must be empty');
      assert.equal(await n1.runs(), 0, 'no run/usage rows');
      assert.deepEqual(await cardsOf(n1), ['home_intro', 'home_name']);
      assert.equal(await page.getByRole('group', { name: 'Where to start' }).count(), 0, 'entries are not shown before the name is saved');
      assert.equal(await page.locator('.inspector-content').count(), 0, 'inspector closed on entry');
      assert.equal(await page.getByRole('complementary', { name: 'Workspace tree' }).isVisible(), true, 'sidebar stays visible');
      await shotBoth(page, 'g5-01-intro');
    });

    await check('daemon answers /home under 1 s and again with the same messages (no engine)', async () => {
      const t0 = performance.now();
      const home = await n1.api('/home');
      assert.ok(performance.now() - t0 < 1000);
      assert.equal(home.state, 'intro');
      assert.equal(home.mode, 'none');
      assert.equal(home.agent_id, n1.agentId);
      assert.equal(n1.prompted(), 0);
    });

    await check('reload seeds nothing twice', async () => {
      await page.reload();
      await page.getByText(/I'm your first teammate/).waitFor();
      await sleep(500);
      assert.deepEqual(await cardsOf(n1), ['home_intro', 'home_name']);
      assert.equal(await page.getByText(/I'm your first teammate/).count(), 1);
      assert.equal(n1.prompted(), 0);
    });

    await check('name is saved on the node and the three entries appear after it', async () => {
      const field = page.getByRole('textbox', { name: /What should I call you/ });
      await field.fill('Panca');
      await page.getByRole('form', { name: 'Your name' }).getByRole('button', { name: 'Save' }).click();
      const entries = page.getByRole('group', { name: 'Where to start' });
      await entries.waitFor();
      for (const label of ['Plan with me', 'Got a task in mind?', 'Show me around']) await entries.getByRole('button', { name: new RegExp(label) }).waitFor();
      const home = await n1.api('/home');
      assert.equal(home.preferred_name, 'Panca');
      assert.equal(home.state, 'entries');
      assert.deepEqual(await cardsOf(n1), ['home_intro', 'home_name', 'home_entries']);
      await page.getByText('Nice to meet you, Panca').waitFor();
      assert.equal(n1.prompted(), 0);
      await shotBoth(page, 'g5-02-entries');
      await page.reload();
      await page.getByRole('group', { name: 'Where to start' }).waitFor();
      assert.equal((await n1.api('/home')).preferred_name, 'Panca');
    });

    // tour (before an entry is chosen, so the entries card is still there)
    const tourDialog = () => page.locator('[role=dialog][aria-modal=true]');
    const tourTitles = ['The rail', 'The sidebar', 'Needs you', 'The composer'];
    await check('tour: Next walks rail, sidebar, Needs you, composer, then Done restores the prior view', async () => {
      await page.getByRole('button', { name: 'Work Items' }).click();
      await page.getByRole('main', { name: 'Board' }).waitFor();
      await page.getByRole('button', { name: 'Sessions & code' }).click();
      await page.getByRole('group', { name: 'Where to start' }).getByRole('button', { name: /Show me around/ }).click();
      const prompts = n1.prompted();
      for (let i = 0; i < tourTitles.length; i++) {
        await tourDialog().filter({ has: page.getByText(tourTitles[i], { exact: true }) }).waitFor();
        const ring = await page.locator('.ring-2').first().boundingBox();
        assert.ok(ring && ring.width > 20 && ring.height > 20, `highlight box for ${tourTitles[i]}`);
        if (i === 1) await shotBoth(page, 'g5-03-tour-sidebar');
        await page.getByRole('button', { name: i === tourTitles.length - 1 ? 'Done' : 'Next', exact: true }).click();
      }
      await tourDialog().waitFor({ state: 'hidden' });
      assert.equal(n1.prompted(), prompts, 'tour makes no prompt call');
      assert.equal(await n1.runs(), 0);
      assert.equal(await page.locator('nav[aria-label="Primary navigation"] [aria-current="page"]').getAttribute('aria-label'), 'Sessions & code');
    });
    await check('tour: Skip, Escape and keyboard (Tab stays inside, Enter advances) all close it and restore navigation', async () => {
      const start = async () => { await page.getByRole('group', { name: 'Where to start' }).getByRole('button', { name: /Show me around/ }).click(); await tourDialog().waitFor(); };
      await start();
      await page.getByRole('button', { name: 'Skip', exact: true }).click();
      await tourDialog().waitFor({ state: 'hidden' });
      await start();
      await page.keyboard.press('Escape');
      await tourDialog().waitFor({ state: 'hidden' });
      await start();
      assert.ok(await page.evaluate(() => Boolean(document.activeElement?.closest('[role=dialog]'))), 'focus moves into the tour');
      for (let i = 0; i < 6; i++) {
        await page.keyboard.press('Tab');
        assert.ok(await page.evaluate(() => Boolean(document.activeElement?.closest('[role=dialog]'))), 'focus stays in the tour');
      }
      await page.getByRole('button', { name: 'Next', exact: true }).focus();
      await page.keyboard.press('Enter');
      await tourDialog().filter({ has: page.getByText('The sidebar', { exact: true }) }).waitFor();
      await page.keyboard.press('Escape');
      await tourDialog().waitFor({ state: 'hidden' });
      assert.equal(n1.prompted(), 0);
    });
    await check('tour: account menu replays it and Done returns to the same tab and panes', async () => {
      await page.getByRole('button', { name: 'Account menu' }).click();
      await page.locator('.account-menu').getByRole('button', { name: 'Show me around' }).click();
      await tourDialog().waitFor();
      for (let i = 0; i < 3; i++) await page.getByRole('button', { name: 'Next', exact: true }).click();
      await page.getByRole('button', { name: 'Done', exact: true }).click();
      await tourDialog().waitFor({ state: 'hidden' });
      await page.getByRole('region', { name: 'Home Chat' }).waitFor();
      assert.equal(n1.prompted(), 0);
      assert.equal(await n1.runs(), 0);
      assert.deepEqual(await n1.counts(), { spaces: 0, goals: 0, issues: 0, agents: 1, handoffs: 0 });
    });

    await check('entry choices post a user message and a fixed reply with no engine turn', async () => {
      const entries = page.getByRole('group', { name: 'Where to start' });
      await entries.getByRole('button', { name: /Plan with me/ }).click();
      await page.getByText("What do you want to orchestrate? I'll break it into goals.").first().waitFor();
      await entries.waitFor({ state: 'hidden' });
      assert.equal((await n1.api('/home')).mode, 'plan');
      assert.equal(n1.prompted(), 0);
      assert.equal(await n1.runs(), 0);
      assert.equal((await replyLabels(page)).length, 0, 'no shortcuts while only the fixed reply is shown');
      await shotBoth(page, 'g5-04-plan-mode');
    });

    await check('ten free-form turns without accepting create no space, goal, issue, handoff or agent', async () => {
      for (let n = 1; n <= 10; n++) {
        await say(page, `Thought ${n}: the export is slow and nobody knows why`);
        await page.getByText(`Noted (${n}). Tell me more.`).waitFor({ timeout: 30000 });
      }
      await sleep(500);
      assert.equal(n1.prompted(), 10);
      assert.deepEqual(await n1.counts(), { spaces: 0, goals: 0, issues: 0, agents: 1, handoffs: 0 });
      assert.equal((await n1.items('/drafts')).length, 0);
      const planReplies = await replyLabels(page);
      assert.ok(planReplies.length >= 2 && planReplies.length <= 4 && planReplies.includes('Propose the plan'), `plan shortcuts after a conversational turn: ${planReplies}`);
      assert.deepEqual(await n1.counts(), { spaces: 0, goals: 0, issues: 0, agents: 1, handoffs: 0 }, 'no shortcut starts work by itself');
      await shotBoth(page, 'g5-05-ten-turns');
    });

    await check('node switch and a second device keep one intro and one name card', async () => {
      const n3 = await boot('n3', { 'Codex/home': [turn(text('Got it.'))], Codex: worker });
      await n3.pair();
      await n3.teammate();
      await n3.probe();
      await page.getByTitle(/^Daemon ·/).click();
      await page.getByRole('button', { name: 'Pair another node' }).click();
      await page.getByLabel('Node address').fill(n3.origin);
      const second = await n3.api('/pairing-codes', 'POST', {});
      await page.getByLabel('Pairing code').fill(second.code);
      await page.getByRole('button', { name: 'Pair node' }).click();
      await page.getByTitle(new RegExp(`^Daemon · ${new URL(n3.origin).host}`)).waitFor({ timeout: 15000 });
      await page.getByText(/I'm your first teammate/).waitFor({ timeout: 15000 });
      assert.equal(await page.getByText('Panca', { exact: true }).count(), 0, 'the other node shows its own chat');
      assert.deepEqual(await cardsOf(n3), ['home_intro', 'home_name'], 'switching to a new node seeds it exactly once');
      assert.equal(n3.prompted(), 0);
      await page.reload();
      await page.getByText(/I'm your first teammate/).waitFor();
      for (const target of [0, 1]) {
        await page.getByTitle(/^Daemon ·/).click();
        await page.locator('.node-option').nth(target).click();
        await sleep(1000);
      }
      assert.deepEqual(await cardsOf(n3), ['home_intro', 'home_name']);
      assert.equal(n1.prompted(), 10);
      const first = await cardsOf(n1);
      assert.equal(first.filter((c) => c === 'home_intro').length, 1);
      assert.equal(first.filter((c) => c === 'home_name').length, 1);
    });

    await check('two concurrent clients on a fresh node seed the intro once', async () => {
      const n4 = await boot('n4', { 'Codex/home': [turn(text('Got it.'))], Codex: worker });
      await n4.pair();
      await n4.teammate();
      await n4.probe();
      const [a, b] = await Promise.all([open(n4), open(n4)]);
      await Promise.all([a.getByText(/I'm your first teammate/).waitFor(), b.getByText(/I'm your first teammate/).waitFor()]);
      await Promise.all(Array.from({ length: 6 }, () => n4.api('/home')));
      await sleep(500);
      assert.deepEqual(await cardsOf(n4), ['home_intro', 'home_name']);
      assert.equal(await a.getByText(/I'm your first teammate/).count(), 1);
      assert.equal(n4.prompted(), 0);
      assert.equal(await n4.runs(), 0);
      // typing instead of choosing: save the name, then type; entries close and the typed text is a task
      await a.getByRole('textbox', { name: /What should I call you/ }).fill('Ayu');
      await a.getByRole('form', { name: 'Your name' }).getByRole('button', { name: 'Save' }).click();
      await a.getByRole('group', { name: 'Where to start' }).waitFor();
      await b.reload();
      await b.getByRole('group', { name: 'Where to start' }).waitFor();
      await say(a, 'Fix my invoice export');
      await a.getByRole('group', { name: 'Where to start' }).waitFor({ state: 'hidden' });
      await a.getByText('Got it.').first().waitFor({ timeout: 30000 });
      assert.equal((await n4.api('/home')).mode, 'task');
      assert.equal(n4.prompted(), 1);
      assert.deepEqual(await n4.counts(), { spaces: 0, goals: 0, issues: 0, agents: 1, handoffs: 0 });
      await b.reload();
      assert.equal(await b.getByRole('group', { name: 'Where to start' }).count(), 0, 'entries stay closed on the other client');
      await a.context().close(); await b.context().close();
    });

    await check('mobile: intro, name, entries, shortcuts, tour and composer fit a phone viewport', async () => {
      const n5 = await boot('n5', { 'Codex/home': [turn(text('Understood.'))], Codex: worker });
      await n5.pair();
      await n5.teammate();
      await n5.probe();
      const phone = await open(n5, { width: 390, height: 844 });
      await phone.getByText(/I'm your first teammate/).waitFor();
      await shotBoth(phone, 'g5-06-mobile-intro');
      await phone.getByRole('textbox', { name: /What should I call you/ }).fill('Ayu');
      await phone.getByRole('form', { name: 'Your name' }).getByRole('button', { name: 'Save' }).click();
      const entries = phone.getByRole('group', { name: 'Where to start' });
      await entries.waitFor();
      const box = await entries.boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= 390, 'entries fit the width');
      assert.equal(await phone.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true, 'no horizontal overflow');
      await shotBoth(phone, 'g5-07-mobile-entries');
      await entries.getByRole('button', { name: /Show me around/ }).click();
      const dialog = phone.locator('[role=dialog][aria-modal=true]');
      await dialog.waitFor();
      const card = await dialog.boundingBox();
      assert.ok(card.x >= 0 && card.x + card.width <= 390, 'tour card inside the viewport');
      await shotBoth(phone, 'g5-08-mobile-tour');
      while (await dialog.count()) {
        const advance = phone.getByRole('button', { name: /^(Next|Done)$/, exact: false });
        await advance.click();
        await sleep(150);
      }
      assert.equal(n5.prompted(), 0);
      await entries.getByRole('button', { name: /Got a task in mind/ }).click();
      await say(phone, 'Plan a launch');
      await phone.getByText('Understood.').first().waitFor({ timeout: 30000 });
      await phone.context().close();
    });
    await page.context().close();
  }

  // ---------------------------------------------------------------- N2: drafts, accept, progress, quick replies, Your work
  if (!only || only === 'drafts') {
    const n2 = await boot('n2', {});
    await n2.pair();
    await n2.teammate();
    // An existing attached repo: code goals against that space need no folder from the card.
    const repo = join(n2.dir, 'repo');
    mkdirSync(repo);
    const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: repo, env: n2.env, stdio: 'ignore' });
    git('init', '-b', 'main'); git('commit', '--allow-empty', '-m', 'init');
    const repoSpace = await n2.api('/spaces', 'POST', { name: 'Repo space', agent_ids: [n2.agentId], lead_agent_id: n2.agentId });
    await n2.api(`/spaces/${repoSpace.id}/sources`, 'POST', { kind: 'repo', name: 'repo', path: repo, base_branch: 'main' });
    await n2.api('/home/name', 'PUT', { name: 'Panca' });
    const baseCounts = await n2.counts();
    // Home turns are keyed by the user's message so a restarted engine process still answers the right one.
    const reviseLast = (title) => turn(text('Revised.'), { mcp: 'draft_propose', args: { kind: 'goal', title, draft_id: '$last_draft_id', payload: goalSpec(title) } });
    const H = {
      'Maybe a weekly digest': turn(text('Interesting, what else?')),
      'It should be short': turn(text('Go on.')),
      'Mostly for the team lead': turn(text('And the constraint?')),
      'Propose a goal from this': turn(text('Here is a proposal.'), propose('goal', 'Weekly brief', goalSpec('Weekly brief'))),
      'Why is this needed?': turn(text('Because it removes the guesswork.')),
      'Make it shorter': reviseLast('Weekly brief, short'),
      'What happens next?': turn(text('The first goal runs now; I stop when I need you.')),
      'What did this cost?': turn(text('Reported cost is zero in tests.')),
      'Plan the launch': turn(text('A plan.'), propose('plan', 'Launch plan', { title: 'Launch plan', goals: [goalSpec('Positioning'), goalSpec('Messaging'), goalSpec('Rollout')] })),
      'One more idea': turn(text('One more.'), propose('goal', 'Declined idea', goalSpec('Declined idea'))),
      'Who could review this?': turn(text('A reviewer would help.'), propose('agent', 'Independent reviewer', { name: 'Rhea', purpose: 'Independent reviewer', why: 'A second pair of eyes on the launch plan', engine_id: 'eng_codex' })),
      'Fix the export code': turn(text('Code without a repo.'), propose('goal', 'Fix the export', goalSpec('Fix the export', { type: 'code' }))),
      'Another idea': turn(text('Stale test.'), propose('goal', 'Stale idea', goalSpec('Stale idea'))),
      'Different angle': reviseLast('Stale idea v2'),
      'Add a test for the export': turn(text('Code against the repo.'), propose('goal', 'Add export test', goalSpec('Add export test', { type: 'code', space_id: repoSpace.id }))),
    };
    writeFileSync(n2.scriptPath, JSON.stringify({ 'Codex/home': [turn(text('Okay.'))], ...Object.fromEntries(Object.entries(H).map(([key, value]) => [`Codex/home if ${key}`, [value]])), Codex: worker }));
    await n2.probe();
    const p2 = await open(n2);
    current = p2;
    await p2.getByRole('group', { name: 'Where to start' }).waitFor();
    let draftA;

    await check('brainstorm of any length creates nothing and offers Propose a goal from this', async () => {
      await p2.getByRole('group', { name: 'Where to start' }).getByRole('button', { name: /Got a task in mind/ }).click();
      await replies(p2).filter({ hasText: 'Brainstorm first' }).click();
      await p2.getByText(/I won't propose anything until you ask me to/).waitFor();
      assert.equal((await n2.api('/home')).mode, 'brainstorm');
      await p2.reload();
      await p2.getByText(/I won't propose anything until you ask me to/).waitFor();
      for (const [i, line] of ['Maybe a weekly digest', 'It should be short', 'Mostly for the team lead'].entries()) {
        await say(p2, line);
        await p2.getByText(['Interesting, what else?', 'Go on.', 'And the constraint?'][i]).first().waitFor({ timeout: 30000 });
      }
      await idle(n2, p2);
      assert.deepEqual(await n2.counts(), baseCounts);
      assert.equal((await n2.items('/drafts')).length, 0);
      const labels = await replyLabels(p2);
      assert.ok(labels.includes('Propose a goal from this') && labels.length >= 2 && labels.length <= 4, labels.join('|'));
      await shotBoth(p2, 'g5-09-brainstorm-replies');
    });

    await check('Propose a goal from this yields one goal card (title, outcome, scope, done criteria); nothing is created', async () => {
      await replies(p2).filter({ hasText: 'Propose a goal from this' }).click();
      const card = draftCard(p2, 'Weekly brief');
      await card.waitFor({ timeout: 30000 });
      for (const word of ['Outcome', 'Scope', 'Done when']) await card.getByText(word, { exact: true }).waitFor();
      await card.getByText('It names the risks').waitFor();
      await card.getByRole('button', { name: 'Accept and start' }).waitFor();
      assert.deepEqual(await n2.counts(), baseCounts);
      const [d] = await n2.items('/drafts');
      assert.equal(d.state, 'proposed'); assert.equal(d.revision, 1); assert.equal(d.kind, 'goal');
      draftA = d;
      await card.scrollIntoViewIfNeeded();
      await shotBoth(p2, 'g5-10-goal-card');
    });

    await check('quick replies on a proposal are 2-4, never accept/approve/start, and an answered question is not repeated', async () => {
      let labels = await replyLabels(p2);
      assert.ok(labels.length >= 2 && labels.length <= 4, labels.join('|'));
      for (const label of labels) assert.doesNotMatch(label, /accept|approve|start|continue|decline/i, label);
      const counts = await n2.counts();
      await replies(p2).filter({ hasText: 'Why is this needed?' }).click();
      await p2.getByText('Because it removes the guesswork.').waitFor({ timeout: 30000 });
      await idle(n2, p2);
      labels = await replyLabels(p2);
      assert.ok(!labels.includes('Why is this needed?'), `repeated: ${labels}`);
      assert.deepEqual(await n2.counts(), counts, 'a shortcut never creates work');
      assert.equal((await n2.api(`/drafts/${draftA.id}`)).state, 'proposed');
    });

    await check('Revise collects a reason, supersedes rev 1 and the engine posts rev 2 (new revision)', async () => {
      const card = draftCard(p2, 'Weekly brief').first();
      await card.getByRole('button', { name: 'Revise' }).click();
      await card.getByLabel('What should change?').fill('Make it shorter');
      await card.getByRole('button', { name: 'Send revision' }).click();
      const v2 = draftCard(p2, 'Weekly brief, short');
      await v2.waitFor({ timeout: 30000 });
      await v2.getByText(/revision 2/).waitFor();
      const drafts = await n2.items('/drafts');
      assert.equal(drafts.length, 2);
      const [one, two] = drafts;
      assert.equal(one.state, 'superseded'); assert.equal(one.revise_reason, 'Make it shorter');
      assert.equal(two.state, 'proposed'); assert.equal(two.revision, 2); assert.equal(two.supersedes_id, one.id);
      assert.deepEqual(await n2.counts(), baseCounts);
      const log = readFileSync(n2.prompts, 'utf8');
      assert.ok(log.includes(`draft_id ${one.id}`));
      await v2.scrollIntoViewIfNeeded();
      await shotBoth(p2, 'g5-11-revised');
    });

    let goalA;
    await check('double-clicking Accept (and replaying it through the API) creates exactly one goal with one session', async () => {
      const drafts = await n2.items('/drafts');
      const current = drafts.find((d) => d.state === 'proposed');
      const card = draftCard(p2, 'Weekly brief, short');
      const replay = n2.api(`/drafts/${current.id}/accept`, 'POST', { revision: current.revision });
      await card.getByRole('button', { name: 'Accept and start' }).dblclick();
      await replay;
      await sleep(800);
      await n2.api(`/drafts/${current.id}/accept`, 'POST', { revision: current.revision });
      const goals = await n2.items('/goals');
      assert.equal(goals.length, 1, 'exactly one goal');
      assert.equal((await n2.items('/spaces')).length, baseCounts.spaces + 1);
      const accepted = await n2.api(`/drafts/${current.id}`);
      assert.equal(accepted.state, 'accepted');
      assert.deepEqual(accepted.result.goal_ids, [goals[0].id]);
      assert.deepEqual(accepted.result.started_goal_ids, [goals[0].id]);
      goalA = goals[0];
    });

    await check('progress shows in the home chat after accept and replies become Watch / What happens next / Plan another goal', async () => {
      await p2.getByText('Accepted. The goal is started.').waitFor();
      await p2.getByTestId('draft-card').filter({ hasText: 'Weekly brief, short' }).getByRole('button', { name: 'Go to studio' }).waitFor();
      await sleep(300);
      const labels = await replyLabels(p2);
      assert.ok(labels.includes('Watch it in the studio') || labels.includes('Go to the studio'), labels.join('|'));
      assert.ok(labels.includes('Plan another goal'));
      assert.ok(labels.length >= 2 && labels.length <= 4);
      await replies(p2).filter({ hasText: 'What happens next?' }).click();
      await p2.getByText('The first goal runs now; I stop when I need you.').waitFor({ timeout: 30000 });
      await idle(n2, p2);
      assert.ok(!(await replyLabels(p2)).includes('What happens next?'), 'answered question is not offered again');
      await replies(p2).filter({ hasText: 'Plan another goal' }).click();
      const work = p2.getByRole('region', { name: 'Your work' });
      await work.waitFor();
      await shotBoth(p2, 'g5-12-plan-another-your-work');
      await finishGoal(n2, goalA.id);
      await p2.getByTestId('draft-card').filter({ hasText: 'Weekly brief, short' }).getByText('Done', { exact: true }).first().waitFor({ timeout: 30000 });
      await shotBoth(p2, 'g5-13-goal-done');
      const labels2 = await replyLabels(p2);
      assert.ok(labels2.includes('What did this cost?'), labels2.join('|'));
      assert.ok(labels2.includes('Go to the studio') && labels2.includes('Plan another goal') && labels2.length <= 4);
      await replies(p2).filter({ hasText: 'What did this cost?' }).click();
      await p2.getByText('Reported cost is zero in tests.').waitFor({ timeout: 30000 });
      await idle(n2, p2);
      assert.ok(!(await replyLabels(p2)).includes('What did this cost?'));
    });

    // plan accept
    let plan;
    await check('plan card: Accept creates all goals and starts only the first; Continue plan starts exactly one more', async () => {
      await say(p2, 'Plan the launch');
      const card = draftCard(p2, 'Launch plan');
      await card.waitFor({ timeout: 30000 });
      for (const step of ['1. Positioning', '2. Messaging', '3. Rollout']) await card.getByText(step).waitFor();
      await card.scrollIntoViewIfNeeded();
      await shotBoth(p2, 'g5-14-plan-card');
      // The app gets its goal list late, so the first goal ends before the app subscribes to its topic.
      const goalList = (url) => url.pathname === '/api/v1/goals';
      await p2.route(goalList, async (route) => {
        const response = await route.fetch();
        await sleep(5000);
        await route.fulfill({ response }).catch(() => undefined);
      }, { times: 1 });
      await card.getByRole('button', { name: 'Accept plan and start first goal' }).click();
      await p2.getByText(/Accepted the plan: 3 goals created/).waitFor();
      plan = (await n2.items('/drafts')).find((d) => d.kind === 'plan');
      assert.equal(plan.state, 'accepted');
      assert.equal(plan.result.goal_ids.length, 3);
      assert.deepEqual(plan.result.started_goal_ids, [plan.result.goal_ids[0]]);
      const goals = await goalsBy(n2, plan.result.goal_ids);
      assert.notEqual(goals[0].status, 'proposed');
      assert.equal(goals[1].status, 'proposed'); assert.equal(goals[2].status, 'proposed');
      assert.equal(await p2.getByRole('button', { name: 'Continue plan' }).count(), 0, 'not before the first goal is done');
      await finishGoal(n2, plan.result.goal_ids[0]);
      const button = card.getByRole('button', { name: 'Continue plan' });
      await button.waitFor({ timeout: 30000 });
      await button.scrollIntoViewIfNeeded();
      await shotBoth(p2, 'g5-15-continue-plan');
      await button.dblclick();
      await sleep(800);
      plan = await n2.api(`/drafts/${plan.id}`);
      assert.equal(plan.result.started_goal_ids.length, 2, 'Continue plan starts exactly one more');
      assert.equal((await n2.api(`/goals/${plan.result.goal_ids[2]}`)).status, 'proposed');
      await n2.api(`/drafts/${plan.id}/continue`, 'POST', undefined, [409]);
    });

    await check('decline creates nothing and leaves the draft declined', async () => {
      await say(p2, 'One more idea');
      const card = draftCard(p2, 'Declined idea');
      await card.waitFor({ timeout: 30000 });
      const counts = await n2.counts();
      await card.getByRole('button', { name: 'Decline' }).click();
      await card.getByText('Declined', { exact: true }).waitFor();
      assert.equal((await n2.items('/drafts')).find((d) => d.title === 'Declined idea').state, 'declined');
      assert.deepEqual(await n2.counts(), counts);
      assert.equal(await card.getByRole('button', { name: /Accept/ }).count(), 0);
    });

    await check('agent proposal shows purpose, engine and why; Accept adds one agent and runs no turn', async () => {
      await say(p2, 'Who could review this?');
      const card = draftCard(p2, 'Independent reviewer');
      await card.waitFor({ timeout: 30000 });
      for (const word of ['Purpose', 'Engine', 'Why']) await card.getByText(word, { exact: true }).waitFor();
      const before = await n2.counts();
      const prompts = n2.prompted();
      assert.equal(before.agents, 1, 'declined/proposed agent draft creates nothing');
      await card.scrollIntoViewIfNeeded();
      await shotBoth(p2, 'g5-16-agent-card');
      await card.getByRole('button', { name: 'Add Rhea' }).click();
      await card.getByText('Accepted', { exact: true }).waitFor();
      const agents = await n2.items('/agents');
      assert.equal(agents.length, 2);
      const rhea = agents.find((a) => a.name === 'Rhea');
      assert.ok(rhea);
      assert.equal((await n2.items(`/runs?agent_id=${rhea.id}`)).length, 0, 'no engine turn for the new agent');
      assert.equal(n2.prompted(), prompts, 'accepting an agent never triggers a silent handoff turn');
      assert.equal((await n2.items('/handoffs')).length, 0);
    });

    await check('G6: a code draft asks for its repo in the card, attaches it on accept and starts the goal', async () => {
      assert.equal(await p2.getByLabel('Repo path').count(), 0, 'no repo field before a proposal needs one');
      await say(p2, 'Fix the export code');
      const card = draftCard(p2, 'Fix the export');
      await card.waitFor({ timeout: 30000 });
      const d = (await n2.items('/drafts')).find((x) => x.title === 'Fix the export');
      assert.equal(d.needs_repo, true);
      const counts = await n2.counts();
      const accept = card.getByRole('button', { name: 'Accept and start' });
      assert.equal(await accept.isDisabled(), true);
      await card.getByText('Choose the repo to accept.').waitFor();
      await card.getByText('A folder on the machine the daemon runs on.').waitFor();
      await shotBoth(p2, 'g6-01-repo-request');
      const res = await fetch(`${n2.origin}/api/v1/drafts/${d.id}/accept`, { method: 'POST', headers: { authorization: `Bearer ${n2.token}`, 'content-type': 'application/json' }, body: JSON.stringify({ revision: 1 }) });
      assert.equal(res.status, 422);
      assert.equal((await res.json()).code, 'repo_required');
      assert.deepEqual(await n2.counts(), counts);

      const bare = join(n2.dir, 'origin.git');
      execFileSync('git', ['init', '--bare', bare], { stdio: 'ignore' });
      const work = join(n2.dir, 'export-service');
      mkdirSync(work);
      const wgit = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: work, env: n2.env, stdio: 'ignore' });
      wgit('init', '-b', 'main'); wgit('commit', '--allow-empty', '-m', 'init'); wgit('remote', 'add', 'origin', bare);
      await card.getByLabel('Repo path').fill(work);
      await card.getByRole('button', { name: 'Use path' }).click();
      await card.getByText(work).waitFor();
      await card.getByRole('button', { name: 'Change' }).waitFor();
      await card.getByText(/remote export-service .* reachable/).waitFor();
      assert.equal(await accept.isEnabled(), true);
      await shotBoth(p2, 'g6-02-repo-chosen');
      await accept.click();
      await card.getByText('Accepted', { exact: true }).first().waitFor();
      const done = (await n2.items('/drafts')).find((x) => x.id === d.id);
      assert.equal(done.state, 'accepted');
      assert.equal(done.result.started_goal_ids.length, 1);
      const sources = await n2.items(`/spaces/${done.result.space_id}/sources`);
      assert.equal(sources.length, 1);
      assert.equal(sources[0].kind, 'repo');
      assert.equal(sources[0].path, execFileSync('realpath', [work], { encoding: 'utf8' }).trim());
      const goal = await n2.api(`/goals/${done.result.goal_ids[0]}`);
      assert.equal(goal.type, 'code');
      assert.equal((await n2.counts()).spaces, counts.spaces + 1);
      await card.scrollIntoViewIfNeeded();
      await shotBoth(p2, 'g6-03-accepted');
    });

    await check('a stale revision is refused with a plain message and creates nothing', async () => {
      await say(p2, 'Another idea');
      await draftCard(p2, 'Stale idea').waitFor({ timeout: 30000 });
      const first = (await n2.items('/drafts')).find((d) => d.title === 'Stale idea');
      await n2.api(`/drafts/${first.id}/revise`, 'POST', { reason: 'Different angle' });
      const v2 = draftCard(p2, 'Stale idea v2');
      await v2.waitFor({ timeout: 30000 });
      const counts = await n2.counts();
      await p2.route('**/drafts/*/accept', (route) => route.continue({ postData: JSON.stringify({ revision: 1 }) }), { times: 1 });
      await v2.getByRole('button', { name: 'Accept and start' }).click();
      await v2.getByRole('alert').filter({ hasText: /This proposal changed, so nothing was created/ }).waitFor();
      assert.deepEqual(await n2.counts(), counts);
      const res = await fetch(`${n2.origin}/api/v1/drafts/${first.id}/accept`, { method: 'POST', headers: { authorization: `Bearer ${n2.token}`, 'content-type': 'application/json' }, body: JSON.stringify({ revision: 1 }) });
      assert.equal(res.status, 409);
      assert.equal((await res.json()).code, 'stale_draft');
    });

    await check('a code goal against an existing attached repo is accepted into that space', async () => {
      await say(p2, 'Add a test for the export');
      const card = draftCard(p2, 'Add export test');
      await card.waitFor({ timeout: 30000 });
      await card.getByRole('button', { name: 'Accept and start' }).click();
      await card.getByText('Accepted', { exact: true }).first().waitFor();
      const d = (await n2.items('/drafts')).find((x) => x.title === 'Add export test');
      assert.equal(d.result.space_id, repoSpace.id);
      const goal = await n2.api(`/goals/${d.result.goal_ids[0]}`);
      assert.equal(goal.type, 'code');
      assert.equal(goal.space_id, repoSpace.id);
    });

    await check('returning user sees their name and Your work (no three entries); Go to studio opens each goal where it lives', async () => {
      const goals = await n2.items('/goals');
      const spaces = new Set(goals.map((g) => g.space_id));
      assert.ok(spaces.size >= 3, 'goals live in different spaces');
      await p2.reload();
      const work = p2.getByRole('region', { name: 'Your work' });
      await work.waitFor();
      assert.equal(await p2.getByRole('group', { name: 'Where to start' }).count(), 0);
      assert.equal((await n2.api('/home')).state, 'work');
      assert.equal((await n2.api('/home')).preferred_name, 'Panca');
      for (const label of ['New task', 'Plan something new', 'Show me around']) await work.getByRole('button', { name: label }).waitFor();
      await shotBoth(p2, 'g5-18-your-work');
      const live = await n2.items('/goals');
      const titles = await work.locator('li').filter({ has: p2.getByRole('button', { name: 'Go to studio' }) }).locator('strong').allInnerTexts();
      assert.ok(titles.length >= 2, `open rows: ${titles}`);
      for (const [i, title] of titles.entries()) {
        const goal = live.find((g) => g.title === title);
        assert.ok(goal, title);
        await work.locator('li').filter({ hasText: title }).getByRole('button', { name: 'Go to studio' }).click();
        await sleep(700);
        const where = await p2.evaluate(() => ({
          thread: document.querySelector('section.chat-thread')?.getAttribute('aria-label'),
          tab: document.querySelector('[role=tab][aria-selected=true]')?.textContent,
        }));
        console.log(`  Go to studio for "${title}" (session ${goal.session_id}, space ${goal.space_id}) ->`, JSON.stringify(where));
        // Draft goals are sessionless (they run in the space's goals chat), so the destination is the goal's space.
        const space = (await n2.items('/spaces')).find((x) => x.id === goal.space_id);
        assert.equal(goal.session_id ?? null, null);
        const landing = p2.getByRole('heading', { name: /What.s next for|What are we working on\?/ });
        await landing.waitFor();
        const scope = p2.getByRole('group', { name: 'Session scope' });
        const spaceChip = scope.getByRole('button', { name: 'Space', exact: true });
        assert.equal(await spaceChip.innerText(), space.name, `${title}: the goal's space is selected`);
        const branchChip = scope.getByRole('button', { name: /^(Base branch|Branch)$/ });
        if (goal.candidate?.branch) {
          assert.ok((await branchChip.innerText()).includes(goal.candidate.branch), `${title}: the goal's branch is selected`);
          if (goal.candidate.worktree_id) assert.match(await p2.getByRole('button', { name: 'Worktree mode' }).innerText(), /On branch/);
        } else if (await branchChip.count()) assert.match(await branchChip.innerText(), /main/, `${title}: starts from main`);
        assert.equal(await p2.locator('section.chat-thread').isHidden(), true, `left the home chat for ${title}`);
        await shotBoth(p2, `g5-19-go-to-studio-${i}`);
        if (await landing.innerText() === 'What are we working on?') await shotBoth(p2, 'g5-24-landing-space');
        await p2.reload();
        await p2.getByRole('region', { name: 'Your work' }).waitFor();
      }
    });

    await check('Your work Plan something new / New task choose an entry mode without a prompt call', async () => {
      await p2.reload();
      const work = p2.getByRole('region', { name: 'Your work' });
      await work.waitFor();
      const prompts = n2.prompted();
      await work.getByRole('button', { name: 'Plan something new' }).click();
      await p2.getByText("What do you want to orchestrate? I'll break it into goals.").last().waitFor();
      assert.equal((await n2.api('/home')).mode, 'plan');
      assert.equal(n2.prompted(), prompts);
      await p2.reload();
      await work.getByRole('button', { name: 'New task' }).click();
      await replies(p2).filter({ hasText: 'Brainstorm first' }).waitFor({ timeout: 15000 });
      const labels = await replyLabels(p2);
      assert.ok(labels.includes('Brainstorm first') && labels.length >= 2 && labels.length <= 4, `brainstorm stays reachable with accepted goals: ${labels}`);
      await replies(p2).filter({ hasText: 'Brainstorm first' }).click();
      await p2.getByText(/I won't propose anything until you ask me to/).last().waitFor();
      assert.equal((await n2.api('/home')).mode, 'brainstorm');
      assert.equal(n2.prompted(), prompts);
      await replies(p2).filter({ hasText: 'Propose a goal from this' }).waitFor({ timeout: 15000 });
    });

    await p2.context().close();
  }

  // ---------------------------------------------------------------- N6: approval raised by an accepted goal shows in the home chat
  if (!only || only === 'approval') {
  const n6 = await boot('n6', {});
  await n6.pair();
  await n6.teammate();
  const repo6 = join(n6.dir, 'repo');
  mkdirSync(repo6);
  execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', 'init', '-b', 'main'], { cwd: repo6, env: n6.env, stdio: 'ignore' });
  execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', 'commit', '--allow-empty', '-m', 'init'], { cwd: repo6, env: n6.env, stdio: 'ignore' });
  const space6 = await n6.api('/spaces', 'POST', { name: 'Repo space', agent_ids: [n6.agentId], lead_agent_id: n6.agentId });
  await n6.api(`/spaces/${space6.id}/sources`, 'POST', { kind: 'repo', name: 'repo', path: repo6, base_branch: 'main' });
  writeFileSync(n6.scriptPath, JSON.stringify({
    'Codex/home': [turn(text('Okay.'))],
    'Codex/home if Run the check': [turn(text('Proposal.'), propose('goal', 'Check the export', goalSpec('Check the export', { type: 'code', space_id: space6.id })))],
    Codex: [[{ permission: { kind: 'execute', title: 'Run the export check' } }, { write: { path: 'checked.txt', content: 'ok\n' } }, { mcp: 'issue_report', args: { status: 'done', summary: 'Checked.' } }]],
  }));
  await n6.probe();
  await n6.api('/home/name', 'PUT', { name: 'Ayu' });
  const p6 = await open(n6);
  await check('an approval raised by an accepted goal reaches the home chat once, survives a reconnect and Allow once finishes the goal', async () => {
    await say(p6, 'Run the check');
    const card = draftCard(p6, 'Check the export');
    await card.waitFor({ timeout: 30000 });
    await card.getByRole('button', { name: 'Accept and start' }).click();
    await p6.getByText('Run the export check').first().waitFor({ timeout: 30000 });
    await p6.reload();
    await p6.getByText('Run the export check').first().waitFor({ timeout: 30000 });
    assert.equal(await p6.getByRole('button', { name: 'Allow once' }).count(), 1, 'one approval card after the reconnect');
    await shotBoth(p6, 'g5-20-approval');
    await p6.getByRole('button', { name: 'Allow once' }).click();
    const [goal] = await n6.items('/goals');
    await waitGoal(n6, goal.id, ['review', 'done']);
    assert.equal(await p6.getByRole('button', { name: 'Allow once' }).count(), 0);
  });
  await check('New chat with an agent opens the agent landing; sending creates a session led by that agent', async () => {
    await p6.getByRole('button', { name: /^New chat with / }).first().click();
    await p6.getByRole('heading', { name: 'What are we working on?' }).waitFor();
    await shotBoth(p6, 'g5-21-new-chat-with-agent');
    await p6.getByLabel('First message').fill('Hello from a new chat');
    await p6.getByRole('button', { name: 'Start session' }).click();
    await p6.getByText('Hello from a new chat').first().waitFor({ timeout: 30000 });
    const sessions = (await Promise.all((await n6.items('/spaces')).map((space) => n6.items(`/spaces/${space.id}/sessions`)))).flat();
    const made = sessions.find((session) => session.title?.startsWith('Hello from a new chat'));
    assert.ok(made?.lead_agent_id, 'the session has a lead agent');
  });
  await check('new-thread landing for an agent, a repo and a space renders on desktop and fits a phone in light and dark', async () => {
    const landings = async (page, tag, phone) => {
      const seen = new Set();
      const tree = page.getByRole('complementary', { name: 'Workspace tree' });
      const newChat = tree.getByRole('button', { name: /^New chat with / }).first();
      const scopedSessions = tree.getByRole('button', { name: /^New session in / });
      if (phone) await page.getByRole('tab', { name: /Home Chat/ }).waitFor();
      const sidebar = async () => {
        const toggle = page.getByRole('button', { name: 'Toggle sidebar' });
        if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
        await tree.waitFor();
      };
      await sidebar();
      await newChat.waitFor();
      await scopedSessions.first().waitFor();
      const count = (await scopedSessions.count()) + 1;
      for (let index = 0; index < count; index++) {
        await sidebar();
        if (index === 0) await newChat.click();
        else await scopedSessions.nth(index - 1).click();
        const heading = page.getByRole('heading', { name: /What are we working on\?|What.s next for/ });
        await heading.waitFor();
        const kind = /working on/.test(await heading.innerText()) ? 'agent' : /next for/.test(await heading.innerText()) ? 'repo' : 'space';
        if (seen.has(kind)) continue;
        seen.add(kind);
        if (phone) assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true, `${kind} landing has no horizontal overflow`);
        await shotBoth(page, `${tag}-${kind}`);
      }
      return seen;
    };
    const desktop = await landings(p6, 'g5-22-landing', false);
    assert.ok(desktop.has('agent') && desktop.has('space') || desktop.has('repo'), `desktop landings seen: ${[...desktop]}`);
    const phone = await open(n6, { width: 390, height: 844 });
    await phone.getByRole('button', { name: 'Chat', exact: true }).click();
    const seen = await landings(phone, 'g5-23-mobile-landing', true);
    assert.ok(seen.size >= 2, `phone landings seen: ${[...seen]}`);
    await phone.context().close();
  });
  await check('workspace dialog: both tabs on desktop and the new-space tab on a phone, light and dark', async () => {
    const dialogOpen = async (page) => { await page.getByRole('button', { name: 'Add space or repository' }).click(); await page.getByRole('dialog').waitFor(); };
    await dialogOpen(p6);
    await shotBoth(p6, 'g5-25-dialog-new-space');
    const dialog = p6.getByRole('dialog');
    await dialog.getByRole('button', { name: 'Add repository instead' }).click();
    await dialog.getByRole('combobox', { name: 'Space', exact: true }).waitFor();
    await shotBoth(p6, 'g5-25-dialog-add-repo');
    await p6.keyboard.press('Escape');
    const phone = await open(n6, { width: 390, height: 844 });
    await phone.getByRole('button', { name: 'Chat', exact: true }).click();
    await phone.getByRole('button', { name: 'Toggle sidebar' }).click();
    await dialogOpen(phone);
    const foot = await phone.locator('dialog footer').boundingBox();
    assert.ok(foot.y + foot.height <= 844, 'the footer stays inside the phone viewport');
    assert.equal(await phone.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true, 'no horizontal overflow');
    await shotBoth(phone, 'g5-26-mobile-dialog');
    await phone.context().close();
  });
  await p6.context().close();
  }
} catch (error) {
  failed = true;
  console.error(error);
} finally {
  await browser.close();
  cleanup();
}
console.log(`\n${passed} PASS, ${failures.length} FAIL${failures.length ? `: ${failures.join(' | ')}` : ''}`);
process.exit(failed || failures.length ? 1 : 0);
