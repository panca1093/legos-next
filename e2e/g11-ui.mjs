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
const name = 'Alfred';
const agent = await api('/agents', { name, role: 'builder', engine_id: 'eng_codex', space_ids: [space], can_lead: true });
const base = '/agents/' + agent.id;
const files = base + '/files/';
const routine = await api('/spaces/' + space + '/routines', { agent_id: agent.id, title: 'Review open branches', cron: '0 8 * * 1', enabled: false });
const rules = await api(files + 'AGENTS.md');
const session = await api('/spaces/' + space + '/sessions', { mode: 'none', title: 'Branch review ' + name, lead_agent_id: lead });
const fixture = join(state.state_dir, 'turns.json');
const script = JSON.parse(readFileSync(fixture));
script[name] = [[
  { quiet: true, mcp: 'instructions_propose', args: { base_hash: rules.hash, text: 'Check ancestry before opening a second PR.', reason: 'Reuse the review correction.' } },
  { quiet: true, mcp: 'memory_save', args: { title: 'Branch ancestry ' + name, body: 'Compare merge bases before creating a follow-up branch.' } },
  { text: 'Yes. The follow-up includes every commit from the original PR, plus one review fix. I’d update the original branch so the review history stays together.' },
]];
writeFileSync(fixture, JSON.stringify(script));
await api(base + '/chat/messages', { text: 'Does the follow-up PR include the original fixes?' });
const notes = async () => (await api('/memory?scope=agent&scope_id=' + agent.id)).items;
await eventually(async () => (await notes()).length === 1 && (await api(base)).status === 'idle');
const note = (await notes())[0];
assert(note.source?.turn_id);
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(7500);
const button = (name, root = page) => root.getByRole('button', { name, exact: typeof name === 'string' });
const panel = page.getByLabel(name + ' inspector', { exact: true });
const tab = name => page.getByRole('tab', { name, exact: true }).click();
const roster = label => page.getByRole('tab', { name: label, exact: typeof label === 'string' }).click();
const file = page.locator('section[aria-label="SOUL.md"]');
const settings = () => button(name + ' settings', panel).click();
const open = async (archived = false) => {
  await button('Org chart & A2A').click();
  await roster(archived ? 'Archived' : /^Agent roster/);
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
  await shot('home');
  await panel.getByText('Review instructions change').click();
  await shot('review');
  await button('Approve', panel).click();
  await eventually(async () => (await api(files + 'AGENTS.md')).text === 'Check ancestry before opening a second PR.');
  console.log('PASS AF-10 owner-approved diff applied');
  await shot('home-after');
  await tab('Chats');
  await shot('chats');
  await panel.getByPlaceholder('Search chats and workers').fill('no match');
  assert.equal(await button(/Home chat/, panel).count(), 0);
  await panel.getByPlaceholder('Search chats and workers').fill('');
  await button(/Home chat/, panel).waitFor();
  await tab('Tools');
  await panel.getByText(/Tool list unavailable/i).waitFor();
  await shot('tools');
  const capabilities = '**' + base + '/capabilities';
  await page.route(capabilities, route => route.fulfill({ json: { items: [
    { id: 'review', name: 'Review', delivery: 'gateway http' },
    { id: 'deploy', name: 'Deploy', reason: 'Disabled by owner' },
  ] } }));
  await tab('Home');
  await tab('Tools');
  await panel.getByText('gateway http').waitFor();
  await panel.getByText('Disabled by owner').waitFor();
  await shot('tools-contract-fixture');
  await page.unroute(capabilities);
  await tab('Files');
  await button('SOUL.md', panel).click();
  await shot('files');
  const editor = page.getByRole('textbox', { name: 'SOUL.md' });
  await editor.fill('Preserve my unfinished edit.');
  await button('AGENTS.md', panel).click();
  await page.getByRole('textbox', { name: 'AGENTS.md' }).waitFor();
  await button('SOUL.md', panel).click();
  assert.equal(await editor.innerText(), 'Preserve my unfinished edit.');
  const disk = await api(files + 'SOUL.md');
  await api(files + 'SOUL.md', { text: 'Changed in the IDE.' }, 'PUT', { 'If-Match': disk.hash });
  await button('Save', file).click({ timeout: 900 }).catch(() => {});
  await file.getByText(/changed on disk/).waitFor();
  assert.equal(await editor.innerText(), 'Preserve my unfinished edit.');
  await shot('files-conflict');
  await button('Keep draft for next save', file).click();
  assert.equal(await editor.innerText(), 'Preserve my unfinished edit.');
  const newer = await api(files + 'SOUL.md');
  await api(files + 'SOUL.md', { text: 'Another IDE save.' }, 'PUT', { 'If-Match': newer.hash });
  await button('Save', file).click({ timeout: 900 }).catch(() => {});
  await button('Discard draft and reload', file).click();
  await eventually(async () => (await editor.innerText()) === 'Another IDE save.');
  console.log('PASS AF-3/4 conflict preserves the draft and reloads disk content');
  await tab('Files');
  await button('memory/', panel).click();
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
  const schedule = panel.getByRole('checkbox', { name: /Review open branches/ });
  await schedule.click();
  await eventually(() => schedule.isChecked());
  await eventually(async () => (await api('/routines/' + routine.id)).enabled);
  await schedule.click();
  await eventually(async () => !(await schedule.isChecked()));
  await eventually(async () => !(await api('/routines/' + routine.id)).enabled);
  await button('Chat access level', panel).click();
  await panel.locator('[role="menuitemradio"][data-level="plan"]').click();
  await eventually(async () => (await api(base + '/chat/access')).level === 'plan');
  await panel.getByLabel('Role', { exact: true }).fill('writer');
  await button('Save role', panel).click();
  await eventually(async () => (await api(base)).role === 'writer');
  assert.equal((await api(base + '/chat/access')).level, 'plan');
  await button(/^Harness and model/, panel).click();
  const selector = button(/^Choose harness and model/, panel);
  await selector.click();
  await eventually(async () => selector.locator('img').evaluate(img => img.naturalWidth > 0));
  await eventually(async () => panel.locator('[aria-label="Harnesses"] img').first().evaluate(img => img.naturalWidth > 0));
  const search = panel.getByPlaceholder('Search models and harnesses');
  await eventually(async () => search.evaluate(el => el === document.activeElement));
  await search.fill('missing-model');
  await panel.getByText('No advertised model matches').waitFor();
  await search.fill('large');
  const selected = page.waitForResponse(r => r.url().endsWith(base + '/chat/model') && r.request().method() === 'POST');
  await button(/Large/, panel).last().click();
  assert((await selected).ok());
  await eventually(async () => (await api(base + '/chat/model')).current_model_id === 'large');
  const changed = page.waitForResponse(r => r.url().endsWith(base + '/chat/model') && r.request().method() === 'POST');
  await panel.getByRole('slider', { name: 'Effort' }).press('End');
  assert((await changed).ok());
  await eventually(async () => (await api(base + '/chat/model')).current_effort_id === 'high');
  await selector.filter({ hasText: /Large.*high/i }).waitFor();
  await shot('settings');
  await page.keyboard.press('Escape');
  await search.waitFor({ state: 'hidden' });
  await shot('model');
  await button('Back to settings', panel).click();
  await button('Edit', panel).click();
  const drawer = page.getByRole('dialog', { name: 'Edit ' + name });
  await button(/^Harness and model/, drawer).waitFor();
  await shot('edit');
  await page.keyboard.press('Escape');
  await drawer.waitFor({ state: 'hidden' });
  await button('Hire agent').click();
  const hire = page.getByRole('dialog', { name: 'Hire agent' });
  const suggestion = hire.getByLabel('Home chat access');
  assert.match(await suggestion.locator('option').first().innerText(), /Accept edits/);
  await hire.getByLabel('Role', { exact: true }).fill('finance');
  assert.match(await suggestion.locator('option').first().innerText(), /Plan/);
  await suggestion.selectOption('accept-edits');
  await hire.getByLabel('Role', { exact: true }).fill('reviewer');
  assert.equal(await suggestion.inputValue(), 'accept-edits');
  await button('Cancel', hire).click();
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
  await button('memory/', panel).click();
  await panel.getByText(/0 saved/).waitFor();
  await tab('Home');
  await settings();
  await api('/routines/' + routine.id, undefined, 'DELETE');
  await button('Archive agent', panel).click();
  await button('Confirm archive', panel).click();
  await panel.getByText(/Change the lead/).waitFor();
  await api('/sessions/' + routine.session_id, { lead_agent_id: lead }, 'PATCH');
  await button('Confirm archive', panel).click();
  await eventually(async () => (await api('/agents?archived=true')).items.some(a => a.id === agent.id));
  await open(true);
  await settings();
  await page.getByText('This chat is archived. Restore the agent to continue.').waitFor();
  assert.equal(await page.getByRole('button', { name: 'Send message' }).count(), 0);
  await shot('archived');
  await button('Restore', panel).click();
  await eventually(async () => (await api('/agents')).items.some(a => a.id === agent.id));
  await open();
  await settings();
  await button('Archive agent', panel).click();
  await button('Confirm archive', panel).click();
  await eventually(async () => (await api('/agents?archived=true')).items.some(a => a.id === agent.id));
  await open(true);
  await settings();
  await button('Delete permanently', panel).click();
  await button('Confirm permanent deletion', panel).click();
  await eventually(async () => !(await api('/agents?archived=true')).items.some(a => a.id === agent.id));
  assert((await api('/memory?scope=space&scope_id=' + space)).items.some(n => n.id === note.id));
  console.log('PASS AF-8 protected archive, restore and confirmed deletion, AF-12 shared note survives and private count after reload');
} catch (error) {
  await page.screenshot({ path: join(evidence, 'failure.png') });
  console.error((await page.locator('body').innerText()).slice(-1200));
  throw error;
} finally {
  await browser.close();
}
