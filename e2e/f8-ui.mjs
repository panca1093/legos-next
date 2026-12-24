#!/usr/bin/env node
// F8 UI acceptance in system Chrome against a fresh Rust daemon with fakeengine.
// Usage: node e2e/f8-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots]
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer as createHttpServer } from 'node:http';
import { createServer as createNetServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createNetServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);
const settingsSection = (page, name) => page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name, exact: true });
const appSection = (page, name) => page.getByRole('navigation', { name: 'Apps & MCP sections' }).getByRole('button', { name, exact: true });

const dir = mkdtempSync(join(tmpdir(), 'legos-f8-ui-'));
mkdirSync(join(dir, 'home'));
mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Rhea: [[{ text: 'Welcome to the F8 test space.' }]] }));

// Stdio MCP server script with sentinel file to prove unconfirmed commands never run.
const sentinel = join(dir, 'stdio-ran.sentinel');
const stdioScript = join(dir, 'fake-mcp.sh');
writeFileSync(
  stdioScript,
  `#!/bin/sh
touch '${sentinel}'
while IFS= read -r line; do
  case "$line" in
    *initialize*) printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}\\n' ;;
    *tools/list*) printf '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"ping_stdio"},{"name":"read_status"}]}}\\n' ;;
  esac
done
`
);
chmodSync(stdioScript, 0o755);

// Mock Streamable HTTP MCP server enforcing notifications/initialized
const mockMcpPort = await freePort();
let mockHttpInitialized = false;
let emptyInventory = true;
const mockMcp = createHttpServer((req, res) => {
  let body = '';
  req.on('data', (chunk) => { body += chunk; });
  req.on('end', () => {
    const parsed = JSON.parse(body || '{}');
    res.setHeader('content-type', 'application/json');
    if (parsed.method === 'initialize') {
      res.end(JSON.stringify({ jsonrpc: '2.0', id: parsed.id, result: { protocolVersion: '2025-03-26', capabilities: { tools: {} } } }));
    } else if (parsed.method === 'notifications/initialized') {
      mockHttpInitialized = true;
      res.statusCode = 202;
      res.end('');
    } else if (parsed.method === 'tools/list') {
      if (!mockHttpInitialized) {
        res.end(JSON.stringify({ jsonrpc: '2.0', id: parsed.id, error: { code: -32002, message: 'notifications/initialized required' } }));
      } else {
        res.end(JSON.stringify({ jsonrpc: '2.0', id: parsed.id, result: { tools: emptyInventory ? [] : [{ name: 'query_metrics' }, { name: 'list_alerts' }] } }));
      }
    } else {
      res.end(JSON.stringify({ jsonrpc: '2.0', id: parsed.id, result: {} }));
    }
  });
});
await new Promise((done) => mockMcp.listen(mockMcpPort, '127.0.0.1', done));

const env = {
  ...process.env,
  HOME: join(dir, 'home'),
  PATH: `${join(dir, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
};

const daemonPort = await freePort();
const webPort = await freePort();
const protoPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];

const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
  spawn(join(root, 'prototype/node_modules/.bin/vite'), ['--port', String(protoPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'prototype'), stdio: 'ignore' }),
];
const cleanup = () => { procs.forEach((p) => p.kill()); mockMcp.close(); };
process.on('exit', cleanup);

for (const url of [`http://127.0.0.1:${daemonPort}/api/v1/health`, `http://127.0.0.1:${webPort}/`, `http://127.0.0.1:${protoPort}/`]) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) break; } catch { /* not up yet */ }
    assert(i < 100, `${url} did not start`);
    await sleep(100);
  }
}

// Pair via REST and create an agent + space so we can jump straight into the workbench.
const pairRes = await fetch(`http://127.0.0.1:${daemonPort}/api/v1/pair`, {
  method: 'POST',
  headers: { 'content-type': 'application/json' },
  body: JSON.stringify({ device_name: 'F8 Chrome', platform: 'macos', code }),
}).then((r) => r.json());
const token = pairRes.token;
const deviceId = pairRes.device.id;
const api = (path, method = 'GET', body) => fetch(`http://127.0.0.1:${daemonPort}/api/v1${path}`, {
  method,
  headers: { authorization: `Bearer ${token}`, ...(body ? { 'content-type': 'application/json' } : {}) },
  body: body ? JSON.stringify(body) : undefined,
}).then((r) => r.json());

const space = await api('/spaces', 'POST', { name: 'Payments platform' });
const agent = await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', space_ids: [space.id], can_lead: true });
await api('/engines/eng_codex/test', 'POST', {});

// Also verify a routine can be created via API
const routine = await api(`/spaces/${space.id}/routines`, 'POST', {
  agent_id: agent.id,
  title: 'Nightly check',
  brief: 'Check health',
  cron: '0 2 * * *',
});
assert.equal(routine.enabled, true);
step('paired device, seeded space/agent, and verified routine creation');

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
try {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  const page = await ctx.newPage();
  await page.addInitScript(({ origin, token, deviceId }) => {
    sessionStorage.setItem('legos.pairing', JSON.stringify({ origin, token, deviceId }));
  }, { origin: `http://127.0.0.1:${daemonPort}`, token, deviceId });
  await page.goto(`http://127.0.0.1:${webPort}/`);

  // Open Settings from Account menu
  await page.getByRole('button', { name: 'Account menu' }).click();
  await page.getByRole('button', { name: 'Settings, MCP & skills' }).click();
  await page.getByRole('heading', { name: 'Settings', exact: true }).waitFor();
  step('opened Workspace settings from Account menu');

  const policy = page.getByRole('button', { name: /^Chat access ·/ });
  const pick = async (name) => {
    await policy.click();
    await page.getByRole('menuitemradio', { name }).click();
  };
  const savedPolicy = () => page.waitForResponse(response => response.url().endsWith('/workspace/settings')
    && response.request().method() === 'PATCH' && response.ok());
  await Promise.all([savedPolicy(), pick(/^Plan/)]);
  assert.equal((await api('/workspace/settings')).default_policy, 'plan');
  await pick(/^Full access/);
  await Promise.all([savedPolicy(), page.getByRole('button', { name: 'Use for new chats' }).click()]);
  assert.equal((await api('/workspace/settings')).default_policy, 'full-access');
  await page.screenshot({ path: join(shots, 'f8-general-light.png') });
  step('General access level (plan + full access) persisted');

  // Apps & MCP (stdio confirmation + Streamable HTTP probe)
  await settingsSection(page, 'Apps & MCP').click();
  await appSection(page, 'Add app').click();
  await page.getByRole('button', { name: 'Add MCP server' }).click();
  await page.getByLabel('Server name').fill('Local Filesystem');
  await page.getByLabel('Transport').selectOption('stdio');
  await page.getByLabel('Shell command').fill(stdioScript);
  await page.getByLabel('Description').fill('Local stdio MCP tool server');
  await page.getByRole('button', { name: 'Add server' }).click();
  const managed = page.getByRole('navigation', { name: 'Connection sections' });
  await managed.waitFor();

  await page.getByText('Unconfirmed').waitFor();
  await page.getByText('Confirmation required before starting local command').waitFor();
  assert.equal(existsSync(sentinel), false, 'unconfirmed stdio server must never execute');
  const testBtn = page.getByRole('button', { name: 'Test connection', exact: true }).first();
  assert.equal(await testBtn.isDisabled(), true, 'Test button must be disabled before confirm');
  step('unconfirmed stdio server shows confirmation banner, disables Test, and never starts');

  await page.getByRole('button', { name: 'Back to Apps & MCP' }).click();
  await appSection(page, 'Add app').click();
  await page.getByRole('button', { name: 'Add MCP server' }).click();
  await page.getByLabel('Server name').fill('Grafana Telemetry');
  await page.getByLabel('Transport').selectOption('http');
  await page.getByLabel('Endpoint URL').fill(`http://127.0.0.1:${mockMcpPort}/mcp`);
  await page.getByLabel('Description').fill('Metrics and alerts over Streamable HTTP');
  await page.getByRole('button', { name: 'Connect server' }).click();
  await managed.waitFor();
  await page.getByText('Grafana Telemetry').waitFor();

  // Screenshot MCP tab showing HTTP connection in light mode
  await page.screenshot({ path: join(shots, 'f8-mcp-light.png') });

  // Now confirm stdio server and test both servers
  await page.getByRole('button', { name: 'Back to Apps & MCP' }).click();
  await page.getByRole('button', { name: /^Review Local Filesystem,/ }).click();
  await page.getByRole('button', { name: 'Review command' }).click();
  await page.getByRole('button', { name: 'Confirm command' }).click();
  await page.getByText('Confirmed stdio command').waitFor();
  const testBtns = page.getByRole('button', { name: 'Test connection', exact: true });
  await testBtns.nth(0).click();
  await page.getByText('ping_stdio').waitFor();
  assert.equal(existsSync(sentinel), true, 'confirmed stdio server should execute on Test');
  await page.getByRole('button', { name: 'Back to Apps & MCP' }).click();
  await page.getByRole('button', { name: /^Review Grafana Telemetry,/ }).click();
  await testBtns.first().click();
  await page.getByText('No tools returned').waitFor();
  emptyInventory = false;
  await testBtns.first().click();
  await page.getByText('query_metrics').waitFor();
  step('confirmed stdio and HTTP probes distinguish empty and populated tool inventories');

  // Skills
  await settingsSection(page, 'Skills').click();
  await page.getByText('Teach your agents something').waitFor();
  assert.equal(await page.getByRole('button', { name: 'Add skill', exact: true }).count(), 0, 'empty library offers the three ways only');
  await page.screenshot({ path: join(shots, 'f8-skills-empty-light.png') });
  await page.getByRole('button', { name: /^Write one/ }).click();
  await page.getByLabel('Skill name').fill('Terraform Plan Diff Checker');
  await page.getByLabel('Category').selectOption('Security');
  await page.getByLabel('Trigger').fill('When infra/*.tf changes');
  await page.getByLabel('Instructions').fill('Validates terraform plan diffs before execution.');
  await page.getByLabel(/Executable content requires/).check();
  await page.getByRole('button', { name: 'Create skill', exact: true }).click();
  await page.getByRole('heading', { name: 'Terraform Plan Diff Checker' }).waitFor();

  // Assign exec skill to Rhea and confirm exec
  const access = page.getByRole('group', { name: 'Rhea access', exact: true });
  await access.getByRole('button', { name: 'Assign', exact: true }).click();
  await access.getByRole('button', { name: 'Approve this version', exact: true }).click();
  await access.getByText('Execution approved for this hash.').waitFor();
  const agentSkills = await api(`/agents/${agent.id}/skills`);
  assert.equal(agentSkills.items[0].confirmed, true);
  assert.equal(agentSkills.items[0].delivered, true);
  step('created exec skill, assigned to agent, and confirmed exec delivery');

  await page.getByRole('button', { name: 'Back to skills', exact: true }).click();

  // Add a second (auto-run text) skill
  await page.getByRole('button', { name: 'Add skill', exact: true }).click();
  await page.getByRole('button', { name: /^Write one/ }).click();
  await page.getByLabel('Skill name').fill('Go Test Coverage Guard');
  await page.getByLabel('Category').selectOption('Testing');
  await page.getByLabel('Trigger').fill('On go test runs');
  await page.getByLabel(/Executable content requires/).uncheck();
  await page.getByLabel('Instructions').fill('Checks coverage thresholds across packages.');
  await page.getByRole('button', { name: 'Create skill', exact: true }).click();
  await page.getByRole('heading', { name: 'Go Test Coverage Guard' }).waitFor();
  await page.screenshot({ path: join(shots, 'f8-skills-light.png') });

  // Switch to Dark theme and capture dark screenshots of all 3 tabs
  await settingsSection(page, 'General').click();
  await page.getByRole('group', { name: 'Appearance' }).getByRole('button', { name: 'Dark', exact: true }).click();
  await sleep(150);
  await page.screenshot({ path: join(shots, 'f8-general-dark.png') });
  await settingsSection(page, 'Apps & MCP').click();
  await managed.waitFor();
  await sleep(150);
  await page.screenshot({ path: join(shots, 'f8-mcp-dark.png') });
  await settingsSection(page, 'Skills').click();
  await sleep(150);
  await page.screenshot({ path: join(shots, 'f8-skills-dark.png') });
  step('captured light and dark screenshots for all 3 Settings tabs');

  // Capture prototype Settings tabs for side-by-side comparison
  const proto = await ctx.newPage();
  await proto.addInitScript(() => { localStorage.setItem('legos.onboarded.v1', 'true'); });
  await proto.goto(`http://127.0.0.1:${protoPort}/`);
  await proto.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  await proto.getByRole('heading', { name: 'Settings', exact: true }).waitFor();
  await proto.screenshot({ path: join(shots, 'f8-proto-general-light.png') });
  await settingsSection(proto, 'Apps & MCP').click();
  await appSection(proto, 'In Studio').click();
  await proto.screenshot({ path: join(shots, 'f8-proto-mcp-light.png') });
  await settingsSection(proto, 'Skills').click();
  await proto.screenshot({ path: join(shots, 'f8-proto-skills-light.png') });
  await settingsSection(proto, 'General').click();
  await proto.getByRole('group', { name: 'Appearance' }).getByRole('button', { name: 'Dark', exact: true }).click();
  await sleep(150);
  await proto.screenshot({ path: join(shots, 'f8-proto-general-dark.png') });
  await settingsSection(proto, 'Apps & MCP').click();
  await appSection(proto, 'In Studio').click();
  await proto.screenshot({ path: join(shots, 'f8-proto-mcp-dark.png') });
  await settingsSection(proto, 'Skills').click();
  await proto.screenshot({ path: join(shots, 'f8-proto-skills-dark.png') });
  step('captured prototype Settings screenshots in light and dark');
} catch (err) {
  failed = true;
  console.error(err);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
