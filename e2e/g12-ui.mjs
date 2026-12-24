#!/usr/bin/env node
// Usage: node e2e/g12-ui.mjs <RUN_ID>   (after verify-env.mjs launch; fakeengine only, no network sign-ins)
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { createHash } from 'node:crypto';
import { appendFileSync, chmodSync, existsSync, mkdirSync, realpathSync, renameSync, statSync, readFileSync, writeFileSync } from 'node:fs';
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
assert.match(realpathSync(home), /\/legos-verify-[\w.-]+\/home$/);
const skillsDir = join(home, '.claude/skills');
const skillPath = join(skillsDir, 'review-helper/SKILL.md');
const codex = join(home, '.codex/config.toml');
mkdirSync(join(home, '.codex'), { recursive: true });
appendFileSync(codex, "\n[mcp_servers.harness-demo]\ncommand = '/usr/bin/true'\n\n[mcp_servers.codex-only]\ncommand = '/usr/bin/true'\n");
const claudeJson = join(home, '.claude.json');
mkdirSync(join(home, '.claude/skills/review-helper'), { recursive: true });
writeFileSync(claudeJson, JSON.stringify({ claudeAiMcpServers: { 'Fixture connector': { url: 'http://127.0.0.1:9/mcp' } }, mcpServers: { 'harness-demo': { type: 'stdio', command: '/usr/bin/true', args: [] } } }, null, 2));
// OpenCode reads two files, so one app has two sources in one harness, and neither can be moved.
const opencode = join(home, '.config/opencode');
mkdirSync(opencode, { recursive: true });
for (const file of ['opencode.json', 'opencode.jsonc']) {
  writeFileSync(join(opencode, file), JSON.stringify({ mcp: { 'twin-demo': { type: 'local', command: ['/usr/bin/true'] } } }));
}
writeFileSync(skillPath, '---\nname: Review Helper\ndescription: Fixture skill\n---\nReview.\n');
const sha = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');
const before = sha(claudeJson);
const beforeCodex = sha(codex);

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
const noPaths = async (locator) => {
  const text = await locator.innerText();
  for (const path of [state.state_dir, realpathSync(state.state_dir), '/usr/bin', '~/', '.claude.json', 'config.toml', 'SKILL.md file at']) {
    assert(!text.includes(path), 'no local path on the list: ' + path);
  }
};
const keep = name => page.getByRole('switch', { name: new RegExp('^Keep ' + name + ' in ') });
const context7 = async () => (await servers()).find((s) => s.catalog_id === 'context7');
const allowed = (s) => Object.entries(s.scope?.agents ?? {}).filter(([, v]) => v === 'include').map(([a]) => a);

try {
  await page.addInitScript((v) => sessionStorage.setItem('legos.pairing', v), JSON.stringify({ origin, token, deviceId: 'verify', kind: 'remote' }));
  let stream;
  await page.routeWebSocket('**/api/v1/stream?*', socket => {
    socket.connectToServer();
    stream = socket;
  });
  await page.goto(state.web_url);

  const rail = page.getByRole('navigation', { name: 'Primary navigation' });
  const settings = button('Settings', rail);
  const colour = (locator) => locator.evaluate((el) => getComputedStyle(el).backgroundColor);
  assert.equal(await colour(rail), await colour(page.locator('.workbench-header')), 'the rail has the header background');
  const sections = page.getByRole('navigation', { name: 'Settings sections' });
  const back = button('Back from settings');
  const place = async (locator) => { const { x, y, height } = await locator.boundingBox(); return [x, y + height / 2].map(Math.round); };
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
  const prediction = (kind) => page.waitForResponse((r) => r.url().endsWith('/agents/' + lead + '/capabilities?chat_kind=' + kind));
  const homePrediction = prediction('home');
  await tools.click();
  assert.equal((await (await homePrediction).json()).chat_kind, 'home');
  const found = page.getByRole('region', { name: 'On this computer', exact: true });
  const filters = found.getByRole('group', { name: 'Filter by source' });
  const discovery = '**/api/v1/harness/found';
  const refreshScan = button('Scan again', found);
  const nextScan = () => page.waitForResponse(discovery);
  let scans = 0;
  page.on('request', request => {
    if (request.url().endsWith('/harness/found')) scans++;
  });

  async function retryScan() {
    const response = nextScan();
    await button('Retry scan', found).click();
    const data = await (await response).json();
    await found.getByText(/Scanning harnesses/).waitFor({ state: 'hidden' });
    await button('Retry scan', found).waitFor({ state: 'detached' });
    return data;
  }

  async function checkDiscoveryRefresh() {
    await found.getByText(/Could not scan harnesses/).waitFor();
    assert.equal(await found.getByText(/Nothing found/).count(), 0);
    await retryScan();
    await found.getByRole('heading', { name: 'harness-demo' }).waitFor();
    pass('G13 scan failure and retry');
    const codexFilter = button('Codex', filters);
    await codexFilter.click();
    assert.equal(await refreshScan.count(), 1, 'discovery has a manual refresh action');
    await page.route(discovery, route => route.abort('failed'), { times: 1 });
    await refreshScan.click();
    await found.getByText(/Last successful scan/).waitFor();
    await found.getByRole('heading', { name: 'harness-demo' }).waitFor();
    await retryScan();
    assert.equal(await codexFilter.getAttribute('aria-pressed'), 'true');
    pass('G13 refresh failure retains previous discovery and retry recovers');

    const original = readFileSync(codex);
    try {
      writeFileSync(codex, '[incomplete');
      const result = nextScan();
      await refreshScan.click();
      const partial = await (await result).json();
      assert.equal(partial.observation.status, 'partial');
      assert(partial.items.some(item => item.sources.some(source => source.harness === 'claude')));
      assert(!partial.items.some(item => item.sources.some(source => source.harness === 'codex')));
      await button('Retry scan', found).waitFor();
      assert.equal(await codexFilter.getAttribute('aria-pressed'), 'true');
      assert.equal(await found.getByText(/Nothing found/).count(), 0);
      assert(await button('Add harness-demo', found).isDisabled());
      assert.equal(readFileSync(codex, 'utf8'), '[incomplete');
      await shot('g13-partial-discovery');
    } finally {
      writeFileSync(codex, original);
    }
    const full = await retryScan();
    assert.equal(full.observation.status, 'complete');
    await button('Add harness-demo', found).click();
    await button('Add to Studio', found).waitFor();
    await page.route(discovery, route => route.fulfill({ json: {
      items: [], observation: { status: 'unavailable', observed_at: new Date().toISOString() },
    } }), { times: 1 });
    await refreshScan.click();
    await button('Retry scan', found).waitFor();
    assert.equal(await found.locator('time').getAttribute('datetime'), full.observation.observed_at);
    assert(await button('Add to Studio', found).isDisabled());
    await button('Cancel', found).click();
    await found.getByRole('heading', { name: 'harness-demo' }).waitFor();
    await retryScan();
    await button('All', filters).click();
    pass('G13 partial and unavailable scans retain context without treating unreadable sources as missing');

    const idle = scans;
    await page.waitForResponse('**/api/v1/gateway');
    await page.waitForResponse('**/api/v1/gateway');
    assert.equal(scans, idle, 'gateway health polling does not rescan discovery');

    const delayed = Promise.withResolvers();
    let held = false;
    const overlap = async route => {
      if (held) return route.fulfill({ json: { items: [] } });
      held = true;
      await delayed.promise;
      await route.continue();
    };
    await page.route(discovery, overlap);
    const pending = page.waitForRequest(discovery);
    await refreshScan.click();
    const first = await pending;
    await refreshScan.click();
    await found.getByText(/Nothing found/).waitFor();
    const complete = page.waitForEvent('requestfinished', request => request === first);
    delayed.resolve();
    await complete;
    await page.unroute(discovery, overlap);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    assert.equal(await found.getByText(/Nothing found/).count(), 1, 'late scan cannot replace newer empty results');

    const reconnected = nextScan();
    await stream.close();
    await reconnected;
    await found.getByRole('heading', { name: 'harness-demo' }).waitFor();
    pass('G13 newest scan wins, reconnect refreshes and idle discovery stays quiet');
  }

  await page.route(discovery, route => route.abort('failed'), { times: 1 });
  for (const [entry, section] of [['MCP settings', 'Apps & MCP'], ['Skills settings', 'Skills']]) {
    const caller = button(entry);
    await caller.click();
    assert.equal(await button(section, sections).getAttribute('aria-current'), 'page');
    if (section === 'Apps & MCP') {
      await checkDiscoveryRefresh();
    }
    await back.click();
    assert(await caller.evaluate((el) => document.activeElement === el));
    assert.equal(await tools.getAttribute('aria-selected'), 'true');
    assert.equal(await filter.inputValue(), 'Rhea');
    assert.equal(await composer.textContent(), 'Unsent settings draft');
  }
  pass('G13 inspector destinations preserve the selected tab, focus, filter and draft');
  const usage = '**/api/v1/workspace/settings';
  const withoutSpend = async route => {
    const response = await route.fetch();
    const data = await response.json();
    delete data.spend;
    await route.fulfill({ response, json: data });
  };
  await page.route(usage, withoutSpend);
  const studioTitle = await place(page.locator('.sidebar-cluster').getByText('Legos Studio', { exact: true }));
  await settings.click();
  assert.deepEqual(await place(page.getByRole('heading', { name: 'Settings', exact: true })), studioTitle, 'Settings sits where Legos Studio and Activity do');
  assert.equal(await sections.count(), 1, 'Settings provides persistent section navigation');
  for (const label of ['General', 'Apps & MCP', 'Skills']) {
    await button(label, sections).click();
    assert.equal(await button(label, sections).getAttribute('aria-current'), 'page');
    if (label === 'General') {
      for (const text of ['Spend unknown', 'Usage unknown, on engines that report no cost', 'Reset date unknown']) {
        await page.getByText(text, { exact: true }).waitFor();
      }
      await page.unroute(usage, withoutSpend);
      pass('G13 missing usage and reset information stays unknown');
    }
  }
  await button('Back from settings').click();
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Settings');
  pass('G13 rail navigation and return focus');

  // CP-8/CP-11: Settings > Apps & MCP
  await button('Account menu').click();
  await button('Settings, MCP & skills').click();
  await button('Apps & MCP', sections).click();
  const apps = page.getByRole('navigation', { name: 'Apps & MCP sections' });
  await found.getByRole('heading', { name: 'harness-demo' }).waitFor();
  await noPaths(found);
  assert.equal(await button(/Fixture connector/, found).count(), 0, 'read-only items start folded');
  const readOnly = button(/read-only/, found);
  assert.equal(await readOnly.getAttribute('aria-expanded'), 'false');
  await readOnly.click();
  await found.getByRole('heading', { name: 'Fixture connector' }).waitFor();
  await found.getByText('Account connector signed in through the harness').waitFor();
  await found.getByRole('img', { name: 'Read-only' }).first().waitFor();
  assert.equal(await button(/^(Add|Move) Fixture connector/, found).count(), 0);
  await noPaths(found);
  await shot('g13-discovery');
  await readOnly.click();

  const addTwin = button('Add twin-demo', found);
  await addTwin.click();
  const twin = found.getByRole('group', { name: 'Add from' });
  for (const file of ['opencode.json', 'opencode.jsonc']) await button('OpenCode · ' + file, twin).waitFor();
  assert(await keep('twin-demo').isChecked());
  assert(await keep('twin-demo').isDisabled());
  await found.getByText('Move is not available for this harness').waitFor();
  await noPaths(found);
  await page.keyboard.press('Escape');
  await twin.waitFor({ state: 'hidden' });
  await page.waitForFunction(() => document.activeElement?.textContent?.includes('twin-demo'));
  assert.equal(await button('Apps & MCP', sections).getAttribute('aria-current'), 'page', 'Escape closes only the panel');
  pass('G13 lists hide paths, fold read-only items, name same-harness sources by file and keep Escape in the panel');

  const addDemo = button('Add harness-demo', found);
  await addDemo.click();
  await keep('harness-demo').click();
  assert.equal(await keep('harness-demo').isChecked(), false);
  await button('Move to Studio', found).waitFor();
  await found.getByText(/Removed from .* once Studio has checked its copy/).waitFor();
  await button('Cancel', found).click();
  await page.waitForFunction(() => document.activeElement?.textContent === 'Add harness-demo');
  await addDemo.click();
  const from = found.getByRole('group', { name: 'Add from' });
  assert.equal(await from.getByRole('button').count(), 2);
  await button('Codex', from).click();
  await found.getByText('Keep it in Codex too').waitFor();
  await button('Claude', from).click();
  await found.getByText('Keep it in Claude too').waitFor();
  assert(await keep('harness-demo').isChecked());
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await shot('g13-copy-narrow');
  await page.setViewportSize({ width: 1440, height: 900 });
  const afterCopy = nextScan();
  await button('Add to Studio', found).click();
  await afterCopy;
  await found.getByText(/Copied harness-demo/).waitFor();
  await found.getByText('In Studio', { exact: true }).waitFor();
  const copies = (await servers()).filter((s) => s.name === 'harness-demo');
  assert.equal(copies.length, 1);
  assert.deepEqual(copies[0].scope.harnesses, ['claude']);
  assert.equal(sha(claudeJson), before);
  assert.equal(sha(codex), beforeCodex);
  pass('G13 inherited access, duplicate chooser, cancel and scoped Copy preserve both files');
  await button('In Studio', apps).click();
  await noPaths(page.getByRole('list', { name: 'Studio managed connections' }));
  await button(/^Review harness-demo,/).click();
  await page.getByText(/Claude original detected/).waitFor();
  await button('Agent access').click();
  const agentDialog = page.getByRole('dialog', { name: 'Rhea settings' });
  const viewAgent = button('View Rhea’s tools');
  const demo = agentDialog.getByRole('region', { name: 'harness-demo', exact: true });
  const manageDemo = button('Manage harness-demo in Studio', demo);
  const studioGrant = page.getByLabel('Studio grant for Rhea', { exact: true });
  const grantOf = (root, name) => root.getByRole('button', { name: new RegExp('^Studio grant for ' + name + ' · ') });
  const pick = async (root, name, option) => {
    await grantOf(root, name).click();
    await root.getByRole('menuitemradio', { name: new RegExp('^' + option) }).click();
  };
  const granted = (root, name, option) => root.getByRole('button', { name: `Studio grant for ${name} · ${option}`, exact: true }).waitFor();
  const focused = async locator => locator.evaluate(el => document.activeElement === el);
  await viewAgent.click();
  await manageDemo.waitFor();
  assert(await focused(manageDemo));
  const possible = 'Possible Codex source · same name, not verified as the original';
  await demo.getByText(possible).waitFor();
  assert.equal(await demo.getByText(/original detected/).count(), 0);
  await pick(demo, 'harness-demo', 'Allowed');
  await granted(demo, 'harness-demo', 'Allowed');
  await demo.getByText('All tools', { exact: true }).waitFor();
  await manageDemo.click();
  await agentDialog.waitFor({ state: 'hidden' });
  assert(await focused(viewAgent));
  assert.equal(await studioGrant.inputValue(), 'include');
  await page.getByLabel('Tools for Rhea').selectOption('none');
  await page.getByText('No tools via Studio', { exact: true }).waitFor();
  await viewAgent.click();
  await demo.getByText('No tools', { exact: true }).waitFor();
  await pick(demo, 'harness-demo', 'Blocked');
  await granted(demo, 'harness-demo', 'Blocked');
  await demo.getByText('Not in Studio', { exact: true }).waitFor();
  await demo.getByText(possible).waitFor();
  await shot('g13-agent-exclusion');
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await agentDialog.evaluate(el => el.scrollWidth <= el.clientWidth && el.getBoundingClientRect().width <= innerWidth));
  await shot('g13-agent-narrow');
  await page.setViewportSize({ width: 1440, height: 900 });
  await button('Close agent settings', agentDialog).click();
  assert.equal(await studioGrant.inputValue(), 'exclude');
  const report = '**/api/v1/agents/' + lead + '/capabilities?*';
  const rewrite = change => async route => {
    const response = await route.fetch();
    const data = await response.json();
    change(data);
    await route.fulfill({ response, json: data });
  };
  await page.route(report, rewrite(data => {
    data.native_observation.status = 'unavailable';
    data.items = data.items.filter(item => item.origin !== 'native');
  }), { times: 1 });
  await viewAgent.click();
  await demo.getByText('Native access unknown').waitFor();
  await button('Retry apps and skills', agentDialog).click();
  await demo.getByText(possible).waitFor();

  const scan = await api('/harness/found');
  const source = scan.items.find(item => item.name === 'codex-only').sources.find(item => item.harness === 'codex');
  await api('/harness/found/copy', { source_id: source.source_id });
  const studioOnly = await api('/mcp-servers', { name: 'studio-only', transport: 'http', endpoint: 'http://127.0.0.1:9/studio-only' });
  const card = name => agentDialog.getByRole('region', { name, exact: true });
  const verified = card('codex-only').getByText('Codex original detected · access may be broader');
  await verified.waitFor();
  await card('studio-only').getByText(/Next session/).waitFor();
  assert.equal(await card('studio-only').getByText(/native source found|Native access unknown/).count(), 0);
  await pick(card('codex-only'), 'codex-only', 'Blocked');
  await card('codex-only').getByText('Not in Studio', { exact: true }).waitFor();
  await verified.waitFor();
  pass('G13 revoked grant keeps verified native evidence; same name stays possible; completed empty scan says none');

  await api('/mcp-servers/' + studioOnly.id + '/sync/codex', { enabled: true }, 'PUT');
  await card('studio-only').getByText(/Codex shared proxy · Installation synced/).waitFor();
  const synced = readFileSync(codex, 'utf8');
  assert(synced.includes('mcp-proxy'));
  writeFileSync(codex, synced.replaceAll('mcp-proxy', 'edited-proxy'));
  await pick(card('studio-only'), 'studio-only', 'Blocked');
  await card('studio-only').getByText(/Installation drift · The managed entry changed outside Studio/).waitFor();
  await card('studio-only').getByText('Not in Studio', { exact: true }).waitFor();
  pass('G13 shared drift is reported independently of the agent grant');

  await button('Close agent settings', agentDialog).click();
  await page.route(report, rewrite(data => {
    delete data.native_observation;
    data.items = data.items.filter(item => item.origin !== 'native');
    for (const item of data.items) { delete item.source_observation; delete item.installation; delete item.tool_policy; }
  }));
  await viewAgent.click();
  await card('codex-only').getByText('Native access unknown').waitFor();
  assert.equal(await agentDialog.getByText(/original detected|native source found/).count(), 0);
  await page.unroute(report);
  await button('Close agent settings', agentDialog).click();
  pass('G13 older daemon payload reads as unknown native access');

  const release = Promise.withResolvers();
  let held;
  await page.route(report, async route => {
    if (held) return route.fallback();
    held = route.request();
    const response = await route.fetch();
    const data = await response.json();
    for (const item of data.items) if (item.name === 'codex-only') item.tool_policy = [];
    await release.promise;
    await route.fulfill({ response, json: data });
  });
  const stale = page.waitForRequest(report);
  await viewAgent.click();
  await stale;
  const newer = page.waitForResponse(response => response.url().includes(lead + '/capabilities') && response.request() !== held);
  await api('/mcp-servers', { name: 'refresh-probe', transport: 'http', endpoint: 'http://127.0.0.1:9/probe' });
  await newer;
  await verified.waitFor();
  const finished = page.waitForEvent('requestfinished', request => request === held);
  release.resolve();
  await finished;
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await card('codex-only').getByText('No tools', { exact: true }).count(), 0, 'late report cannot replace a newer one');
  await page.unroute(report);
  pass('G13 late report from a superseded load is discarded');
  await pick(demo, 'harness-demo', 'Default');
  await granted(demo, 'harness-demo', 'Default');
  await page.keyboard.press('Escape');
  await agentDialog.waitFor({ state: 'hidden' });
  assert.equal(await studioGrant.inputValue(), 'default');
  pass('G13 Studio → Rhea restores focus, matches grants and keeps independent native evidence after exclusion');
  await page.setViewportSize({ width: 390, height: 844 });
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await shot('g13-scope-narrow');
  await page.setViewportSize({ width: 1440, height: 900 });
  await button('Back to Apps & MCP').click();
  await button('Skills', sections).click();
  const skillsRegion = page.getByRole('region', { name: 'Skills', exact: true });
  await skillsRegion.getByText('Teach your agents something').waitFor();
  assert.equal(await button('Add skill', skillsRegion).count(), 0);
  for (const way of [/^Find on this computer/, /^Import a folder/, /^Write one/]) await button(way, skillsRegion).waitFor();
  await shot('g13-skills-empty');
  await button(/^Write one/, skillsRegion).click();
  await button('Back to skills').click();
  await page.waitForFunction(() => document.activeElement?.textContent?.startsWith('Write one'));
  const skillEntry = nextScan();
  await button(/^Find on this computer/, skillsRegion).click();
  await skillEntry;
  await button('Add Review Helper', found).waitFor();
  await noPaths(found);
  const skillRefresh = nextScan();
  await refreshScan.click();
  await skillRefresh;
  await button('Add Review Helper', found).waitFor();
  pass('G13 Skills scans on entry and on demand');
  const openMove = async (name) => {
    await button(name, found).click();
    if (await keep('Review Helper').isChecked()) await keep('Review Helper').click();
  };
  const confirmMove = async () => {
    const response = page.waitForResponse((r) => r.url().endsWith('/harness/found/move') && r.request().method() === 'POST');
    await button('Move to Studio', found).click();
    return response;
  };
  await openMove('Add Review Helper');
  appendFileSync(skillPath, 'Changed after review.\n');
  assert.equal((await confirmMove()).status(), 409);
  await found.getByText(/Not added\./).waitFor();
  assert(existsSync(skillPath));
  await openMove('Try again for Review Helper');
  const mode = statSync(skillsDir).mode & 0o777;
  let partial;
  try {
    chmodSync(skillsDir, 0o555);
    partial = await (await confirmMove()).json();
    assert.equal(partial.status, 'partial');
    assert(existsSync(skillPath));
  } finally {
    chmodSync(skillsDir, mode);
  }
  await found.getByText('Added to Studio, but still in Claude.').waitFor();
  await noPaths(found);
  await shot('g13-partial');
  await button('Apps & MCP', sections).click();
  await button('Skills', sections).click();
  await openMove('Try again for Review Helper');
  const moved = await (await confirmMove()).json();
  assert.equal(moved.status, 'moved');
  assert.deepEqual(moved.destination, partial.destination);
  assert(!existsSync(skillPath));
  await found.getByText(/Moved Review Helper/).waitFor();
  pass('G13 stale confirmation rejected, partial Move recovers to same destination');
  await button('Apps & MCP', sections).click();
  assert.equal(await button('In Studio', apps).getAttribute('aria-current'), 'page');
  await button('Add app', apps).click();
  await button('Add apps').click();
  const catalog = page.getByRole('dialog', { name: 'Add apps' });
  await catalog.getByRole('searchbox', { name: 'Search apps' }).or(catalog.getByLabel('Search apps')).first().waitFor();
  for (const chip of ['All', 'Composio', 'Custom']) await button(chip, catalog).waitFor();
  await button('Add by URL', catalog).click();
  await catalog.getByLabel('Server URL').waitFor();
  await shot('20-catalog-settings');
  const fixture = { id: 'expiry-fixture', name: '127.0.0.1:9', transport: 'http', sign_in: 'needs_sign_in' };
  const serverRoute = '**/api/v1/mcp-servers';
  const fixtureRoute = serverRoute + '/' + fixture.id;
  const createFixture = route => route.request().method() === 'POST'
    ? route.fulfill({ status: 201, json: fixture }) : route.fallback();
  await page.route(serverRoute, createFixture);
  await page.route(fixtureRoute, route => route.fulfill({ json: fixture }));
  await page.route(fixtureRoute + '/sign-in', route => route.fulfill({ json: {
    authorization_url: 'about:blank', expires_at: new Date(1).toISOString(),
  } }));
  await catalog.getByLabel('Server URL').fill('http://127.0.0.1:9/mcp');
  await button('Continue', catalog).click();
  await button('Sign in with ' + fixture.name, catalog).click();
  const callback = catalog.getByLabel('Callback address');
  await callback.fill('http://127.0.0.1/fixture');
  await catalog.getByText('Sign-in expired. Start sign-in again.').waitFor();
  assert.equal(await callback.count(), 0);
  await button('Sign in again', catalog).click();
  assert.equal(await callback.inputValue(), '');
  await button('Back to apps', catalog).click();
  await page.unroute(fixtureRoute + '/sign-in');
  await page.unroute(fixtureRoute);
  await page.unroute(serverRoute, createFixture);
  pass('G13 simulated sign-in expiry clears the callback before retry');
  await button('Add by URL', catalog).click();
  await catalog.getByLabel('Search apps').fill('Context7');
  await catalog.getByText('Context7', { exact: true }).waitFor();
  await button('Add', catalog).click();
  await catalog.getByText(/No agents are granted access by default/).waitFor();
  await button('Skip for now', catalog).click();
  await catalog.waitFor({ state: 'detached' });
  const server = await context7();
  assert(server, 'Context7 server created');
  assert.deepEqual(allowed(server), []);
  assert.deepEqual(server.scope.harnesses, []);
  pass('CP-11 Settings add creates a server allowed to no agent');
  assert.equal(sha(claudeJson), before);
  pass('CP-4 harness file byte-identical after discovery and add');

  await button('Add MCP server').click();
  await page.getByText(/Initial Studio scope: all harnesses/).waitFor();
  await page.getByLabel('Server name').fill('Probe fixture');
  await page.getByLabel('Endpoint URL').fill('http://127.0.0.1:9/mcp');
  await button('Connect server').click();
  const detail = page.getByRole('region', { name: 'Connection', exact: true });
  await detail.getByText('Untested').waitFor();
  const manual = (await servers()).find((s) => s.name === 'Probe fixture');
  assert.equal(manual.scope.harnesses, 'all');
  let mutations = 0;
  page.on('request', (request) => {
    if (request.url().endsWith('/mcp-servers/' + manual.id) && request.method() !== 'GET') mutations++;
  });
  for (const name of ['Pause', 'Remove connection']) {
    await button(name, detail).click();
    await detail.getByText(/Agents in scope/).waitFor();
    await button('Cancel', detail).click();
  }
  assert.equal(mutations, 0);
  await button('Test connection', detail).click();
  await detail.getByText('Test failed', { exact: true }).waitFor();
  await shot('g13-probe-failed');

  const managedRoute = serverRoute + '/' + manual.id;
  let managedSignIn = 'sign_in_again';
  let started = 0;
  const managedList = async route => {
    const response = await route.fetch();
    const data = await response.json();
    const item = data.items.find(s => s.id === manual.id);
    if (item) item.sign_in = managedSignIn;
    await route.fulfill({ response, json: data });
  };
  await page.route(serverRoute, managedList);
  await page.route(managedRoute, route => route.fulfill({ json: { ...manual, sign_in: managedSignIn } }));
  await page.route(managedRoute + '/sign-in', route => {
    assert.equal(route.request().method(), 'POST');
    managedSignIn = 'waiting';
    const expires = ++started === 1 ? 1 : Date.now() + 60_000;
    return route.fulfill({ json: { authorization_url: 'about:blank', expires_at: new Date(expires).toISOString() } });
  });
  const redirect = 'http://127.0.0.1/oauth/callback?state=fixture&code=fixture';
  await page.route(managedRoute + '/sign-in/finish', route => {
    assert.equal(route.request().method(), 'POST');
    assert.deepEqual(route.request().postDataJSON(), { callback_url: redirect });
    if (started === 2) {
      managedSignIn = 'sign_in_again';
      return route.fulfill({ status: 400, json: { detail: 'The sign-in was declined' } });
    }
    managedSignIn = 'signed_in';
    return route.fulfill({ json: { ...manual, sign_in: managedSignIn } });
  });

  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await button('Sign in again', detail).click();
  const managedCallback = detail.getByLabel('Callback address');
  assert.equal(await managedCallback.getAttribute('type'), 'password');
  assert.equal(await page.getByText('error sending request for url', { exact: false }).count(), 0);
  await managedCallback.fill(redirect);
  await detail.getByRole('alert').filter({ hasText: 'Sign-in expired. Start sign-in again.' }).waitFor();
  assert.equal(await managedCallback.count(), 0);
  await button('Sign in again', detail).click();
  assert.equal(await managedCallback.inputValue(), '');
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await detail.getByText('Waiting for sign-in', { exact: true }).waitFor();
  await shot('g13-managed-sign-in');
  await managedCallback.fill(' ' + redirect + ' ');
  await button('Finish sign-in', detail).click();
  await detail.getByText('The sign-in was declined', { exact: false }).waitFor();
  assert.equal(await managedCallback.inputValue(), '');
  assert(await button('Sign in again', detail).isEnabled(), 'allow a new attempt after the callback was consumed');
  await button('Sign in again', detail).click();
  await managedCallback.fill(redirect);
  await button('Finish sign-in', detail).click();
  await detail.getByText('Signed in', { exact: true }).waitFor();
  assert.equal(await managedCallback.count(), 0);

  await page.unroute(managedRoute + '/sign-in/finish');
  await page.unroute(managedRoute + '/sign-in');
  await page.unroute(managedRoute);
  await page.unroute(serverRoute, managedList);
  pass('G13 managed OAuth expiry clears the callback and remote retry completes sign-in');
  await button('Pause', detail).click();
  await button('Confirm change', detail).click();
  await button('Resume', detail).waitFor();
  assert(await button('Test connection', detail).isDisabled());

  const path = '/mcp-servers/' + manual.id;
  async function concurrentUpdate(changes, refresh = true) {
    const url = origin + '/api/v1' + path;
    const headers = { authorization: 'Bearer ' + token };
    const etag = (await fetch(url, { headers })).headers.get('etag');
    assert(etag);
    const response = await fetch(url, {
      method: 'PATCH', body: JSON.stringify(changes),
      headers: { ...headers, 'Content-Type': 'application/json', 'If-Match': etag },
    });
    assert(response.ok);
    if (!refresh) return;
    const refreshed = page.waitForResponse(r => r.url().endsWith('/mcp-servers') && r.request().method() === 'GET');
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await (await refreshed).finished();
    if (changes.name) await page.getByRole('heading', { name: changes.name, exact: true }).waitFor();
  }

  const beforeConflict = mutations;
  for (const action of ['Resume', 'Pause']) {
    const enabled = action === 'Resume';
    await button(action, detail).click();
    await concurrentUpdate({ name: 'Remote ' + action, enabled });
    await detail.getByRole('heading', { name: action + ' connection' }).waitFor();
    await button('Confirm change', detail).click();
    await page.getByRole('alert').filter({ hasText: /saved enabled changed/ }).waitFor();
    assert.equal((await api(path)).enabled, enabled);
    assert.equal(mutations, beforeConflict);
    await button('Cancel', detail).click();
    await button('Remove connection', detail).click();
    await detail.getByRole('heading', { name: 'Remove connection' }).waitFor();
    assert.equal(await page.getByRole('alert').filter({ hasText: /saved enabled changed/ }).count(), 0,
      'canceling a stale connection review clears its alert before opening removal');
    await button('Cancel', detail).click();
    assert.equal(mutations, beforeConflict, 'canceling either review sends no mutation');
  }
  pass('G13 stale Resume and Pause confirmations never reverse another device’s change');

  await button('Edit connection', detail).click();
  await detail.getByLabel('Name', { exact: true }).fill('Label only');
  const remoteEndpoint = 'http://127.0.0.1:9/second';
  await concurrentUpdate({ endpoint: remoteEndpoint, authorization: 'synthetic-fixture' });
  await button('Review changes', detail).click();
  assert.equal(await detail.getByText(/Changing the endpoint/).count(), 0);
  const rename = page.waitForRequest(r => r.url().endsWith(path) && r.method() === 'PATCH');
  await button('Save changes', detail).click();
  assert.deepEqual((await rename).postDataJSON(), { name: 'Label only' });
  await page.getByRole('heading', { name: 'Label only' }).waitFor();
  const renamed = await api(path);
  assert.equal(renamed.endpoint, remoteEndpoint);
  assert.equal(renamed.has_authorization, true);
  pass('G13 rename preserves another device’s endpoint and credential');

  await button('Edit connection', detail).click();
  const endpointInput = detail.getByLabel('Endpoint or command');
  const draftEndpoint = 'http://127.0.0.1:9/local';
  await endpointInput.fill(draftEndpoint);
  await button('Review changes', detail).click();
  await concurrentUpdate({ name: 'Remote edit', endpoint: 'http://127.0.0.1:9/third' });
  await detail.getByRole('alert').filter({ hasText: /saved endpoint changed/ }).waitFor();
  assert(await button('Save changes', detail).isDisabled());
  await button('Cancel', detail).click();
  assert.equal(await endpointInput.inputValue(), draftEndpoint);
  await button('Cancel', detail).click();
  assert.equal(mutations, beforeConflict + 1);
  pass('G13 conflicting endpoint edit blocks save and retains the local draft');

  const access = page.getByRole('group', { name: 'Agent access', exact: true });
  const policy = access.getByLabel('Tools for Rhea');
  const saveTools = button('Save tools', access);
  const initialTools = { [lead]: ['search', 'write'] };
  await button('Agent access').click();
  for (const timing of ['focus', 'before read', 'after read']) {
    const beforeTools = mutations;
    await concurrentUpdate({ enabled: true, tools_allowed: initialTools });
    await button('Edit tools', access).click();
    await access.getByRole('checkbox', { name: 'search', exact: true }).uncheck();
    const revoke = { tools_allowed: { [lead]: [] } };
    const afterRead = timing === 'after read';
    if (timing === 'focus') {
      await concurrentUpdate(revoke);
    } else {
      await page.route(managedRoute, async route => {
        assert.equal(route.request().method(), 'GET');
        const snapshot = afterRead ? await route.fetch() : undefined;
        await concurrentUpdate(revoke, false);
        if (snapshot) await route.fulfill({ response: snapshot });
        else await route.continue();
      }, { times: 1 });
      const rejected = afterRead && page.waitForResponse(r => r.url().endsWith(path) && r.request().method() === 'PATCH');
      await saveTools.click();
      if (rejected) assert.equal((await rejected).status(), 412);
    }
    await access.getByText('No tools via Studio', { exact: true }).waitFor();
    await access.getByRole('alert').filter({ hasText: /tool policy changed/ }).waitFor();
    assert(await saveTools.isDisabled());
    assert(await policy.isDisabled());
    assert(await access.getByRole('checkbox', { name: 'write', exact: true }).isChecked());
    assert.equal(await access.getByRole('alert').count(), 1);
    if (afterRead) await shot('g13-tool-policy-conflict');
    assert.equal(mutations, beforeTools + Number(afterRead));
    assert.deepEqual((await api(path)).tools_allowed[lead], []);
    await button('Cancel', access).click();
    assert.equal(await policy.inputValue(), 'none');
    assert(await policy.isEnabled());
    assert.equal(await access.getByRole('alert').count(), 0);
  }
  pass('G13 stale tool drafts cannot restore revoked access with or without a focus refresh');

  const beforeFreshSave = mutations;
  await concurrentUpdate({ tools_allowed: initialTools });
  await button('Edit tools', access).click();
  await access.getByRole('checkbox', { name: 'write', exact: true }).uncheck();
  await concurrentUpdate({ tools_allowed: { ...initialTools, other: ['read'] } }, false);
  await saveTools.click();
  await access.getByText('1 selected tool via Studio', { exact: true }).waitFor();
  assert.deepEqual((await api(path)).tools_allowed, { [lead]: ['search'], other: ['read'] });
  assert.equal(mutations, beforeFreshSave + 1);
  pass('G13 fresh tool edits preserve another agent’s concurrent grant');
  await button('Connection').click();

  await button('Remove connection', detail).click();
  await button('Confirm removal', detail).click();
  await detail.waitFor({ state: 'detached' });
  assert(!(await servers()).some((s) => s.id === manual.id));
  pass('G13 manual default, cancellation, failed probe, pause and removal');

  // Agent drawer Tools: same catalog, allow this agent only
  await page.reload();
  await button('Account menu').click();
  await button('Settings, MCP & skills').click();
  await button('Open organization').click();
  await page.getByRole('tab', { name: /^Agent roster/ }).click();
  await button('Open Rhea').click();
  const panel = page.getByLabel('Rhea inspector', { exact: true });
  await panel.waitFor();
  const reopenedHome = prediction('home');
  await page.getByRole('tab', { name: 'Tools', exact: true }).click();
  assert.equal((await (await reopenedHome).json()).chat_kind, 'home');
  assert.equal((await api('/agents/' + lead + '/capabilities?chat_kind=session')).chat_kind, 'session');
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
  const excluded = panel.getByRole('listitem').filter({ hasText: 'codex-only' }).first();
  await excluded.getByText('Codex original detected · access may be broader').waitFor();
  await excluded.getByText('Not delivered').waitFor();
  const natives = panel.locator('details').filter({ hasText: 'Native sources (' });
  assert.equal(await natives.getAttribute('open'), null);
  await natives.locator('summary').click();
  await natives.getByText(/harness-demo · Detected · (Possible match|Verified original)/).waitFor();
  pass('G13 inspector, agent view and Studio report the same native evidence');
  await composer.click();
  await page.keyboard.insertText('Draft for the Studio round trip');
  const draft = await composer.textContent();
  const manageApps = button('Manage apps & skills', panel);
  const forecast = prediction('home');
  await manageApps.click();
  assert.equal((await (await forecast).json()).agent_id, lead);
  await button('Add apps', agentDialog).click();
  await drawer.waitFor();
  assert.equal(await page.getByRole('dialog').count(), 1);
  await button('Close', drawer).click();
  await agentDialog.waitFor();
  await manageDemo.click();
  await studioGrant.waitFor();
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Studio grant for Rhea');
  await page.getByRole('heading', { name: 'harness-demo', exact: true }).waitFor();
  await shot('g13-managed-agent');
  await back.click();
  await manageDemo.waitFor();
  assert(await focused(manageDemo));
  await button('Close agent settings', agentDialog).click();
  assert(await focused(manageApps));
  assert.equal(await composer.textContent(), draft);
  assert.equal(await tools.getAttribute('aria-selected'), 'true');
  pass('G13 Rhea → specific connection → Rhea restores tools, focus and draft with a single catalog');
  await checkSourceComparison();
  console.log('G12 e2e OK; screenshots in ' + evidence);
} finally {
  await browser.close();
}

async function checkSourceComparison() {
  const slug = 'compare-skill';
  const skillFile = join(skillsDir, slug, 'SKILL.md');
  const skillText = (body) => '---\nname: ' + slug + '\ndescription: Compare fixture\n---\n' + body + '\n';
  mkdirSync(join(skillsDir, slug), { recursive: true });
  writeFileSync(skillFile, skillText('Original.'));
  const config = JSON.parse(readFileSync(claudeJson, 'utf8'));
  const withServer = (args) => JSON.stringify({ ...config, mcpServers: { ...config.mcpServers,
    ...(args && { 'compare-server': { type: 'stdio', command: '/usr/bin/true', args } }) } }, null, 2);
  writeFileSync(claudeJson, withServer([]));
  const found = (await api('/harness/found')).items;
  const copy = async name => api('/harness/found/copy', {
    source_id: found.find(item => item.name === name).sources.find(item => item.harness === 'claude').source_id,
  });
  const server = (await copy('compare-server')).id;
  await copy(slug);

  await page.reload();
  await button('Account menu').click();
  await button('Settings, MCP & skills').click();
  await button('Apps & MCP', page.getByRole('navigation', { name: 'Settings sections' })).click();
  const apps = page.getByRole('navigation', { name: 'Apps & MCP sections' });
  await button('In Studio', apps).click();
  await button(/^Review compare-server,/).click();
  const changes = page.getByRole('region', { name: 'Changes since import' });
  const review = page.getByRole('region', { name: /^Source comparison for/ });
  const heading = review.getByRole('heading');
  const line = text => changes.getByText(text).first().waitFor();
  const refresh = () => button(/^(Refresh|Retry) scan$/, changes).click();
  const focused = locator => locator.evaluate(el => new Promise(resolve =>
    requestAnimationFrame(() => requestAnimationFrame(() => resolve(document.activeElement === el)))));
  const none = 'No changes since import.';
  const originalChanged = 'The original changed since import.';
  const conflict = /Conflict: the original and the Studio copy both changed/;
  const studioChanged = 'The Studio copy changed; its edits stay independent.';
  const gone = /The original source is missing\. The Studio copy is kept\./;
  const narrow = async key => {
    await page.setViewportSize({ width: 390, height: 844 });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert(await changes.evaluate(el => el.scrollWidth <= el.clientWidth));
    await changes.scrollIntoViewIfNeeded();
    await shot(key);
    await page.setViewportSize({ width: 1440, height: 900 });
  };

  await line(none);
  assert.equal(await changes.getByRole('button', { name: /^Review/ }).count(), 0);
  await button('Edit connection').click();
  const draftName = page.getByLabel('Name', { exact: true });
  await draftName.fill('Unsaved comparison draft');

  writeFileSync(claudeJson, withServer(['--source-edit']));
  let bytes = sha(claudeJson);
  await refresh();
  await line(originalChanged);
  const reviewSource = button('Review source changes', changes);
  await reviewSource.focus();
  await page.keyboard.press('Enter');
  await heading.waitFor();
  assert(await focused(heading));
  await review.getByText('Claude', { exact: true }).waitFor();
  await noPaths(changes);
  await review.getByText('Changed since import', { exact: true }).waitFor();
  await review.getByText(/^Unchanged since import · compare-server/).waitFor();
  assert.deepEqual(await review.getByRole('button').allTextContents(), ['Close']);
  await page.keyboard.press('Escape');
  await review.waitFor({ state: 'detached' });
  assert(await focused(reviewSource));
  assert.equal(await draftName.inputValue(), 'Unsaved comparison draft');
  assert.equal(sha(claudeJson), bytes);
  pass('G13 changed original offers a read-only keyboard review and keeps the draft and native file');

  const path = '/mcp-servers/' + server;
  const etag = (await fetch(origin + '/api/v1' + path, { headers: { authorization: 'Bearer ' + token } })).headers.get('etag');
  const patched = await fetch(origin + '/api/v1' + path, { method: 'PATCH', body: JSON.stringify({ endpoint: '/usr/bin/true --studio-edit' }),
    headers: { authorization: 'Bearer ' + token, 'Content-Type': 'application/json', 'If-Match': etag } });
  assert(patched.ok);
  await refresh();
  await line(conflict);
  const reviewConflict = button('Review conflict', changes);
  await reviewConflict.click();
  await heading.waitFor();
  await changes.scrollIntoViewIfNeeded();
  await shot('g13-comparison-conflict');
  await narrow('g13-comparison-conflict-narrow');
  await button('Close', review).click();
  assert(await focused(reviewConflict));
  await reviewConflict.click();
  writeFileSync(claudeJson, withServer([]));
  await refresh();
  await review.getByText(/A newer scan changed this comparison/).waitFor();
  await review.getByText('Unchanged since import', { exact: true }).waitFor();
  await button('Close', review).click();
  await line(studioChanged);
  await button('Review Studio changes', changes).waitFor();
  assert.equal(await draftName.inputValue(), 'Unsaved comparison draft');
  pass('G13 conflict keeps both sides, an open review follows a newer scan and Studio edits stay independent');

  writeFileSync(claudeJson, withServer());
  await refresh();
  await line(gone);
  await page.getByText(/Claude original not found in the latest scan/).waitFor();
  await narrow('g13-comparison-missing-narrow');
  writeFileSync(claudeJson, '{broken');
  bytes = sha(claudeJson);
  await button('Refresh scan', changes).or(button('Retry scan', changes)).click();
  await line(/^Comparison unavailable\./);
  assert.equal(await changes.getByText(/missing|original changed/).count(), 0);
  await changes.getByText(/Last successful scan/).waitFor();
  await button('Retry scan', changes).waitFor();
  assert.equal(sha(claudeJson), bytes);
  writeFileSync(claudeJson, withServer([]));
  await refresh();
  await button('Refresh scan', changes).waitFor();
  await line(studioChanged);
  await page.route('**/api/v1/harness/found', route => route.abort('failed'), { times: 1 });
  await refresh();
  await line(/^Comparison unavailable\./);
  await changes.getByText(/The latest scan failed\. Last successful scan/).waitFor();
  await refresh();
  await line(studioChanged);
  await page.route('**/api/v1/harness/found', async route => {
    const response = await route.fetch();
    const data = await response.json();
    delete data.comparisons;
    await route.fulfill({ response, json: data });
  }, { times: 1 });
  await refresh();
  await line(/^Comparison unknown\./);
  assert.equal(await changes.getByText(/missing|changed/).count(), 0);
  assert.equal(await draftName.inputValue(), 'Unsaved comparison draft');
  pass('G13 missing, broken, failed and older-daemon scans never invent a change, then recover');

  await button('Back to Apps & MCP').click();
  await button(/^Review context7/i).click();
  await page.getByRole('region', { name: 'Connection', exact: true }).waitFor();
  assert.equal(await changes.count(), 0);
  await button('Skills', page.getByRole('navigation', { name: 'Settings sections' })).click();
  await button(/^Review Helper,/).click();
  await line(/Moved to Studio\. Studio removed the original itself\./);
  await button('Back to skills').click();
  await button(new RegExp('^' + slug + ',')).click();
  await line(none);
  writeFileSync(skillFile, skillText('Edited at the source.'));
  bytes = sha(skillFile);
  await refresh();
  await line(originalChanged);
  await button('Review source changes', changes).click();
  await heading.waitFor();
  assert(await focused(heading));
  await review.getByText('Claude', { exact: true }).waitFor();
  await noPaths(changes);
  await shot('g13-comparison-skill-changed');
  await narrow('g13-comparison-skill-changed-narrow');
  await page.keyboard.press('Escape');
  assert(await focused(button('Review source changes', changes)));
  await api('/skills/' + slug, { files: { 'SKILL.md': skillText('Edited in Studio.') } }, 'PUT');
  await refresh();
  await line(conflict);
  assert.equal(sha(skillFile), bytes);
  await shot('g13-comparison-skill-conflict');
  await narrow('g13-comparison-skill-narrow');
  writeFileSync(skillFile, skillText('Original.'));
  await refresh();
  await line(studioChanged);
  renameSync(skillFile, skillFile + '.away');
  await refresh();
  await line(gone);
  renameSync(skillFile + '.away', skillFile);
  await refresh();
  await line(studioChanged);
  pass('G13 skill view scans on entry and compares source, Studio copy, conflict, missing and moved');

  for (const name of ['leaving-skill', 'staying-skill']) {
    mkdirSync(join(skillsDir, name));
    writeFileSync(join(skillsDir, name, 'SKILL.md'), '---\nname: ' + name + '\ndescription: Partial scan fixture\n---\n');
  }
  await button('Back to skills').click();
  await button('Add skill').click();
  await button(/^Find on this computer/).click();
  const list = page.getByRole('region', { name: 'On this computer', exact: true });
  await button('Add leaving-skill', list).waitFor();
  const codexConfig = readFileSync(codex);
  writeFileSync(codex, '[broken');
  await button('Scan again', list).click();
  await list.getByText(/Some sources could not be read/).waitFor();
  await button('Add leaving-skill', list).click();
  await keep('leaving-skill').click();
  await button('Move to Studio', list).click();
  await list.getByText(/Moved leaving-skill to Studio/).waitFor();
  await button('Retry scan', list).waitFor();
  await list.getByRole('heading', { name: 'leaving-skill', exact: true }).waitFor({ state: 'detached' });
  await list.getByRole('heading', { name: 'staying-skill', exact: true }).waitFor();
  writeFileSync(codex, codexConfig);
  await button('Retry scan', list).click();
  await button('Retry scan', list).waitFor({ state: 'detached' });
  pass('G13 a moved source leaves the list while another harness stays unreadable');
}
