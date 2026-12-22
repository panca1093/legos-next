#!/usr/bin/env node
// Usage: node e2e/g12-ui.mjs <RUN_ID>   (after verify-env.mjs launch; fakeengine only, no network sign-ins)
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';

const { chromium } = createRequire(new URL('../web/package.json', import.meta.url))('playwright-core');
const run = process.argv[2];
assert(run && /^[\w.-]+$/.test(run));
const state = JSON.parse(readFileSync(join(tmpdir(), 'legos-verify-' + run, 'state.json')));
const { daemon_url: origin, token, evidence_dir: evidence, agent_id: lead } = state;
assert.equal(new URL(origin).hostname, '127.0.0.1');
const api = async (path, body, method = body ? 'POST' : 'GET') => {
  const res = await fetch(origin + '/api/v1' + path, {
    method, body: body ? JSON.stringify(body) : undefined,
    headers: { authorization: 'Bearer ' + token, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID() },
  });
  const value = await res.json().catch(() => null);
  assert(res.ok, method + ' ' + path + ' ' + res.status + ' ' + value?.detail);
  return value;
};
const pass = (m) => console.log('PASS', m);

// Temporary fake HOME written by the harness (state_dir/home): never the real home.
const home = join(state.state_dir, 'home');
assert(home.startsWith(tmpdir()) || home.includes('legos-verify-'), 'fake home must be the isolated one');
const claudeJson = join(home, '.claude.json');
mkdirSync(join(home, '.claude/skills/review-helper'), { recursive: true });
writeFileSync(claudeJson, JSON.stringify({ mcpServers: { 'harness-demo': { type: 'stdio', command: '/usr/bin/true', args: [] } } }, null, 2));
writeFileSync(join(home, '.claude/skills/review-helper/SKILL.md'), '---\nname: Review Helper\ndescription: Fixture skill\n---\nReview.\n');
const sha = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');
const before = sha(claudeJson);

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(10000);
const button = (name, root = page) => root.getByRole('button', { name, exact: typeof name === 'string' });
const shot = async (key) => {
  for (const theme of ['light', 'dark']) {
    await page.evaluate((t) => { localStorage.setItem('legos.theme', t); document.documentElement.classList.toggle('dark', t === 'dark'); }, theme);
    await page.screenshot({ path: join(evidence, 'web-' + key + '-' + theme + '.png'), animations: 'disabled' });
  }
};
const servers = async () => (await api('/mcp-servers')).items;
const context7 = async () => (await servers()).find((s) => s.catalog_id === 'context7');
const allowed = (s) => Object.entries(s.scope?.agents ?? {}).filter(([, v]) => v === 'include').map(([a]) => a);

try {
  await page.addInitScript((v) => sessionStorage.setItem('legos.pairing', v), JSON.stringify({ origin, token, deviceId: 'verify', kind: 'remote' }));
  await page.goto(state.web_url);

  const rail = page.getByRole('navigation', { name: 'Primary navigation' });
  const settings = button('Settings', rail);
  const sections = page.getByRole('navigation', { name: 'Settings sections' });
  const back = button('Back from settings');
  const composer = page.getByRole('textbox', { name: 'Message', exact: true });
  await composer.click();
  await page.keyboard.insertText('Unsent settings draft');
  if (process.argv.includes('--home-intro')) {
    const connect = button('Connect an app');
    await connect.click();
    const dialog = page.getByRole('dialog', { name: 'Add apps' });
    await button('Close', dialog).click();
    await dialog.waitFor({ state: 'detached' });
    assert(await connect.evaluate((el) => document.activeElement === el));
    assert.equal(await composer.textContent(), 'Unsent settings draft');
    pass('G13 Home opens Add apps and close restores focus and draft');
  }
  const filter = page.getByRole('searchbox', { name: 'Filter workspace' });
  await filter.fill('Rhea');
  const toggle = button('Toggle inspector');
  if (await toggle.getAttribute('aria-expanded') === 'false') await toggle.click();
  const tools = page.getByRole('tablist', { name: 'Agent inspector' }).getByRole('tab', { name: 'Tools' });
  await tools.click();
  for (const [entry, section] of [['MCP settings', 'Apps & MCP'], ['Skills settings', 'Skills']]) {
    const caller = button(entry);
    await caller.click();
    assert.equal(await button(section, sections).getAttribute('aria-current'), 'page');
    await back.click();
    assert(await caller.evaluate((el) => document.activeElement === el));
    assert.equal(await tools.getAttribute('aria-selected'), 'true');
    assert.equal(await filter.inputValue(), 'Rhea');
    assert.equal(await composer.textContent(), 'Unsent settings draft');
  }
  pass('G13 inspector destinations preserve the selected tab, focus, filter and draft');
  await settings.click();
  assert.equal(await sections.count(), 1, 'Settings provides persistent section navigation');
  for (const label of ['General', 'Apps & MCP', 'Skills']) {
    await button(label, sections).click();
    assert.equal(await button(label, sections).getAttribute('aria-current'), 'page');
  }
  await button('Back from settings').click();
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Settings');
  pass('G13 rail navigation and return focus');

  // CP-8/CP-11: Settings > Apps & MCP
  await button('Account menu').click();
  await button('Settings, MCP & skills').click();
  await button('Apps & MCP', sections).click();
  const found = page.getByRole('region', { name: 'Found in your harnesses' });
  await found.getByRole('heading', { name: /harness-demo/ }).waitFor();
  await found.getByText(home, { exact: false }).first().waitFor();
  pass('CP-4/8 Found in your harnesses lists the fake-HOME server');
  await button('Skills', sections).click();
  await page.getByRole('region', { name: 'Found in your harnesses' }).getByRole('heading', { name: /Review Helper/ }).waitFor();
  pass('CP-4/8 Found in your harnesses lists the fake-HOME skill');
  await button('Apps & MCP', sections).click();

  await button('Add apps').click();
  const catalog = page.getByRole('dialog', { name: 'Add apps' });
  await catalog.getByRole('searchbox', { name: 'Search apps' }).or(catalog.getByLabel('Search apps')).first().waitFor();
  for (const chip of ['All', 'Composio', 'Custom']) await button(chip, catalog).waitFor();
  await button('Add by URL', catalog).click();
  await catalog.getByLabel('Server URL').waitFor();
  await shot('20-catalog-settings');
  await button('Add by URL', catalog).click();
  await catalog.getByLabel('Search apps').fill('Context7');
  await catalog.getByText('Context7', { exact: true }).waitFor();
  await button('Add', catalog).click();
  await button('Skip for now', catalog).click();
  await catalog.waitFor({ state: 'detached' });
  const server = await context7();
  assert(server, 'Context7 server created');
  assert.deepEqual(allowed(server), []);
  pass('CP-11 Settings add creates a server allowed to no agent');
  assert.equal(sha(claudeJson), before);
  pass('CP-4 harness file byte-identical after discovery and add');

  // Agent drawer Tools: same catalog, allow this agent only
  await page.reload();
  await button('Account menu').click();
  await button('Settings, MCP & skills').click();
  await button('Org chart & A2A').click();
  await page.getByRole('tab', { name: /^Agent roster/ }).click();
  await button('Open Rhea').click();
  const panel = page.getByLabel('Rhea inspector', { exact: true });
  await panel.waitFor();
  await page.getByRole('tab', { name: 'Tools', exact: true }).click();
  await button('Add apps', panel).click();
  const drawer = page.getByRole('dialog', { name: 'Add apps to Rhea' });
  await drawer.getByLabel('Search apps').fill('Context7');
  await shot('23-drawer-connectors');
  await button('Allow', drawer).click();
  await drawer.getByText('Allow Rhea to use Context7').waitFor();
  await shot('22-allow-agent');
  await button('Allow Rhea', drawer).click();
  await drawer.waitFor({ state: 'detached' });
  const after = await context7();
  assert.equal((await servers()).filter((s) => s.catalog_id === 'context7').length, 1, 'no duplicate server');
  assert.deepEqual(allowed(after), [lead]);
  pass('CP-11 drawer add allows only Rhea; state chips shared with Settings');
  const caps = await api('/agents/' + lead + '/capabilities');
  assert(JSON.stringify(caps).includes('Context7') || JSON.stringify(caps).toLowerCase().includes('context7'));
  await panel.getByText(/context7/i).first().waitFor();
  await shot('tools-capabilities');
  pass('CP-8 capabilities list shows the allowed item');
  console.log('G12 e2e OK; screenshots in ' + evidence);
} finally {
  await browser.close();
}
