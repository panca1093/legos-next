#!/usr/bin/env node
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { setTimeout as sleep } from 'node:timers/promises';

const { chromium } = createRequire(new URL('../web/package.json', import.meta.url))('playwright-core');
const run = process.argv[2];
assert(run && /^[\w.-]+$/.test(run));
const state = JSON.parse(readFileSync(join(tmpdir(), 'legos-verify-' + run, 'state.json')));
const { daemon_url: origin, token, evidence_dir: evidence, space_id: space, agent_id: lead } = state;
assert.equal(new URL(origin).hostname, '127.0.0.1');
const api = async (path, body, method = body ? 'POST' : 'GET', extra = {}) => {
  const res = await fetch(origin + '/api/v1' + path, {
    method, body: JSON.stringify(body),
    headers: { authorization: 'Bearer ' + token, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID(), ...extra },
  });
  const value = await res.json().catch(() => null);
  assert(res.ok, method + ' ' + path + ' ' + res.status + ' ' + value?.detail);
  return value;
};
async function eventually(test) {
  for (let i = 0; i < 80; i++) {
    if (await test()) return;
    await sleep(125);
  }
  assert.fail('Timed out waiting for ' + test);
}
const name = 'Alfred' + Date.now().toString().slice(-5);
const agent = await api('/agents', { name, role: 'builder', engine_id: 'eng_codex', space_ids: [space], can_lead: true });
const base = '/agents/' + agent.id;
const files = base + '/files/';
const rules = await api(files + 'AGENTS.md');
const session = await api('/spaces/' + space + '/sessions', { mode: 'none', title: 'Branch review ' + name, lead_agent_id: lead });
const fixture = join(state.state_dir, 'turns.json');
const script = JSON.parse(readFileSync(fixture));
script[name] = [[
  { mcp: 'instructions_propose', args: { base_hash: rules.hash, text: 'Check ancestry before opening a second PR.', reason: 'Reuse the review correction.' } },
  { mcp: 'memory_save', args: { title: 'Branch ancestry ' + name, body: 'Compare merge bases before creating a follow-up branch.' } },
  { text: 'Review complete.' },
]];
writeFileSync(fixture, JSON.stringify(script));
await api(base + '/chat/messages', { text: 'Check the two branches.' });
const notes = async () => (await api('/memory?scope=agent&scope_id=' + agent.id)).items;
await eventually(async () => (await notes()).length === 1 && (await api(base)).status === 'idle');
const note = (await notes())[0];
assert(note.source?.turn_id);
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(7500);
const button = (name, root = page) => root.getByRole('button', { name, exact: typeof name === 'string' });
const tab = name => page.getByRole('tab', { name, exact: typeof name === 'string' }).click();
const panel = page.getByLabel(name + ' panel', { exact: true });
const settings = () => button(name + ' settings', panel).click();
const open = async (archived = false) => {
  await button('Org chart & A2A').click();
  await tab(archived ? 'Archived' : /^Agent roster/);
  await button('Open ' + name).click();
  await panel.waitFor();
};
const shot = async key => {
  for (const theme of ['light', 'dark']) {
    await page.evaluate(t => { localStorage.setItem('legos.theme', t); document.documentElement.classList.toggle('dark', t === 'dark'); }, theme);
    await page.screenshot({ path: join(evidence, key + '-' + theme + '.png'), animations: 'disabled' });
  }
};
try {
  await page.addInitScript(value => sessionStorage.setItem('legos.pairing', value), JSON.stringify({ origin, token, deviceId: 'verify', kind: 'remote' }));
  await page.goto(state.web_url);
  await open();
  await panel.getByText('Review instructions change').click();
  await shot('home');
  await button('Approve', panel).click();
  await eventually(async () => (await api(files + 'AGENTS.md')).text === 'Check ancestry before opening a second PR.');
  console.log('PASS AF-10 owner-approved diff applied');
  await tab('Chats');
  await shot('chats');
  await tab('Tools');
  await panel.getByText(/capabilities unavailable/i).waitFor();
  await shot('tools');
  await tab('Files');
  const editor = panel.getByRole('textbox', { name: 'SOUL.md' });
  await editor.fill('Preserve my unfinished edit.');
  const file = await api(files + 'SOUL.md');
  await api(files + 'SOUL.md', { text: 'Changed in the IDE.' }, 'PUT', { 'If-Match': file.hash });
  await button('Save', panel).click({ timeout: 900 }).catch(() => {});
  await panel.getByText(/changed on disk/).waitFor();
  assert.equal(await editor.inputValue(), 'Preserve my unfinished edit.');
  await shot('files-conflict');
  await button('Discard draft and reload', panel).click();
  assert.equal(await editor.inputValue(), 'Changed in the IDE.');
  console.log('PASS AF-3/4 conflict preserves the draft and reloads disk content');
  await button(/Branch ancestry/, panel).click();
  await button('Open source', panel).waitFor();
  await button('Promote to Space Memory', panel).click();
  await panel.getByLabel('Destination space').selectOption(space);
  await shot('move');
  await button('Cancel', panel).click();
  assert.equal((await notes()).length, 1);
  await button('Promote to Space Memory', panel).click();
  await panel.getByLabel('Destination space').selectOption(space);
  await button('Confirm move', panel).click();
  await eventually(async () => !(await notes()).length);
  assert((await api('/memory?scope=space&scope_id=' + space)).items.some(n => n.id === note.id));
  await panel.getByText(/0 saved/).waitFor();
  console.log('PASS AF-15 cancellation and move update both scopes');
  await tab('Home');
  await settings();
  await button(/^Harness and model/, panel).click();
  const changed = page.waitForResponse(r => r.url().endsWith(base + '/chat/model') && r.request().method() === 'POST');
  await panel.getByLabel('Effort', { exact: true }).selectOption('high');
  assert((await changed).ok());
  await eventually(async () => (await api(base + '/chat/model')).current_effort_id === 'high');
  await shot('settings');
  await button('Edit ' + name).click();
  const drawer = page.getByRole('dialog', { name: 'Edit ' + name });
  await button(/^Harness and model/, drawer).waitFor();
  await shot('edit');
  await page.keyboard.press('Escape');
  await drawer.waitFor({ state: 'hidden' });
  console.log('PASS AF-9 all tabs, shared settings, persisted effort and both themes');
  await button('Sessions & code').click();
  await page.getByText(session.title, { exact: true }).first().click();
  if (await button('Toggle inspector').getAttribute('aria-expanded') === 'false') await button('Toggle inspector').click();
  await button('Space memory').click();
  await button(/Branch ancestry/).first().waitFor();
  await shot('space-memory');
  await page.reload();
  await open();
  await tab('Files');
  await panel.getByText(/0 saved/).waitFor();
  await tab('Home');
  await settings();
  await button('Archive agent', panel).click();
  await button('Confirm archive', panel).click();
  await eventually(async () => (await api('/agents?archived=true')).items.some(a => a.id === agent.id));
  await open(true);
  await settings();
  await shot('archived');
  await button('Restore', panel).click();
  await eventually(async () => (await api('/agents')).items.some(a => a.id === agent.id));
  console.log('PASS AF-8 archive and restore, AF-12 space visibility after move and private count after reload');
} catch (error) {
  await page.screenshot({ path: join(evidence, 'failure.png') });
  console.error((await page.locator('body').innerText()).slice(-1200));
  throw error;
} finally {
  await browser.close();
}
