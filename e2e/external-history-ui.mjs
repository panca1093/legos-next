#!/usr/bin/env node
// Usage: node e2e/external-history-ui.mjs <RUN_ID>   (after verify-env.mjs launch; plants transcripts under the isolated HOME)
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';

const { chromium } = createRequire(new URL('../web/package.json', import.meta.url))('playwright-core');
const run = process.argv[2];
assert(run && /^[\w.-]+$/.test(run));
const state = JSON.parse(readFileSync(join(tmpdir(), 'legos-verify-' + run, 'state.json')));
const { daemon_url: origin, token, evidence_dir: evidence, space_id: space } = state;
assert.equal(new URL(origin).hostname, '127.0.0.1');
const api = async (path, body) => {
  const res = await fetch(origin + '/api/v1' + path, {
    method: body ? 'POST' : 'GET', body: body ? JSON.stringify(body) : undefined,
    headers: { authorization: 'Bearer ' + token, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID() },
  });
  const value = await res.json().catch(() => null);
  assert(res.ok, path + ' ' + res.status + ' ' + value?.detail);
  return value;
};
const pass = (m) => console.log('PASS', m);

const home = join(state.state_dir, 'home');
assert(home.includes('legos-verify-'), 'fake home must be the isolated one');
mkdirSync(join(state.state_dir, 'ext-repo'), { recursive: true });
const repo = realpathSync(join(state.state_dir, 'ext-repo'));
const git = (...args) => execFileSync('git', ['-C', repo, '-c', 'user.email=v@v', '-c', 'user.name=v', ...args], { stdio: 'ignore' });
if (!(await api(`/spaces/${space}/sources`)).items.some((s) => s.name === 'ext-repo')) {
  git('init', '-b', 'main'); writeFileSync(join(repo, 'a.txt'), 'a'); git('add', '.'); git('commit', '-m', 'init');
  await api(`/spaces/${space}/sources`, { kind: 'repo', mode: 'local', name: 'ext-repo', path: repo });
}

const jsonl = (lines) => lines.map((l) => JSON.stringify(l)).join('\n') + '\n';
const claudeDir = join(home, '.claude/projects/-ext');
mkdirSync(claudeDir, { recursive: true });
const turn = (type, content) => ({ type, sessionId: 'claude-ext-1', cwd: repo, timestamp: '2026-12-21T10:00:00.000Z', message: { role: type, content } });
writeFileSync(join(claudeDir, 'claude-ext-1.jsonl'), jsonl([
  turn('user', 'Rename the invoice exporter'),
  turn('assistant', [{ type: 'text', text: 'Renamed it to InvoiceWriter across 4 files.' }]),
  turn('user', [{ type: 'tool_result', content: 'API_KEY=do-not-leak' }]),
]));
const codexDir = join(home, '.codex/sessions/2026/12/20');
mkdirSync(codexDir, { recursive: true });
const msg = (role, text) => ({ timestamp: '2026-12-20T08:00:05.000Z', type: 'response_item', payload: { type: 'message', role, content: [{ type: role === 'user' ? 'input_text' : 'output_text', text }] } });
writeFileSync(join(codexDir, 'rollout-ext.jsonl'), jsonl([
  { timestamp: '2026-12-20T08:00:00.000Z', type: 'session_meta', payload: { id: 'codex-ext-1', cwd: '/tmp/somewhere-else' } },
  msg('user', 'Add retries to the uploader'), msg('assistant', 'Added exponential backoff.'),
]));

// The daemon scans at start and every 2 minutes, so ask for a rescan by waiting for the first scan to see nothing new:
// restart-free approach is not available, so poll until the index has caught up or fail.
let items = [];
for (let i = 0; i < 80 && items.length < 2; i++) {
  items = (await api('/history/external')).items;
  if (items.length < 2) await new Promise((r) => setTimeout(r, 3000));
}
assert.equal(items.length, 2, 'both transcripts indexed');
const claude = items.find((i) => i.engine === 'claude');
assert.equal(claude.title, 'Rename the invoice exporter');
assert.equal(claude.space_id, space);
assert(!JSON.stringify(items).includes('do-not-leak'), 'message bodies never leave the daemon');
assert.equal(claude.resume_command, `cd '${repo}' && claude --resume 'claude-ext-1'`);
assert.equal((await api(`/history/external?space_id=${space}`)).items.length, 1);
pass('HX-1 API returns metadata only, scoped by cwd, with resume commands');
const code = await api('/pairing-codes', {});
const phone = await (await fetch(origin + '/api/v1/pair', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ device_name: 'Phone', platform: 'ios', code: code.code }) })).json();
const refused = await fetch(origin + '/api/v1/history/external', { headers: { authorization: 'Bearer ' + phone.token } });
assert.equal(refused.status, 403);
pass('HX-5 a paired device without terminal access cannot read transcripts (403)');

await api(`/spaces/${space}/sessions`, { title: 'Verify host', mode: 'none', lead_agent_id: state.agent_id });
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(10000);
await page.addInitScript((v) => sessionStorage.setItem('legos.pairing', v), JSON.stringify({ origin, token, deviceId: 'verify', kind: 'remote' }));
const shot = async (key) => {
  for (const theme of ['light', 'dark']) {
    await page.evaluate((t) => { localStorage.setItem('legos.theme', t); document.documentElement.classList.toggle('dark', t === 'dark'); }, theme);
    await page.screenshot({ path: join(evidence, `external-history-${key}-${theme}.png`), animations: 'disabled' });
  }
};
try {
  await page.goto(state.web_url);
  await page.getByRole('button', { name: 'Verify host', exact: true }).first().click();
  await page.getByRole('button', { name: 'Toggle inspector' }).click();
  await page.getByRole('button', { name: 'Session history' }).click();
  await page.getByRole('button', { name: 'All', exact: true }).click();
  const panel = page.getByRole('complementary', { name: 'Workspace inspector' });
  const imported = panel.getByLabel(/Imported (claude|codex) session/);
  await imported.first().waitFor();
  assert.equal(await imported.count(), 2);
  await panel.getByText('Rename the invoice exporter').waitFor();
  await panel.getByText('Imported').first().waitFor();
  await panel.getByRole('button', { name: /^Payments\s*1$/ }).waitFor();
  await panel.getByRole('button', { name: /^No space\s*1$/ }).waitFor();
  await shot('all');

  pass('HX-2 All scope lists both imported sessions with an Imported badge');
  await page.getByRole('button', { name: 'Space', exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll('[aria-label^="Imported "]').length === 1);
  assert.equal(await panel.getByText('Add retries to the uploader').count(), 0);
  await shot('space');
  pass('HX-3 Space scope keeps only the session whose cwd is inside the repo');
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin: state.web_url }).catch(() => {});
  await panel.getByRole('button', { name: 'Copy resume command' }).click();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  assert.equal(copied, claude.resume_command);
  pass('HX-4 Copy resume command puts `cd <cwd> && claude --resume <id>` on the clipboard');
  const bulk = join(codexDir, 'bulk');
  mkdirSync(bulk, { recursive: true });
  for (let i = 0; i < 205; i++) {
    writeFileSync(join(bulk, `rollout-${i}.jsonl`), jsonl([
      { timestamp: '2026-12-19T08:00:00.000Z', type: 'session_meta', payload: { id: `bulk-${i}`, cwd: '/tmp/bulk' } },
      msg('user', `Bulk task ${i}`),
    ]));
  }
  for (let i = 0; i < 80 && !(await api('/history/external?limit=200')).next_cursor; i++) await new Promise((r) => setTimeout(r, 3000));
  await page.getByRole('button', { name: 'All', exact: true }).click();
  await page.reload();
  await page.getByRole('button', { name: 'Verify host', exact: true }).first().click();
  await page.getByRole('button', { name: 'Toggle inspector' }).click();
  await page.getByRole('button', { name: 'Session history' }).click();
  await page.getByRole('button', { name: 'All', exact: true }).click();
  const rows = panel.getByLabel(/Imported (claude|codex) session/);
  await rows.first().waitFor();
  assert.equal(await rows.count(), 200);
  await panel.getByRole('button', { name: 'Load more imported sessions' }).click();
  await page.waitForFunction(() => document.querySelectorAll('[aria-label^="Imported "]').length === 207);
  assert.equal(await panel.getByRole('button', { name: 'Load more imported sessions' }).count(), 0);
  pass('HX-6 Load more follows next_cursor: 200 rows, then all 207');

  const guest = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await guest.addInitScript((v) => sessionStorage.setItem('legos.pairing', v), JSON.stringify({ origin, token: phone.token, deviceId: phone.device.id, kind: 'remote' }));
  await guest.goto(state.web_url);
  await guest.getByRole('button', { name: 'Verify host', exact: true }).first().click();
  await guest.getByRole('button', { name: 'Toggle inspector' }).click();
  await guest.getByRole('button', { name: 'Session history' }).click();
  const hidden = guest.getByText(/hidden because this device has no terminal access/);
  await hidden.evaluate((el) => { el.dataset.kept = 'yes'; });
  await guest.getByLabel('Search past sessions').pressSequentially('invoice', { delay: 60 });
  await guest.waitForTimeout(300);
  assert.equal(await hidden.getAttribute('data-kept'), 'yes', 'the note stays put while searching');
  await guest.screenshot({ path: join(evidence, 'external-history-no-access-light.png'), animations: 'disabled' });
  await guest.getByRole('button', { name: 'Open General' }).click();
  await guest.getByRole('heading', { name: 'General', exact: true }).waitFor();
  await guest.getByRole('button', { name: 'Back from settings' }).click();
  await guest.route('**/history/external?*', (route) => route.fulfill({ status: 500, contentType: 'application/problem+json', body: '{"detail":"Index unavailable"}' }));
  await guest.getByRole('button', { name: 'All', exact: true }).click();
  await guest.getByText(/could not load\. Index unavailable/).waitFor();
  pass('HX-7 the panel says when imported sessions are hidden or failed, and opens General');
} finally {
  await browser.close();
}
