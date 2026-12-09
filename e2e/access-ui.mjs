#!/usr/bin/env node
// Per-chat access level picker in system Chrome: default, override looser than default, keyboard/a11y, chat independence, Plan disabled on agy.
// Usage: node e2e/access-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine [--shots e2e/screenshots]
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

const dir = mkdtempSync(join(tmpdir(), 'legos-access-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
symlinkSync(fakeengine, join(dir, 'bin/claude-agent-acp'));
symlinkSync(fakeengine, join(dir, 'bin/agy'));
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Codex: [[{ text: 'Welcome to Studio Access.' }]] }));

const env = {
  ...process.env,
  HOME: join(dir, 'home'),
  PATH: `${join(dir, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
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

const paired = await api('/pair', 'POST', { code, device_name: 'Access UI', platform: 'macos' });
token = paired.token;
const space = (await api('/spaces', 'POST', { name: 'Studio Access' })).id;
const codexAgent = await api('/engines/eng_codex/agent', 'POST', { space_id: space });
await api('/engines/eng_codex/test', 'POST', { agent_id: codexAgent.id, space_id: space });
const agyAgent = await api('/engines/eng_antigravity/agent', 'POST', { space_id: space });
await api('/engines/eng_antigravity/test', 'POST', { agent_id: agyAgent.id, space_id: space });
await setDefault('accept-edits');

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
const setTheme = async (theme) => {
  await page.evaluate((value) => {
    localStorage.setItem('legos.theme', value);
    document.documentElement.classList.toggle('dark', value === 'dark');
  }, theme);
  await sleep(200);
};

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value),
    [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  page = await context.newPage();
  let chatAccessPath = '';
  page.on('request', (req) => {
    const m = new URL(req.url()).pathname.match(/\/api\/v1(\/agents\/[^/]+\/chat\/access)$/);
    if (m) chatAccessPath = m[1];
  });
  await page.goto(`http://127.0.0.1:${webPort}/`);

  const trigger = page.getByRole('button', { name: 'Chat access level' });
  const popover = page.getByRole('dialog', { name: 'Chat access level' });
  await trigger.waitFor({ timeout: 15000 });
  await trigger.filter({ hasText: 'Accept edits' }).waitFor({ timeout: 15000 });
  assert(chatAccessPath, 'picker requested the agent chat access endpoint');
  const homePath = chatAccessPath;

  // 1. Default level, popover options, screenshots.
  await trigger.click();
  await popover.waitFor();
  const options = popover.getByRole('option');
  assert.equal(await options.count(), 4);
  assert.deepEqual(await options.locator('.engine-picker-option-main').allTextContents(), ['Use default (Accept edits)', 'Plan', 'Accept edits', 'Full access']);
  assert.equal(await popover.getByRole('option', { name: /Use default \(Accept edits\)/ }).getAttribute('aria-selected'), 'true');
  await setTheme('light');
  await page.screenshot({ path: join(shots, 'access-ui-picker-light.png') });
  await setTheme('dark');
  await page.screenshot({ path: join(shots, 'access-ui-picker-dark.png') });
  await setTheme('light');
  step('direct chat shows Accept edits; popover has four options with "Use default (Accept edits)" selected; light and dark screenshots');

  // 2. Override looser than the default survives a default change.
  await popover.getByRole('option', { name: 'Full access' }).click();
  await trigger.filter({ hasText: 'Full access' }).waitFor({ timeout: 15000 });
  let access = await api(homePath);
  assert.deepEqual([access.level, access.source], ['full-access', 'chat']);
  await setDefault('plan');
  access = await api(homePath);
  assert.deepEqual([access.level, access.source, access.default], ['full-access', 'chat', 'plan']);
  await page.keyboard.press('Escape');
  await trigger.click();
  await popover.getByRole('option', { name: 'Use default (Plan)' }).waitFor({ timeout: 15000 });
  await popover.getByRole('option', { name: 'Use default (Plan)' }).click();
  await trigger.filter({ hasText: 'Plan' }).waitFor({ timeout: 15000 });
  access = await api(homePath);
  assert.deepEqual([access.level, access.source], ['plan', 'default']);
  step('Full access override stays full-access (source chat) when the default becomes plan; "Use default (Plan)" follows the default');
  await setDefault('accept-edits');
  await page.keyboard.press('Escape');
  await popover.waitFor({ state: 'hidden' });

  // 3. Keyboard and a11y.
  await page.getByRole('textbox', { name: 'Message' }).focus();
  let focused = false;
  for (let i = 0; i < 15 && !focused; i++) {
    await page.keyboard.press('Tab');
    focused = await trigger.evaluate((el) => el === document.activeElement);
  }
  assert(focused, 'access trigger reachable with Tab');
  assert.notEqual(await trigger.evaluate((el) => getComputedStyle(el).outlineStyle), 'none', 'trigger has visible focus outline');
  await page.keyboard.press('Enter');
  await popover.waitFor();
  const tags = await options.evaluateAll((els) => els.map((el) => [el.tagName, el.getAttribute('aria-selected')]));
  assert(tags.every(([tag]) => tag === 'BUTTON'));
  assert.deepEqual(tags.map(([, sel]) => sel), ['true', 'false', 'false', 'false']);
  await page.keyboard.press('Escape');
  await popover.waitFor({ state: 'hidden' });
  step('trigger reachable by Tab with visible focus outline; Escape closes; options are buttons with aria-selected');

  // 4. Another chat of the same space is independent.
  await trigger.click();
  await popover.getByRole('option', { name: 'Full access' }).click();
  await trigger.filter({ hasText: 'Full access' }).waitFor({ timeout: 15000 });
  const goals = await api(`/spaces/${space}/goals-chat/access`, 'POST', { level: 'plan' });
  assert.deepEqual([goals.level, goals.source], ['plan', 'chat']);
  access = await api(homePath);
  assert.deepEqual([access.level, access.source], ['full-access', 'chat']);
  step('setting the goals chat to Plan leaves the direct chat at its own Full access');

  // 5. Plan is disabled when the engine cannot enforce read-only mode.
  await page.locator('.engine-picker-trigger:not([aria-label="Chat access level"])').first().click();
  await page.getByRole('dialog', { name: 'Engine and model' }).getByRole('option', { name: /Antigravity/ }).click();
  await page.locator('.engine-picker-trigger', { hasText: 'Antigravity' }).waitFor({ timeout: 15000 });
  await page.keyboard.press('Escape');
  await trigger.click();
  await popover.waitFor();
  await popover.getByText('This engine cannot enforce read-only mode').first().waitFor({ timeout: 15000 });
  assert(await popover.getByRole('option', { name: /^Plan/ }).isDisabled(), 'Plan option disabled');
  step('Plan is disabled with "This engine cannot enforce read-only mode" on an Antigravity chat');
} catch (err) {
  failed = true;
  console.error(err);
  await page?.screenshot({ path: join(shots, 'access-ui-failure.png') }).catch(() => {});
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
