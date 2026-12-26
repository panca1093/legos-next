#!/usr/bin/env node
// The composer agent picker: any agent can start a session and joins the space (verify-legos: sessions-and-chat).
// Usage: node e2e/agent-picker-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots]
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
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

const dir = mkdtempSync(join(tmpdir(), 'legos-agent-picker-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
symlinkSync(fakeengine, join(dir, 'bin/claude-agent-acp'));
symlinkSync(fakeengine, join(dir, 'bin/agy'));
// The first turn is held, so the effort control is opened while the engine refuses to tell its levels.
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Codex: [[{ sleep_ms: 4000 }, { text: 'Welcome to Studio Access.' }]] }));

const env = {
  ...process.env,
  HOME: join(dir, 'home'),
  PATH: `${join(dir, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
  LEGOS_FAKE_MODELS_CODEX_ACP: JSON.stringify([{ id: 'codex-fast', name: 'Codex Fast' }]),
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
const call = (path, method = 'GET', body, headers = {}) => fetch(`${origin}/api/v1${path}`, {
  method,
  body: body && JSON.stringify(body),
  headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }), ...headers },
});
const api = async (path, method = 'GET', body) => {
  const response = await call(path, method, body);
  const data = await response.json().catch(() => null);
  assert(response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
  return data;
};
const setDefault = async (level) => {
  const current = await call('/workspace/settings');
  const response = await call('/workspace/settings', 'PATCH', { default_policy: level }, { 'if-match': current.headers.get('etag') });
  assert(response.ok, `PATCH /workspace/settings: ${response.status} ${await response.text()}`);
};

const paired = await api('/pair', 'POST', { code, device_name: 'Picker UI', platform: 'macos' });
token = paired.token;
const home = (await api('/spaces', 'POST', { name: 'Payments' })).id;
const codex = await api('/engines/eng_codex/agent', 'POST', { space_id: home });
await api('/engines/eng_codex/test', 'POST', { agent_id: codex.id, space_id: home });
const empty = (await api('/spaces', 'POST', { name: 'Research' })).id;

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
const step = (text) => console.log(`PASS ${text}`);
const shot = async (name) => {
  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => {
      localStorage.setItem('legos.theme', value);
      document.documentElement.classList.toggle('dark', value === 'dark');
    }, theme);
    await sleep(200);
    await page.screenshot({ path: join(shots, `agent-picker-${name}-${theme}.png`) });
  }
};

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value),
    [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  page = await context.newPage();
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Sessions & code' }).click();

  const trigger = page.getByRole('button', { name: 'Agent', exact: true }).filter({ visible: true });
  await page.getByRole('button', { name: 'New session', exact: true }).first().click();
  await page.getByRole('button', { name: 'Space', exact: true }).click();
  await page.getByRole('menuitemradio', { name: /Research/ }).click();
  await trigger.filter({ hasText: 'Codex' }).waitFor({ timeout: 15000 });
  await page.getByText('Codex will be added to Research.').waitFor();
  await trigger.click();
  const menu = page.getByRole('listbox', { name: 'Agents' });
  await menu.getByText('Add to Research').waitFor();
  await menu.getByText('No agents yet').waitFor();
  await shot('new-session');
  const search = page.getByRole('combobox', { name: 'Search agents' });
  await search.fill('nobody');
  await menu.getByText('No agent matches').waitFor();
  await search.fill('cod');
  await search.press('Enter');
  await menu.waitFor({ state: 'hidden' });
  await trigger.filter({ hasText: 'Codex' }).waitFor();
  await trigger.click();
  step('typing filters the agents and Enter picks one');
  await page.keyboard.press('Escape');
  await menu.waitFor({ state: 'hidden' });
  step('a space with no agents still offers every agent, and says it will be added');

  const effort = page.getByRole('button', { name: 'Effort', exact: true }).filter({ visible: true });
  const levels = page.getByRole('group', { name: 'Effort' });
  await effort.click();
  assert.ok(await page.evaluate(() => !!document.activeElement.closest('.lx-effort')), 'focus stays on the effort control');
  await levels.getByRole('button', { name: 'High' }).click({ timeout: 15000 });
  await levels.waitFor({ state: 'hidden' });
  await effort.filter({ hasText: 'High' }).waitFor();
  step('effort opens sideways into the engine levels and closes on a pick');

  // The first effort save is lost: the retry has to save it again before sending.
  await page.route('**/api/v1/sessions/*/model', (route) => (route.request().method() === 'POST'
    ? route.abort().then(() => page.unroute('**/api/v1/sessions/*/model'))
    : route.fallback()));
  const draft = page.locator('.new-session-launch textarea');
  await draft.fill('Hello');
  await page.getByRole('button', { name: 'Start session', exact: true }).click();
  await page.getByRole('button', { name: 'Retry message' }).click({ timeout: 15000 });
  await page.getByRole('textbox', { name: 'Message' }).waitFor({ timeout: 15000 });
  assert.deepEqual((await api(`/spaces/${empty}`)).agent_ids, [codex.id]);
  step('starting the session adds the agent to the space, and a retry keeps the effort');

  await page.getByText('Research · no worktree').waitFor();
  await effort.click();
  await levels.getByRole('button', { name: 'High', pressed: true }).waitFor({ timeout: 15000 });
  await shot('effort');
  await page.keyboard.press('Escape');
  step('the session keeps the effort picked before it started');
  await trigger.click();
  await menu.getByRole('option', { name: /Codex/ }).waitFor();
  assert.equal(await menu.getByRole('button', { name: /Hand off|settings/i }).count(), 0);
  assert.equal(await page.getByRole('listbox', { name: 'Ready engines' }).count(), 0);
  await shot('chat');
  step('the chat composer shows the agent picker and quiet context, with no engine list');

  await page.keyboard.press('Escape');
  const ada = await api('/agents', 'POST', { name: 'Ada', role: 'Builder', engine_id: 'eng_codex' });
  await api('/spaces', 'POST', { name: 'Design', agent_ids: [ada.id], lead_agent_id: ada.id });
  await page.getByRole('button', { name: 'New session', exact: true }).first().click();
  const pickSpace = async (name) => {
    await page.getByRole('button', { name: 'Space', exact: true }).filter({ visible: true }).click();
    await page.getByRole('menuitemradio', { name }).click();
  };
  await pickSpace(/Payments/);
  await trigger.filter({ hasText: 'Codex' }).waitFor({ timeout: 15000 });
  await effort.click();
  await levels.getByRole('button', { name: 'High' }).click({ timeout: 15000 });
  await pickSpace(/Design/);
  await trigger.filter({ hasText: 'Ada' }).waitFor();
  await effort.click();
  await levels.getByRole('button', { name: 'High', pressed: false }).waitFor({ timeout: 15000 });
  step('an effort picked for one lead is dropped when the space brings another');

  await page.keyboard.press('Escape');
  let asked = 0;
  await page.route((url) => url.pathname.endsWith('/model'), (route) => {
    asked += 1;
    return route.fulfill({ status: 409, json: { detail: 'The session worktree is unavailable' } });
  });
  await effort.click();
  await page.waitForTimeout(3000);
  assert.equal(asked, 1);
  step('a refusal that no turn causes is asked once');
} catch (err) {
  failed = true;
  console.error(err);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
