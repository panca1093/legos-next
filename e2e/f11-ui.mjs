#!/usr/bin/env node
// F11 acceptance: a phone approves a permission request over a private network from the daemon-served PWA.
// The Mac's private LAN address stands in for Tailscale.
// Usage: node e2e/f11-ui.mjs [--studio daemon/target/debug/studio] [--fakeengine daemon/target/fakeengine] [--shots e2e/screenshots]
import { spawn, execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { networkInterfaces, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'daemon/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'daemon/target/fakeengine'));
const shots = resolve(arg('shots', 'e2e/screenshots'));
mkdirSync(shots, { recursive: true });

const isPrivate = (a) => /^192\.168\./.test(a) || /^10\./.test(a) || /^172\.(1[6-9]|2\d|3[01])\./.test(a);
const ip = Object.values(networkInterfaces()).flat().find((i) => i && i.family === 'IPv4' && !i.internal && isPrivate(i.address))?.address;
if (!ip) { console.log('SKIP no private IPv4 address on this host'); process.exit(0); }

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '0.0.0.0', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pass = (text) => console.log(`PASS ${text}`);

if (!existsSync(join(root, 'web/dist/index.html'))) execFileSync('npm', ['run', 'build'], { cwd: join(root, 'web'), stdio: 'inherit' });

const dir = mkdtempSync(join(tmpdir(), 'legos-f11-ui-'));
const home = join(dir, 'home'); const bin = join(dir, 'bin'); const data = join(dir, 'data');
mkdirSync(home); mkdirSync(bin);
symlinkSync(fakeengine, join(bin, 'codex-acp'));
writeFileSync(join(bin, 'gh'), '#!/bin/sh\necho "Logged in to github.com"\nexit 0\n');
chmodSync(join(bin, 'gh'), 0o755);
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Codex: [
  [{ text: 'Starting on the phone task. ' }, { permission: { kind: 'execute', title: 'Run phone command' } }, { sleep_ms: 300 }, { text: 'Phone approval done.' }],
] }));
const env = { ...process.env, HOME: home, PATH: `${bin}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };

const repo = join(dir, 'repo');
mkdirSync(repo);
execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', 'init', '-b', 'main'], { cwd: repo, env, stdio: 'ignore' });
execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', 'commit', '--allow-empty', '-m', 'init'], { cwd: repo, env, stdio: 'ignore' });

const port = await freePort();
const base = `http://${ip}:${port}`;
const flags = ['--data', data, '--bind', 'lan', '--addr', ip, '--port', String(port), '--web', join(root, 'web/dist')];
const init = execFileSync(studio, ['init', ...flags], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)?.[1];
assert(code, `no pairing code in init output:\n${init}`);
const daemon = spawn(studio, ['serve', ...flags], { env, stdio: 'ignore' });
const cleanup = () => { try { daemon.kill(); } catch { /* gone */ } };
process.on('exit', cleanup);
for (let i = 0; ; i++) {
  try { if ((await fetch(`${base}/api/v1/health`)).ok) break; } catch { /* starting */ }
  assert(i < 150, 'daemon did not start');
  await sleep(100);
}

async function shotBoth(page, name) {
  for (const theme of ['light', 'dark']) {
    await page.evaluate((t) => { document.documentElement.classList.toggle('dark', t === 'dark'); localStorage.setItem('legos.theme', t); }, theme);
    await sleep(250);
    await page.screenshot({ path: join(shots, `f11-${name}-${theme}.png`) });
  }
  await page.evaluate(() => { document.documentElement.classList.remove('dark'); localStorage.setItem('legos.theme', 'light'); });
}
const storedToken = (page) => page.evaluate(() => {
  const raw = sessionStorage.getItem('legos.pairing');
  const stored = JSON.parse(raw);
  return (stored.nodes ? stored.nodes[0] : stored).token;
});

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let desktop; let phone;
try {
  // Daemon serves the PWA and the API on one private address.
  const index = await fetch(`${base}/`);
  assert.equal(index.status, 200);
  assert.match(await index.text(), /<div id="root"|<!doctype html>/i);
  assert.equal((await fetch(`${base}/manifest.webmanifest`)).status, 200);
  assert.equal((await fetch(`${base}/api/v1/health`)).status, 200);
  pass(`daemon at ${base} serves the SPA, manifest and API`);

  const evil = spawnSync('curl', ['-s', '-o', '/dev/null', '-w', '%{http_code}', '-H', 'Host: evil.example', `${base}/api/v1/health`], { encoding: 'utf8' });
  assert.equal(evil.stdout.trim(), '400', 'bad Host header');
  const localPair = await fetch(`${base}/api/v1/pair/local`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token: 'a'.repeat(64), device_name: 'evil', platform: 'cli' }) });
  assert.equal(localPair.status, 403, '/pair/local from the LAN address');
  pass('bad Host header gets 400; /pair/local from the LAN address gets 403');

  // Desktop pairs with the printed code and finishes onboarding.
  const dctx = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  desktop = await dctx.newPage();
  await desktop.goto(`${base}/`);
  await desktop.getByRole('button', { name: 'I have a pairing code' }).click();
  await desktop.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  assert.equal(await desktop.getByLabel('Server address').inputValue(), base);
  await desktop.getByLabel('Code character 1').fill(code);
  await desktop.getByRole('button', { name: /^Pair/ }).click();
  await desktop.getByText('Step 3 of 4').waitFor();
  await desktop.getByText('Detected').first().waitFor();
  await desktop.getByRole('button', { name: /^Continue/ }).click();
  await desktop.getByText('Step 4 of 4').waitFor();
  await desktop.getByRole('button', { name: /A repo/ }).click();
  await desktop.getByLabel('Repository path').fill(repo);
  await desktop.getByRole('button', { name: /^Create space/ }).click();
  await desktop.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
  await desktop.getByRole('button', { name: /^Open Codex/ }).click();
  await desktop.getByLabel('Workspace inspector').or(desktop.getByRole('complementary', { name: 'Workspace tree' })).first().waitFor();
  const dtoken = await storedToken(desktop);
  const dapi = (path, init = {}) => fetch(`${base}/api/v1${path}`, { ...init, headers: { Authorization: `Bearer ${dtoken}`, 'Content-Type': 'application/json', ...init.headers } });
  pass('desktop paired with the printed code over the LAN address and finished onboarding');

  // Phone asks an existing device.
  const pctx = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
  phone = await pctx.newPage();
  await phone.goto(`${base}/`);
  await phone.getByRole('button', { name: 'I have a pairing code' }).click();
  await phone.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  assert.equal(await phone.getByLabel('Server address').inputValue(), base, 'phone wizard defaults to the page origin');
  await phone.getByRole('button', { name: 'Ask an existing device' }).click();
  const approval = phone.locator('[aria-label^="Approval code"]');
  await phone.waitForFunction(() => /^[0-9]{4}$/.test(document.querySelector('[aria-label^="Approval code"]')?.textContent || ''));
  const phoneCode = (await approval.innerText()).trim();
  await phone.screenshot({ path: join(shots, 'f11-phone-ask-device.png') });
  const badge = desktop.getByLabel('1 pending device approval');
  await badge.first().waitFor({ timeout: 15000 });
  assert.equal(await desktop.locator('.permission-card').count(), 0, 'no approval card outside Settings');
  await desktop.getByRole('button', { name: 'Account menu' }).click();
  await desktop.getByRole('button', { name: /Settings, MCP/ }).locator('.nav-badge').waitFor();
  await desktop.getByRole('button', { name: /Settings, MCP/ }).click();
  const card = desktop.locator('.permission-card', { hasText: 'Approve new device' });
  await card.getByText(phoneCode, { exact: true }).waitFor({ timeout: 15000 });
  await shotBoth(desktop, 'desktop-approval-settings');
  await card.getByRole('button', { name: 'Approve' }).click();
  await desktop.getByText('No devices are waiting').waitFor();
  await badge.first().waitFor({ state: 'detached' });
  await phone.getByRole('heading', { name: 'Engines we found' }).waitFor();
  const ptoken = await storedToken(phone);
  assert.ok(ptoken);
  pass(`phone showed code ${phoneCode}, desktop card matched, approved, phone landed on Engines with a stored token`);

  await phone.getByText('Detected').first().waitFor();
  await phone.getByRole('button', { name: /^Continue/ }).click();
  await phone.getByRole('heading', { name: 'Open a space' }).waitFor();
  await phone.getByLabel('Space name').fill('Phone space');
  await phone.getByRole('button', { name: /^Create (empty )?space/ }).click();
  await phone.getByRole('heading', { name: 'Your studio is set up.' }).waitFor();
  await phone.getByRole('button', { name: /^Open Codex/ }).click();
  await phone.locator('.nav-rail, nav').first().waitFor();
  await shotBoth(phone, 'phone-home');
  pass('phone finished onboarding with its own space');

  const devices = await (await dapi('/devices')).json();
  const phoneDevice = devices.items.find((d) => !d.permissions?.includes('terminal') && !d.revoked_at);
  assert.ok(phoneDevice, 'a second device exists');
  assert.deepEqual(phoneDevice.permissions ?? [], [], 'phone device has no terminal permission');
  assert.equal((await fetch(`${base}/api/v1/pair-requests`, { headers: { Authorization: `Bearer ${ptoken}` } })).status, 403, 'phone cannot list pair requests');
  pass('phone device has no terminal permission');

  // Raise a permission request from the API, answer it on the phone.
  const spaces = await (await dapi('/spaces')).json();
  const space = spaces.items.find((s) => s.name === 'My first space');
  const sources = await (await dapi(`/spaces/${space.id}/sources`)).json();
  const sourceId = sources.items.find((s) => s.kind === 'repo').id;
  const created = await dapi(`/spaces/${space.id}/sessions`, { method: 'POST', body: JSON.stringify({ mode: 'checkout', source_id: sourceId, branch: 'main', title: 'phone task' }) });
  assert.equal(created.status, 201, await created.clone().text());
  const session = await created.json();
  const sent = await dapi(`/sessions/${session.id}/messages`, { method: 'POST', headers: { 'Idempotency-Key': 'f11-phone-1' }, body: JSON.stringify({ text: 'run the phone command' }) });
  assert.equal(sent.status, 202, await sent.clone().text());

  await phone.reload();
  await phone.getByRole('button', { name: /items? need you|need you/ }).first().waitFor({ timeout: 20000 }).catch(() => undefined);
  const needsButton = phone.getByRole('button', { name: /items? need you/ }).or(phone.getByRole('button', { name: /Needs/ }));
  await needsButton.first().click();
  await phone.getByRole('heading', { name: 'Needs you & goals' }).waitFor();
  await phone.locator('.inspector-approval summary', { hasText: 'phone task' }).click();
  await phone.getByText(/Allow Codex to .*\?/).first().waitFor();
  await shotBoth(phone, 'phone-permission');
  await phone.getByRole('button', { name: 'Allow once' }).first().click();
  for (let i = 0; ; i++) {
    const messages = await (await dapi(`/sessions/${session.id}/messages?latest=true`)).json();
    if (JSON.stringify(messages).includes('Phone approval done.')) break;
    assert(i < 100, 'turn did not complete after the phone answered');
    await sleep(200);
  }
  pass('phone answered the permission request with Allow once and the turn completed');
} catch (error) {
  failed = true;
  console.error(error);
  await desktop?.screenshot({ path: join(shots, 'f11-failure-desktop.png') }).catch(() => undefined);
  await phone?.screenshot({ path: join(shots, 'f11-failure-phone.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
