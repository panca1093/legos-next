#!/usr/bin/env node
// F4 UI acceptance in system Chrome: the Memory inspector tab against a fresh daemon, and the prototype's tab for comparison.
// Usage: node e2e/f4-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --model DIR [--shots /tmp/legos-shots]
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from 'node:fs';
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
const model = resolve(arg('model'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-f4-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Rhea: [[{ text: 'Ready.' }]] }));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };

const daemonPort = await freePort();
const webPort = await freePort();
const protoPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
mkdirSync(join(dir, 'home/.legos/models'), { recursive: true });
symlinkSync(model, join(dir, 'home/.legos/models/multilingual-e5-small'));
const vite = (cwd, port) => spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(port), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, cwd), stdio: 'ignore' });
const procs = [spawn(studio, ['serve'], { env, stdio: 'ignore' }), vite('web', webPort), vite('prototype', protoPort)];
const cleanup = () => procs.forEach((p) => p.kill());
process.on('exit', cleanup);

for (const url of [`http://127.0.0.1:${daemonPort}/api/v1/health`, `http://127.0.0.1:${webPort}/`, `http://127.0.0.1:${protoPort}/`]) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) break; } catch { /* not up yet */ }
    assert(i < 150, `${url} did not start`);
    await sleep(100);
  }
}

const base = `http://127.0.0.1:${daemonPort}/api/v1`;
const call = async (path, method = 'GET', body, token) => {
  const res = await fetch(base + path, { method, headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) }, body: body && JSON.stringify(body) });
  assert(res.ok, `${method} ${path} → ${res.status}`);
  return res.status === 204 ? null : res.json();
};
const paired = await call('/pair', 'POST', { code, device_name: 'F4 UI', platform: 'macos' });
const token = paired.token;
const space = await call('/spaces', 'POST', { name: 'Payments platform' }, token);
const agent = await call('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', space_ids: [space.id] }, token);
await call('/engines/eng_codex/test', 'POST', { agent_id: agent.id, space_id: space.id }, token);
const notes = [
  ['Deploy window', 'Production deploys happen on Tuesdays and Thursdays only.', true],
  ['Error handling', 'Wrap errors with context; never log request bodies that may hold card data.', false],
  ['Test commands', 'Run go test ./... and golangci-lint run before opening a pull request.', false],
];
for (const [title, body, pinned] of notes) await call('/memory', 'POST', { scope: 'space', scope_id: space.id, title, body, pinned }, token);
await call(`/spaces/${space.id}/sessions`, 'POST', { mode: 'none', title: 'Memory check' }, token);

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([pairing, dark]) => {
    sessionStorage.setItem('legos.pairing', pairing);
    if (!localStorage.getItem('legos.theme')) localStorage.setItem('legos.theme', dark);
    localStorage.setItem('legos.onboarded.v1', 'true');
  }, [JSON.stringify({ origin: `http://127.0.0.1:${daemonPort}`, token, deviceId: paired.device.id }), 'light']);
  page = await context.newPage();
  const openInspector = async () => {
    const toggle = page.getByRole('button', { name: 'Toggle inspector' });
    if (await toggle.getAttribute('aria-expanded') === 'false') await toggle.click();
  };
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Memory check' }).click();
  await openInspector();
  await page.getByRole('button', { name: 'Space memory' }).click();
  await page.getByText('Deploy window').waitFor();
  assert.equal(await page.getByRole('heading', { name: 'Space memory' }).count(), 1);
  step('Memory tab lists the space notes');

  await page.getByRole('button', { name: 'Add memory' }).click();
  await page.getByLabel('Note title').fill('Branch names');
  await page.getByLabel('Note details').fill('Use job/<agent>-<slug>; never push to main.');
  await page.getByRole('button', { name: 'Save note' }).click();
  await page.getByText('Branch names').waitFor();
  step('add a note');

  await page.getByRole('button', { name: /^Error handling/ }).click();
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  await page.getByLabel('Note details').fill('Wrap errors with context; never log card data.');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByText('Wrap errors with context; never log card data.').waitFor();
  await page.getByRole('button', { name: 'Pin Error handling' }).click();
  await page.getByRole('button', { name: 'Unpin Error handling' }).waitFor();
  step('edit with If-Match and pin');

  await page.getByRole('button', { name: /^Test commands/ }).click();
  await page.screenshot({ path: join(shots, 'f4-memory-light.png') });
  await page.getByRole('button', { name: 'Delete' }).click();
  await page.getByRole('status').getByText(/Deleted/).waitFor();
  await page.getByRole('button', { name: 'Undo' }).click();
  await page.getByText('Test commands').waitFor();
  step('delete offers a 10 s undo and undo keeps the note');

  const stored = (await call(`/memory?scope=space&scope_id=${space.id}`, 'GET', undefined, token)).items;
  assert.deepEqual(stored.map((n) => n.title).sort(), ['Branch names', 'Deploy window', 'Error handling', 'Test commands']);
  assert.equal(stored.find((n) => n.title === 'Error handling').pinned, true, JSON.stringify(stored));
  step('the daemon holds exactly what the tab shows');

  await page.evaluate(() => localStorage.setItem('legos.theme', 'dark'));
  await page.reload();
  await page.getByRole('button', { name: 'Memory check' }).click();
  await openInspector();
  await page.getByRole('button', { name: 'Space memory' }).click();
  await page.getByText('Deploy window').waitFor();
  await page.getByRole('button', { name: /^Deploy window/ }).click();
  await page.screenshot({ path: join(shots, 'f4-memory-dark.png') });
  step('dark theme');

  const proto = await (await browser.newContext({ viewport: { width: 1440, height: 860 } })).newPage();
  await proto.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
  await proto.goto(`http://127.0.0.1:${protoPort}/`);
  await proto.getByRole('button', { name: 'Sessions & code' }).click();
  await proto.getByRole('tab', { name: 'Space memory' }).click();
  await proto.getByText('Auto-memory enabled').waitFor();
  await proto.screenshot({ path: join(shots, 'f4-prototype-memory-light.png') });
  await proto.getByRole('button', { name: 'Account menu' }).click();
  await proto.getByRole('button', { name: 'Dark theme', exact: true }).click();
  await proto.mouse.click(280, 631);
  await sleep(600);
  await proto.screenshot({ path: join(shots, 'f4-prototype-memory-dark.png') });
  step('prototype reference screenshots');
} catch (error) {
  failed = true;
  console.error(error);
  await page?.screenshot({ path: join(shots, 'f4-ui-failure.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
