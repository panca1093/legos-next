#!/usr/bin/env node
// Agent files as tabs, and the recovery paths of the settings restyle. Usage: node e2e/g13-files-ui.mjs <RUN_ID> after verify-env.mjs launch.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { join } from 'node:path';
import { tmpdir } from 'node:os';

const { chromium } = createRequire(new URL('../web/package.json', import.meta.url))('playwright-core');
const run = process.argv[2];
assert(run && /^[\w.-]+$/.test(run));
const state = JSON.parse(readFileSync(join(tmpdir(), 'legos-verify-' + run, 'state.json')));
const { daemon_url: origin, token, evidence_dir: evidence, space_id: space } = state;
assert.equal(new URL(origin).hostname, '127.0.0.1');
const home = join(state.state_dir, 'home');
const request = (path, body, method = body ? 'POST' : 'GET', extra = {}) => fetch(origin + '/api/v1' + path, {
  method, body: JSON.stringify(body),
  headers: { authorization: 'Bearer ' + token, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID(), ...extra },
});
const api = async (...args) => {
  const res = await request(...args);
  const value = await res.json().catch(() => null);
  assert(res.ok, args[0] + ' ' + res.status + ' ' + value?.detail);
  return value;
};
const skillText = (name, body) => `---\nname: ${name}\ndescription: Fixture\n---\n${body}\n`;
const folder = (path, name, body) => { mkdirSync(path, { recursive: true }); writeFileSync(join(path, 'SKILL.md'), skillText(name, body)); };

const agent = await api('/agents', { name: 'Tabby', role: 'builder', engine_id: 'eng_codex', space_ids: [space] });
const source = join(state.state_dir, 'private-skill');
folder(source, 'Private Notes', 'Version A');
const skill = await api('/skills/import', { path: source });
const etag = (await request('/agents/' + agent.id)).headers.get('etag');
await api('/agents/' + agent.id, { skills: [skill.slug] }, 'PATCH', { 'If-Match': etag });
// No endpoint makes a skill private yet, so the fixture sets its owner directly.
const file = join(home, '.legos/legos-rs.db');
assert(existsSync(file), file);
const db = new DatabaseSync(file);
db.exec('PRAGMA busy_timeout = 5000');
db.prepare('INSERT INTO skill_settings(slug, enabled, owner_agent) VALUES (?, 1, ?) ON CONFLICT(slug) DO UPDATE SET owner_agent = excluded.owner_agent').run(skill.slug, agent.id);
db.close();
await api('/memory', { scope: 'agent', scope_id: agent.id, title: 'Small PRs', body: 'Keep them small.' });
for (const root of ['.codex', '.agents']) folder(join(home, root, 'skills/twin-skill'), 'Twin Skill', root);
for (const root of ['.claude', '.codex']) folder(join(home, root, 'skills/two-homes'), 'Two Homes', 'Same');
await api('/node/settings', { terminal: { enabled: true } }, 'PATCH');
const device = (await api('/devices')).items.find((item) => !item.revoked_at);
await api(`/devices/${device.id}/permissions`, { terminal: true }, 'PUT');

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(10_000);
const errors = [];
page.on('pageerror', (error) => errors.push(error.message));
await page.addInitScript((value) => sessionStorage.setItem('legos.pairing', value), JSON.stringify({ origin, token, deviceId: device.id, kind: 'local' }));
const button = (name, root = page) => root.getByRole('button', { name, exact: typeof name === 'string' });
const openSettings = () => button('Settings', page.getByRole('navigation', { name: 'Primary navigation' })).click();
const openAgent = async (name) => {
  await openSettings();
  await button('General', page.getByRole('navigation', { name: 'Settings sections' })).click();
  await button('Open organization').click();
  await page.getByRole('tab', { name: /^Agent roster/ }).click();
  await button('Open ' + name).click();
};
try {
  await page.goto(state.web_url);
  await openAgent('Tabby');
  const panel = page.getByLabel('Tabby inspector', { exact: true });
  await page.getByRole('tab', { name: 'Files', exact: true }).click();

  await button(/^Private Notes/, panel).click();
  const doc = page.getByRole('region', { name: 'Private Notes', exact: true });
  const text = doc.getByRole('textbox');
  await button('Edit Private Notes', doc).click();
  await text.fill('');
  assert.equal(await text.inputValue(), '', 'an empty editor stays empty');
  await button('Cancel', doc).click();
  const save = async (body) => {
    await button('Edit Private Notes', doc).click();
    await text.fill(skillText('Private Notes', body));
    await button('Save', doc).click();
    await doc.locator('.markdown').getByText(body, { exact: true }).waitFor();
  };
  for (const body of ['Version B', 'Version A', 'Version B']) await save(body);
  const { hash } = (await api(`/agents/${agent.id}/skills`)).items.find((item) => item.slug === skill.slug);
  assert.match((await api(`/skills/${skill.slug}/versions/${hash}/files`)).files['SKILL.md'], /Version B/);
  await button('Edit Private Notes', doc).click();
  assert.match(await text.inputValue(), /Version B/, 'the editor starts from the saved version');
  await button('Cancel', doc).click();
  console.log('PASS a private skill can be cleared, and going back to an earlier version shows what is saved');

  await button('Tabby settings', panel).click();
  const popup = page.getByRole('dialog', { name: 'Tabby settings' });
  await button('Memory', popup).click();
  await button(/^Small PRs/, popup).click();
  await button('Promote to Space Memory', popup).press('Enter');
  const destination = button(/^Destination space/, popup);
  await destination.waitFor();
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label')?.startsWith('Destination space'));
  await button('Close agent settings', popup).click();
  await page.route('**/chat/access', (route) => route.fulfill({ status: 503, contentType: 'application/problem+json', body: '{"detail":"Access unavailable"}' }));
  await button('Tabby settings', panel).click();
  await popup.getByRole('alert').getByText('Access unavailable').waitFor();
  await page.unroute('**/chat/access');
  await button('Retry', popup).click();
  await button(/^Home chat access · /, popup).waitFor();
  await button('Close agent settings', popup).click();
  console.log('PASS moving a note keeps keyboard focus and a failed access read can be retried in place');

  const identity = page.getByRole('tab', { name: 'Tabby · Identity', exact: true });
  await button(/^Identity/, panel).click();
  await identity.waitFor();
  const terminal = button('Toggle terminal');
  const showTerminal = async (shown) => {
    if (await terminal.getAttribute('aria-pressed') !== String(shown)) await terminal.click();
    await page.locator(`.terminal-toggle[aria-pressed="${shown}"]`).waitFor();
  };
  await showTerminal(true);
  await identity.click();
  await button('Close Tabby · Identity').click();
  await showTerminal(true);
  await showTerminal(false);
  await page.locator('.tab-label[aria-selected="true"]').waitFor();
  assert.equal(await page.getByText('Open a conversation from the workspace tree.').count(), 0);
  console.log('PASS closing a file tab after the terminal leaves another tab selected');

  await openSettings();
  await button('Skills', page.getByRole('navigation', { name: 'Settings sections' })).click();
  await button(/^Find on this/).click();
  await button('Add Twin Skill').click();
  const from = page.getByRole('group', { name: 'Add from' });
  assert.deepEqual((await from.getByRole('button', { name: /^Codex/ }).allInnerTexts()).sort(), ['Codex · .agents', 'Codex · .codex']);
  await button('Codex · .agents', from).click();
  await page.getByText('Keep it in Codex · .agents too', { exact: true }).waitFor();
  await page.screenshot({ path: join(evidence, 'web-g13-twin-skill.png') });
  await button('Cancel', page.getByRole('group', { name: 'Add Twin Skill' })).click();
  console.log('PASS two copies in one harness are told apart without a local path');

  const row = page.locator('li').filter({ has: page.getByRole('heading', { name: 'Two Homes' }) });
  await button('Add Two Homes').click();
  await button('Claude', from).click();
  await page.getByRole('switch', { name: 'Keep Two Homes in Claude too' }).click();
  writeFileSync(join(home, '.claude/skills/two-homes/SKILL.md'), skillText('Two Homes', 'Changed'));
  await button('Move to Studio').click();
  await row.getByText(/^Not added\./).waitFor();
  assert(existsSync(join(home, '.claude/skills/two-homes/SKILL.md')), 'a refused move keeps the original');
  await button('Try again for Two Homes').click();
  await button('Codex', from).click();
  await button('Add to Studio').click();
  await row.getByText('In Studio', { exact: true }).waitFor();
  assert.equal(await row.getByText(/^Not added\./).count(), 0);
  console.log('PASS adding from another source clears an earlier refusal');

  await openAgent('Tabby');
  await page.getByRole('tab', { name: 'Files', exact: true }).click();
  await button(/^Identity/, panel).click();
  await identity.waitFor();
  await openAgent('Rhea');
  await api('/agents/' + agent.id + '/archive', undefined, 'POST');
  await button('Close Tabby · Home Chat').waitFor();
  await page.waitForFunction(() => !document.body.innerText.includes('Loading'));
  await identity.click();
  await page.getByText('This agent is no longer available.').waitFor();
  console.log('PASS a file tab says so when its agent is gone');
  assert.deepEqual(errors, []);
} catch (error) {
  await page.screenshot({ path: join(evidence, 'failure.png') });
  console.error((await page.locator('body').innerText()).slice(-1500));
  throw error;
} finally {
  await browser.close();
}
