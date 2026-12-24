#!/usr/bin/env node
// The desktop app looks for a new version by itself, on a controlled clock and with no server: the app calls are
// mocked. Restarting in front and timers in a covered window are macOS behaviour and are not checked here.
// Usage: node e2e/app-update-ui.mjs [--shots dir]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const at = process.argv.indexOf('--shots');
const shots = at > 0 ? resolve(process.argv[at + 1]) : '';
if (shots) mkdirSync(shots, { recursive: true });
const MIN = 60_000;
const NODE = 'http://127.0.0.1:7999';

const port = await new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const web = spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(port), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' });
process.on('exit', () => web.kill());
const url = `http://127.0.0.1:${port}/`;
for (let i = 0; ; i++) {
  try { if ((await fetch(url)).ok) break; } catch { /* starting */ }
  assert(i < 300, 'the web client did not start');
  await new Promise((done) => setTimeout(done, 100));
}

const browser = await chromium.launch({ channel: 'chrome', headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 860 } });
  await page.clock.install();
  await page.addInitScript((origin) => {
    window.isTauri = true;
    window.feed = { next: null, fail: true, checks: 0, downloading: false };
    const pairing = JSON.stringify({ activeId: 'local', nodes: [{ id: 'local', name: 'Local', kind: 'local', origin, token: 'fixture', deviceId: 'test' }] });
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
      transformCallback: () => 1,
      unregisterCallback: () => {},
      invoke: async (cmd) => {
        if (cmd === 'current_version') return '1.0.0';
        if (cmd === 'load_pairing') return pairing;
        if (cmd === 'read_local_token') return 'fixture';
        if (cmd === 'install_update') {
          if (window.feed.downloading) return new Promise(() => {});
          throw 'signature did not verify';
        }
        if (cmd !== 'check_update') return null;
        window.feed.checks++;
        if (window.feed.fail) throw 'error sending request (test feed)';
        return window.feed.next;
      },
    };
  }, NODE);
  // One ready agent, so the app skips onboarding.
  const reply = (path) => ({ items: path.endsWith('/agents') ? [{ id: 'agt_test', name: 'Rhea', ready: true }] : [] });
  await page.route(`${NODE}/**`, (route) => route.fulfill({ json: reply(new URL(route.request().url()).pathname), headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' } }));
  await page.routeWebSocket(/127\.0\.0\.1:7999/, () => {});

  const feed = (patch) => page.evaluate((p) => Object.assign(window.feed, p), patch);
  const checks = () => page.evaluate(() => window.feed.checks);
  const run = (ms) => page.clock.runFor(ms);
  const focus = async () => { await page.evaluate(() => window.dispatchEvent(new Event('focus'))); await run(100); };
  const row = page.getByRole('region', { name: 'Legos Studio version' });
  const card = page.getByRole('status', { name: 'App update' });
  const shot = async (name) => {
    if (!shots) return;
    for (const mode of ['light', 'dark']) {
      await page.evaluate((dark) => document.documentElement.classList.toggle('dark', dark), mode === 'dark');
      await run(1000);
      await row.screenshot({ path: join(shots, `${name}-${mode}.png`), animations: 'disabled' });
    }
  };
  const pass = (text) => console.log(`PASS ${text}`);

  await page.goto(url);
  await page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  await row.getByText("Couldn't check for updates").waitFor();
  await row.getByRole('alert').getByText('test feed').waitFor();
  assert.equal(await card.count(), 0);
  await shot('check-failed');
  pass('a failed check at launch shows in Settings with its reason, and no card');

  let before = await checks();
  await run(4 * MIN);
  assert.equal(await checks(), before);
  await feed({ fail: false });
  await run(2 * MIN);
  await row.getByText("You're up to date").waitFor();
  pass('the failed check is tried again within a few minutes');

  await feed({ next: '1.1.0' });
  before = await checks();
  await run(3 * 60 * MIN);
  assert.equal(await checks(), before);
  await run(62 * MIN);
  await card.waitFor();
  await row.getByText('1.1.0 is available').waitFor();
  pass('a new version appears after a few hours without a click');

  before = await checks();
  await feed({ fail: true });
  await run(5 * 60 * MIN);
  assert((await checks()) > before);
  await row.getByText('1.1.0 is available').waitFor();
  await card.waitFor();
  pass('a failed check of its own does not hide an update already found');

  await feed({ fail: false, next: '1.2.0' });
  before = await checks();
  while ((await checks()) === before) await run(MIN);
  before = await checks();
  await run(5 * MIN);
  await focus();
  assert.equal(await checks(), before);
  await run(26 * MIN);
  await focus();
  assert.equal(await checks(), before + 1);
  await row.getByText('1.2.0 is available').waitFor();
  pass('coming back to the front checks again after a while, not after a moment');

  // The card can lie over the Settings button, so click the card's own.
  await card.getByRole('button', { name: /update/i }).first().click();
  await row.getByText("Couldn't update to 1.2.0").waitFor();
  await run(5 * 60 * MIN);
  await row.getByRole('alert').getByText('signature did not verify').waitFor();
  pass('a check of its own keeps the reason an install failed');

  await feed({ next: '1.3.0' });
  await run(5 * 60 * MIN);
  await row.getByText('1.3.0 is available').waitFor();
  pass('a newer version replaces the failed one');

  await feed({ downloading: true });
  await card.getByRole('button', { name: /update/i }).first().click();
  await row.getByText('Updating to 1.3.0').waitFor();
  await feed({ next: '1.4.0' });
  before = await checks();
  await run(5 * 60 * MIN);
  await focus();
  await row.getByText('Updating to 1.3.0').waitFor();
  assert.equal(await row.getByRole('button').count(), 0);
  // Checks did run during the download; their answers were ignored.
  assert((await checks()) > before);
  pass('a check does not interrupt a download');
} finally {
  await browser.close();
  web.kill();
}
