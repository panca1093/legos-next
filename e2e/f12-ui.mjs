#!/usr/bin/env node
// Usage: node e2e/f12-ui.mjs [--studio PATH] [--fakeengine PATH] [--shots DIR] [--claude PATH]
import assert from 'node:assert/strict';
import { execFile, execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer as createHttpServer } from 'node:http';
import { randomUUID } from 'node:crypto';
import { createRequire } from 'node:module';
import { createServer as createNetServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { exerciseSkillLibrary } from './skills-settings.mjs';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => {
  const index = process.argv.indexOf(`--${name}`);
  return index > 0 ? process.argv[index + 1] : fallback;
};
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
const claude = arg('claude');
const pass = (message) => console.log('PASS', message);
const temp = mkdtempSync(join(tmpdir(), 'studio-f12-'));
const home = join(temp, 'home');
const bin = join(temp, 'bin');
const claudeConfig = join(home, '.claude.json');
const config = () => JSON.parse(readFileSync(claudeConfig, 'utf8'));
const saveConfig = (file) => writeFileSync(claudeConfig, JSON.stringify(file, null, 2));
const foreign = { type: 'stdio', command: '/usr/bin/false', args: [] };

mkdirSync(join(home, '.claude/skills/personal'), { recursive: true });
mkdirSync(bin);
mkdirSync(shots, { recursive: true });
symlinkSync(studio, join(bin, 'studio'));
symlinkSync(fakeengine, join(bin, 'codex-acp'));
saveConfig({ mcpServers: { personal: foreign }, numStartups: 3 });
const personalSkill = join(home, '.claude/skills/personal/SKILL.md');
writeFileSync(personalSkill, 'Personal skill\n');
const sentinel = join(temp, 'ran');
const turns = join(temp, 'turns.json');
writeFileSync(turns, JSON.stringify({ Rhea: [[{ text: 'F12 fake-engine fixture.' }]] }));
const skill = {
  name: 'Go Test Coverage Guard',
  slug: 'go-test-coverage-guard',
  content: '---\nname: Go Test Coverage Guard\ndescription: Checks coverage thresholds.\n---\n\nInspect coverage before reporting.\n',
};
const env = {
  HOME: home,
  PATH: `${bin}:/usr/bin:/bin`,
  TMPDIR: temp,
  LEGOS_FAKE_SCRIPT: turns,
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
};

async function listen(server) {
  await new Promise((done, fail) => server.once('error', fail).listen(0, '127.0.0.1', done));
  return server.address().port;
}

async function freePort() {
  const server = createNetServer();
  const port = await listen(server);
  await new Promise((done) => server.close(done));
  return port;
}

async function ready(url) {
  for (let attempt = 0; attempt < 200; attempt++) {
    if (await fetch(url).then((res) => res.ok, () => false)) return;
    await delay(100);
  }
  assert.fail(`${url} did not start`);
}

function replyToModel(response, { model, messages, tools, stream }) {
  const name = tools?.find((tool) => tool.name?.endsWith('__query_metrics'))?.name;
  const result = messages.flatMap((message) => message.content)
    .find((block) => block.type === 'tool_result' && block.tool_use_id === 'toolu_fixture');
  const stop = result || !name ? 'end_turn' : 'tool_use';
  const content = stop === 'tool_use'
    ? { type: 'tool_use', id: 'toolu_fixture', name, input: {} }
    : { type: 'text', text: result?.content?.[0]?.text || 'fixture unavailable' };
  const message = {
    id: 'msg_fixture', type: 'message', role: 'assistant', model, content: [],
    stop_reason: null, stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 },
  };
  if (!stream) {
    response.writeHead(200, { 'content-type': 'application/json' })
      .end(JSON.stringify({ ...message, content: [content], stop_reason: stop }));
    return;
  }
  response.writeHead(200, { 'content-type': 'text/event-stream' });
  for (const event of [
    { type: 'message_start', message },
    { type: 'content_block_start', index: 0, content_block: content.type === 'text' ? { ...content, text: '' } : content },
    { type: 'content_block_delta', index: 0, delta: content.type === 'text'
      ? { type: 'text_delta', text: content.text }
      : { type: 'input_json_delta', partial_json: '{}' } },
    { type: 'content_block_stop', index: 0 },
    { type: 'message_delta', delta: { stop_reason: stop, stop_sequence: null }, usage: { output_tokens: 1 } },
    { type: 'message_stop' },
  ]) response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
  response.end();
}

const authorization = `Bearer f12-${randomUUID()}`;
let toolCalls = 0;
const initialized = new Set();
const upstream = createHttpServer(async (request, response) => {
  let payload = '';
  for await (const chunk of request) payload += chunk;
  const path = request.url.split('?')[0];
  if (path === '/v1/messages') {
    replyToModel(response, JSON.parse(payload));
    return;
  }
  if (path !== '/mcp' || request.method !== 'POST') {
    response.writeHead(404).end();
    return;
  }
  if (request.headers.authorization !== authorization) {
    response.writeHead(401).end();
    return;
  }
  const { method, id } = JSON.parse(payload);
  const session = request.headers['mcp-session-id'];
  if (method === 'initialize') {
    response.setHeader('Mcp-Session-Id', randomUUID());
  } else if (!session || request.headers['mcp-protocol-version'] !== '2025-03-26') {
    response.writeHead(400).end();
    return;
  } else if (method === 'notifications/initialized') {
    initialized.add(session);
  } else if (!initialized.has(session)) {
    response.writeHead(409).end();
    return;
  }
  if (id === undefined) {
    response.writeHead(202).end();
    return;
  }
  const replies = {
    initialize: {
      protocolVersion: '2025-03-26',
      capabilities: { tools: {} },
      serverInfo: { name: 'Grafana fixture', version: '1.0.0' },
    },
    'tools/list': {
      tools: [{ name: 'query_metrics', description: 'Read test metrics', inputSchema: { type: 'object' } }],
    },
    'tools/call': { content: [{ type: 'text', text: 'fixture: 42' }] },
  };
  if (method === 'tools/call') toolCalls++;
  response.writeHead(200, { 'content-type': 'application/json' });
  response.end(JSON.stringify({ jsonrpc: '2.0', id, result: replies[method] || {} }));
});

const children = [];
function start(command, args, options) {
  const child = spawn(command, args, options);
  children.push(child);
  return child;
}

async function openSettings(page, origin) {
  await page.goto(origin);
  await page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('heading', { name: 'Settings', exact: true }).waitFor();
}

const selectSection = (page, name) => page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name, exact: true }).click();
async function openManagedApps(page) {
  await selectSection(page, 'Apps & MCP');
  const back = namedButton(page, 'Back to Apps & MCP');
  if (await back.isVisible()) await back.click();
  await page.getByRole('navigation', { name: 'Apps & MCP sections' }).getByRole('button', { name: 'In Studio', exact: true }).click();
}
const namedButton = (within, name) => within.getByRole('button', { name, exact: true });
const harnessGroup = (page, name) => page.getByRole('group', { name: `${name} harnesses`, exact: true });
const harnessRow = (group, name) => group.getByRole('group', { name, exact: true });
async function waitStatus(group, status, harness = 'Claude') {
  await harnessRow(group, harness).getByRole('status').getByText(status, { exact: true }).waitFor();
}
async function openAppDetail(page, name, section = 'Connection') {
  await page.getByRole('button', { name: new RegExp(`^Review ${name}(,|$)`) }).click();
  if (section !== 'Connection') await namedButton(page, section).click();
}
async function changeHarness(group, action, cancel = false) {
  await namedButton(group, action).click();
  const review = group.getByRole('region', { name: action, exact: true });
  await namedButton(review, cancel ? 'Cancel' : 'Confirm').click();
}
const initParams = {
  protocolVersion: '2025-03-26',
  capabilities: {},
  clientInfo: { name: 'external-client-fixture', version: '1.0.0' },
};

function openProxy(entry) {
  const child = start(entry.command, entry.args, {
    cwd: temp, env: { ...env, ...entry.env }, stdio: ['pipe', 'pipe', 'inherit'],
  });
  const reader = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let id = 0;
  const send = (request) => child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...request })}\n`);
  return {
    close: () => child.stdin.end(),
    notify: (method) => send({ method }),
    async call(method, params) {
      send({ id: ++id, method, params });
      const reply = await Promise.race([
        reader.next(),
        delay(6000, null, { ref: false }).then(() => assert.fail(`MCP ${method} timed out`)),
      ]);
      assert.equal(reply.done, false, `MCP proxy exited during ${method}`);
      const body = JSON.parse(reply.value);
      assert.equal(body.id, id);
      return body;
    },
  };
}

async function checkChipContrast(page) {
  const chips = await page.getByRole('group', { name: / harnesses$/ }).locator('[role=status] .lx-status, button[aria-pressed]').evaluateAll((items) => {
    const surface = document.createElement('canvas');
    surface.width = surface.height = 1;
    const ctx = surface.getContext('2d');
    const luminance = () => {
      const rgb = [...ctx.getImageData(0, 0, 1, 1).data].slice(0, 3).map((value) => {
        const s = value / 255;
        return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
      });
      return rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
    };
    const paint = (color) => {
      ctx.fillStyle = color;
      ctx.fillRect(0, 0, 1, 1);
    };
    return items.map((item) => {
      const stack = [];
      for (let el = item; el; el = el.parentElement) stack.unshift(getComputedStyle(el).backgroundColor);
      paint('#fff');
      stack.forEach(paint);
      const background = luminance();
      paint(getComputedStyle(item).color);
      const foreground = luminance();
      return { text: item.textContent, ratio: (Math.max(background, foreground) + 0.05) / (Math.min(background, foreground) + 0.05) };
    });
  });
  assert(chips.length > 0);
  for (const { text, ratio } of chips) assert(ratio >= 4.5, `${text} contrast is ${ratio.toFixed(2)}:1`);
}

async function compare(comparison, prototype, studioPage, screen, theme) {
  for (const page of [prototype, studioPage]) {
    assert.equal(await page.locator('html').evaluate((node) => node.classList.contains('dark')), theme === 'dark');
  }
  if (screen !== 'skills') await checkChipContrast(studioPage);
  const capture = (page) => page.screenshot({ animations: 'disabled' });
  const [reference, actual] = await Promise.all([capture(prototype), capture(studioPage)]);
  await comparison.setContent(`<!doctype html><style>
    body { margin: 0; display: flex; gap: 8px; font: 20px system-ui; }
    figure { margin: 0; } figcaption { padding: 8px 16px; } img { display: block; }
  </style>
  <figure><figcaption>Prototype</figcaption><img src="data:image/png;base64,${reference.toString('base64')}" /></figure>
  <figure><figcaption>Studio F12</figcaption><img src="data:image/png;base64,${actual.toString('base64')}" /></figure>`);
  await comparison.screenshot({ fullPage: true, path: join(shots, `f12-${screen}-${theme}.png`) });
}

let browser;
try {
  const upstreamPort = await listen(upstream);
  const daemonPort = await freePort();
  const webPort = await freePort();
  const protoPort = await freePort();
  const origin = `http://127.0.0.1:${daemonPort}`;
  const webOrigin = `http://127.0.0.1:${webPort}`;
  const protoOrigin = `http://127.0.0.1:${protoPort}`;
  const code = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' })
    .match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
  const startDaemon = () => start(studio, ['serve'], { env, stdio: ['ignore', 'ignore', 'inherit'] });
  let daemon = startDaemon();
  for (const [workspace, port] of [['web', webPort], ['prototype', protoPort]]) {
    const cwd = join(root, workspace);
    start(join(cwd, 'node_modules/.bin/vite'), ['--port', String(port), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'],
      { cwd, stdio: ['ignore', 'ignore', 'inherit'] });
  }
  await Promise.all([ready(`${origin}/api/v1/health`), ready(webOrigin), ready(protoOrigin)]);

  async function request(path, method, body, token) {
    return fetch(`${origin}/api/v1${path}`, {
      method,
      headers: {
        ...(body ? { 'content-type': 'application/json' } : {}),
        ...(token ? { authorization: `Bearer ${token}` } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
  }
  const pair = await request('/pair', 'POST', { device_name: 'F12 Chrome', platform: 'macos', code });
  assert.equal(pair.ok, true, 'pair device');
  const { device, token } = await pair.json();
  const api = async (path, method = 'GET', body, expected) => {
    const res = await request(path, method, body, token);
    if (expected === 'refused') {
      assert(res.status >= 400 && res.status < 500, `${method} ${path} must refuse, got ${res.status}`);
      return;
    }
    const content = await res.text();
    assert(res.ok, `${method} ${path} returned ${res.status}: ${content}`);
    return content ? JSON.parse(content) : undefined;
  };
  const space = await api('/spaces', 'POST', { name: 'Payments platform' });
  const rhea = await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', space_ids: [space.id], can_lead: true });
  const engine = await api('/engines/eng_codex/test', 'POST', {});
  assert.equal(engine.ok, true, 'start fake engine');
  const grafana = await api('/mcp-servers', 'POST', {
    name: 'Grafana Telemetry',
    transport: 'http',
    endpoint: `http://127.0.0.1:${upstreamPort}/mcp`,
    description: 'Metrics and alerts over Streamable HTTP',
    authorization,
    enabled: true,
  });
  const serverView = await api(`/mcp-servers/${grafana.id}`);
  assert.equal(serverView.has_authorization, true);
  assert(!('authorization' in serverView) && !('sealed_authorization' in serverView));
  assert(!JSON.stringify(serverView).includes(authorization), 'API never returns upstream credential');
  const database = join(home, '.legos/legos-rs.db');
  assert(!readFileSync(database).includes(authorization), 'database contains no plaintext credential');
  const wal = `${database}-wal`;
  if (existsSync(wal)) assert(!readFileSync(wal).includes(authorization), 'WAL contains no plaintext credential');
  const stdio = await api('/mcp-servers', 'POST', {
    name: 'Local Filesystem', transport: 'stdio', endpoint: `/usr/bin/touch ${sentinel}`, enabled: true,
  });
  const version = await api(`/skills/${skill.slug}`, 'PUT', { files: { 'SKILL.md': skill.content } });
  const { files } = await api(`/skills/${skill.slug}/versions/${version.hash}/files`);
  const syncPath = (server, harness) => `/mcp-servers/${server.id}/sync/${harness}`;
  const key = `studio-${grafana.id}`;

  browser = await chromium.launch({ channel: 'chrome', headless: true });
  const context = await browser.newContext({ viewport: { width: 1440, height: 960 }, colorScheme: 'light' });
  const page = await context.newPage();
  await page.addInitScript(({ origin, token, deviceId }) => {
    sessionStorage.setItem('legos.pairing', JSON.stringify({ origin, token, deviceId }));
  }, { origin, token, deviceId: device.id });
  await openSettings(page, webOrigin);

  let scans = 0;
  let polls = 0;
  page.on('request', (req) => {
    if (req.url().endsWith('/api/v1/harness/found')) scans++;
    if (req.url().endsWith('/api/v1/gateway')) polls++;
  });
  const found = page.getByRole('region', { name: /^On this (computer|server)$/ });
  const failure = found.getByRole('alert').filter({ hasText: 'Could not scan harnesses.' });
  const recovered = async () => {
    await failure.waitFor({ state: 'hidden' });
    await found.getByRole('button', { name: 'Retry scan', exact: true }).waitFor({ state: 'detached' });
    await found.getByRole('status').getByText('Scanning harnesses…').waitFor({ state: 'hidden' });
  };
  const fail = async () => {
    const intact = readFileSync(claudeConfig, 'utf8');
    writeFileSync(claudeConfig, '{');
    await namedButton(found, 'Scan again').click();
    await failure.waitFor();
    await found.getByText('Last successful scan:', { exact: false }).waitFor();
    return () => writeFileSync(claudeConfig, intact);
  };
  for (const [view, open] of [
    ['Apps & MCP', async () => {
      await selectSection(page, 'Apps & MCP');
      await page.getByRole('button', { name: /^On this (computer|server)$/ }).click();
    }],
    ['Skills', async () => {
      await selectSection(page, 'Skills');
      await namedButton(page, 'Add skill').click();
      await page.getByRole('button', { name: /^Find on this/ }).click();
    }],
  ]) {
    await open();
    await found.getByText('personal', { exact: true }).first().waitFor();
    await recovered();
    await delay(1000);
    const [scansBefore, pollsBefore] = [scans, polls];
    const idleMs = 10_000;
    await delay(idleMs);
    assert.equal(scans - scansBefore, 0, `${view} must not scan while idle`);
    assert(polls - pollsBefore >= 3, `${view} idle window must cover the gateway polls`);
    pass(`${view} idle ${idleMs / 1000}s: ${scans - scansBefore} discovery requests, ${polls - pollsBefore} gateway polls`);

    let restore = await fail();
    restore();
    let before = scans;
    let started = performance.now();
    await namedButton(found, 'Retry scan').click();
    await recovered();
    let elapsed = Math.round(performance.now() - started);
    assert.equal(scans - before, 1);
    pass(`${view} manual retry recovered in ${elapsed}ms with ${scans - before} discovery request`);

    restore = await fail();
    const stopped = once(daemon, 'exit');
    daemon.kill();
    await stopped;
    restore();
    before = scans;
    await delay(1000);
    assert.equal(scans, before, `${view} must not scan while disconnected`);
    await failure.waitFor();
    daemon = startDaemon();
    await ready(`${origin}/api/v1/health`);
    started = performance.now();
    await recovered();
    elapsed = Math.round(performance.now() - started);
    assert(scans > before);
    pass(`${view} reconnect recovered ${elapsed}ms after the node was healthy with ${scans - before} discovery request(s)`);
  }
  await openSettings(page, webOrigin);

  await openManagedApps(page);
  await openAppDetail(page, stdio.name, 'Harness sync');
  const stdioAssignment = namedButton(harnessGroup(page, stdio.name), 'Install in Claude');
  await stdioAssignment.waitFor();
  assert.equal(await stdioAssignment.isDisabled(), true);
  await namedButton(page, 'Back to Apps & MCP').click();
  await openAppDetail(page, grafana.name, 'Harness sync');
  const group = harnessGroup(page, grafana.name);
  const claudeAssignment = namedButton(group, 'Install in Claude');
  await waitStatus(group, 'Off');
  await changeHarness(group, 'Install in Claude', true);
  assert.deepEqual(config().mcpServers, { personal: foreign }, 'Cancel leaves all entries untouched');
  await group.getByText('OpenCode, Kimi and Copilot support discovery only.', { exact: false }).waitFor();
  saveConfig({ ...config(), mcpServers: { ...config().mcpServers, [key]: foreign } });
  const [collision] = await Promise.all([
    page.waitForResponse((res) => res.request().method() === 'PUT' && res.url().endsWith(syncPath(grafana, 'claude'))),
    changeHarness(group, 'Install in Claude'),
  ]);
  assert.equal(collision.status(), 409);
  await group.getByRole('alert').waitFor();
  assert.deepEqual(config().mcpServers, { personal: foreign, [key]: foreign }, 'A foreign destination entry survives the conflict');
  await namedButton(group, 'Cancel').click();
  saveConfig({ ...config(), mcpServers: { personal: foreign } });
  pass('cancel and conflicting install preserve the harness configuration');

  await api(syncPath(stdio, 'claude'), 'PUT', { enabled: true }, 'refused');
  assert.equal(existsSync(sentinel), false);
  assert.deepEqual(config().mcpServers, { personal: foreign });

  const gateway = await api('/gateway');
  assert.equal(gateway.servers[grafana.id].length, 5);
  assert(!gateway.servers[grafana.id].some((item) => item.status === 'unsupported'), 'every listed harness is verified');
  await api(syncPath(grafana, 'unknown'), 'PUT', { enabled: true }, 'refused');
  assert.deepEqual(config().mcpServers, { personal: foreign });
  pass('unconfirmed stdio and unknown harnesses refuse writes');

  const agyConfig = join(home, '.gemini/config/mcp_config.json');
  await changeHarness(group, 'Install in Antigravity');
  await waitStatus(group, 'Synced', 'Antigravity');
  const agyEntry = JSON.parse(readFileSync(agyConfig, 'utf8')).mcpServers[key];
  assert.equal(agyEntry.command, realpathSync(studio));
  assert.deepEqual(agyEntry.args, ['mcp-proxy', grafana.id]);
  assert.equal(agyEntry.disabled, false);
  assert.equal(agyEntry.env.STUDIO_MCP_HARNESS, 'antigravity');
  assert(!readFileSync(agyConfig, 'utf8').includes(authorization), 'no upstream credential in Antigravity config');
  assert.deepEqual(config().mcpServers, { personal: foreign }, 'Claude config untouched');
  await changeHarness(group, 'Remove from Antigravity');
  await waitStatus(group, 'Off', 'Antigravity');
  assert.equal(JSON.parse(readFileSync(agyConfig, 'utf8')).mcpServers[key], undefined);
  pass('Antigravity ON writes only the Studio proxy entry and OFF removes it');

  await claudeAssignment.focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  assert(await claudeAssignment.evaluate((toggle) => toggle.matches(':focus-visible')
    && getComputedStyle(toggle).outlineStyle !== 'none'), 'assignment chip has visible keyboard focus');
  await page.keyboard.press('Space');
  await namedButton(group.getByRole('region', { name: 'Install in Claude', exact: true }), 'Confirm').click();
  await waitStatus(group, 'Synced');
  await waitStatus(group, 'Off', 'Codex');
  const { mcpServers } = config();
  const entry = mcpServers[key];
  assert.equal(entry.command, realpathSync(studio));
  assert.deepEqual(entry.args, ['mcp-proxy', grafana.id]);
  assert.deepEqual(mcpServers.personal, foreign);
  assert.equal(Object.keys(mcpServers).length, 2);
  assert(!JSON.stringify(entry).includes(grafana.endpoint), 'no upstream endpoint in harness config');
  assert(!readFileSync(claudeConfig, 'utf8').includes(authorization), 'no upstream credential in harness config');
  assert.deepEqual(Object.keys(entry.env).sort(),
    ['STUDIO_MCP_DATA', 'STUDIO_MCP_HARNESS', 'STUDIO_MCP_OWNER', 'STUDIO_MCP_PORT']);

  async function runClaude() {
    const run = promisify(execFile)(resolve(claude), [
      '--print', '--no-session-persistence', '--allowedTools', `mcp__${key}__query_metrics`,
      '--', 'Call the query_metrics fixture.',
    ], {
      cwd: temp,
      env: {
        ...env,
        ANTHROPIC_BASE_URL: `http://127.0.0.1:${upstreamPort}`,
        ANTHROPIC_API_KEY: 'loopback-fixture',
        ENABLE_TOOL_SEARCH: 'false',
      },
      timeout: 30000,
    });
    run.child.stdin.end();
    return (await run).stdout.trim();
  }
  if (claude) {
    assert.equal(await runClaude(), 'fixture: 42');
    pass('standalone Claude session called the installed tool with a loopback model fixture');
  }
  const changed = config();
  changed.mcpServers[key].command = '/usr/bin/false';
  saveConfig(changed);
  const beforeRestart = readFileSync(claudeConfig, 'utf8');
  const exited = once(daemon, 'exit');
  daemon.kill();
  await exited;
  daemon = startDaemon();
  await ready(`${origin}/api/v1/health`);
  assert.equal(readFileSync(claudeConfig, 'utf8'), beforeRestart, 'Startup preserves the edited entry for explicit review');
  await waitStatus(group, 'Drift · managed entry changed');
  assert(await namedButton(group, 'Re-sync Claude').isEnabled(), 'enabled drift still offers Re-sync');
  assert(await namedButton(group, 'Remove from Claude').isEnabled({ timeout: 2000 }), 'enabled drift offers direct Remove');
  await changeHarness(group, 'Re-sync Claude');
  await waitStatus(group, 'Synced');
  assert.deepEqual(config().mcpServers[key], entry);
  pass('restart preserves drift and explicit Re-sync restores only the managed entry');
  const proxy = openProxy(entry);
  assert((await proxy.call('initialize', initParams)).result?.capabilities.tools);
  proxy.notify('notifications/initialized');
  assert.equal((await proxy.call('tools/list')).result.tools[0].name, 'query_metrics');
  assert.equal((await proxy.call('tools/call', { name: 'query_metrics', arguments: {} })).result.content[0].text, 'fixture: 42');
  const allowedCalls = claude ? 2 : 1;
  assert.equal(toolCalls, allowedCalls);
  pass('external MCP client listed and called the Grafana fixture through the installed entry');

  await namedButton(page, 'Connection').click();
  await namedButton(page, 'Test connection').click();
  await page.getByText('query_metrics', { exact: true }).waitFor();
  await namedButton(page, 'Agent access').click();
  const grant = page.getByLabel('Studio grant for Rhea', { exact: true });
  const policy = page.getByLabel('Tools for Rhea', { exact: true });
  const patch = (action) => Promise.all([
    page.waitForRequest((req) => req.method() === 'PATCH' && req.url().endsWith(`/mcp-servers/${grafana.id}`)),
    action(),
  ]).then(([req]) => req.postDataJSON());
  assert.equal((await patch(() => grant.selectOption('exclude'))).scope.agents[rhea.id], 'exclude');
  await page.getByText('Excluded from Studio sessions', { exact: true }).waitFor();
  assert.deepEqual((await patch(() => grant.selectOption('default'))).scope.agents, {});
  assert.deepEqual((await patch(() => policy.selectOption('none'))).tools_allowed[rhea.id], []);
  await page.getByText('No tools via Studio', { exact: true }).waitFor();
  await policy.selectOption('some');
  await namedButton(page, 'Save tools').click();
  await page.getByText('1 selected tool via Studio', { exact: true }).waitFor();
  await namedButton(page, 'View Rhea’s tools').click();
  const agentTools = page.getByRole('dialog', { name: 'Rhea settings' });
  const selectedApp = agentTools.getByRole('region', { name: grafana.name, exact: true });
  await selectedApp.getByText('1 selected tool', { exact: true }).waitFor();
  await selectedApp.getByText('query_metrics', { exact: true }).waitFor();
  await namedButton(agentTools, 'Manage Grafana Telemetry in Studio').click();
  await agentTools.waitFor({ state: 'hidden' });
  assert.equal(await policy.inputValue(), 'some');
  pass('Rhea and Studio agree on the selected Grafana tool');
  assert.equal((await patch(() => policy.selectOption('all'))).tools_allowed[rhea.id], 'all');
  pass('explicit exclusion and restore default differ, with all, selected and zero tool grants');
  await namedButton(page, 'Harness sync').click();


  const proto = await context.newPage();
  await proto.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
  await openSettings(proto, protoOrigin);
  const comparison = await browser.newPage({ viewport: { width: 2888, height: 1000 } });
  await openManagedApps(proto);
  await openAppDetail(proto, grafana.name, 'Harness sync');
  await compare(comparison, proto, page, 'mcp', 'light');

  await selectSection(page, 'Skills');
  await selectSection(proto, 'Skills');
  await exerciseSkillLibrary({ page, api, temp, pass });
  const skillRow = page.getByRole('button', { name: new RegExp(`^${skill.name},`) });
  await skillRow.click();
  const skillGroup = harnessGroup(page, skill.name);
  await changeHarness(skillGroup, 'Install in Claude');
  await waitStatus(skillGroup, 'Synced');
  const installedSkill = join(home, '.claude/skills', skill.slug, 'SKILL.md');
  assert.equal(readFileSync(installedSkill, 'utf8'), files['SKILL.md']);
  writeFileSync(installedSkill, 'Edited outside Studio\n');
  await waitStatus(skillGroup, 'Drift · managed entry changed');
  await changeHarness(skillGroup, 'Re-sync Claude');
  await waitStatus(skillGroup, 'Synced');
  assert.equal(readFileSync(installedSkill, 'utf8'), files['SKILL.md']);
  await checkChipContrast(page);
  await namedButton(page, 'Back to skills').click();
  await compare(comparison, proto, page, 'skills', 'light');

  for (const target of [page, proto]) {
    await selectSection(target, 'General');
    await target.getByRole('group', { name: 'Appearance' }).getByRole('button', { name: 'Dark', exact: true }).click();
    await selectSection(target, 'Skills');
  }
  await compare(comparison, proto, page, 'skills', 'dark');
  await skillRow.click();
  await waitStatus(skillGroup, 'Synced');
  await checkChipContrast(page);
  await changeHarness(skillGroup, 'Remove from Claude');
  await waitStatus(skillGroup, 'Off');
  assert.equal(existsSync(installedSkill), false);
  assert.equal(readFileSync(personalSkill, 'utf8'), 'Personal skill\n');
  pass('skill ON, drift, Re-sync and OFF preserve the unrelated skill');

  const sharedSkill = join(home, '.gemini/skills', skill.slug, 'SKILL.md');
  const sharedPath = (harness) => `/skills/${skill.slug}/sync/${harness}`;
  await api(sharedPath('gemini'), 'PUT', { enabled: true });
  await api(sharedPath('antigravity'), 'PUT', { enabled: true });
  assert.equal(readFileSync(sharedSkill, 'utf8'), files['SKILL.md']);
  assert(!existsSync(join(home, '.gemini/config/skills')), 'Antigravity uses Gemini skills directory');
  await api(sharedPath('gemini'), 'PUT', { enabled: false });
  assert.equal(readFileSync(sharedSkill, 'utf8'), files['SKILL.md'], 'Antigravity keeps the shared copy');
  assert.equal((await api('/gateway')).skills[skill.slug].find((item) => item.harness === 'antigravity').status, 'synced');
  await api(sharedPath('antigravity'), 'PUT', { enabled: false });
  assert.equal(existsSync(sharedSkill), false);
  pass('Gemini and Antigravity share one skill copy that stays until both are OFF');

  await openManagedApps(page);
  await openManagedApps(proto);
  await openAppDetail(proto, grafana.name, 'Harness sync');
  await openAppDetail(page, grafana.name, 'Harness sync');
  const removed = config();
  delete removed.mcpServers[key];
  saveConfig(removed);
  await waitStatus(group, 'Drift · managed entry changed');
  await compare(comparison, proto, page, 'mcp', 'dark');
  pass('captured four side-by-side Settings comparisons in light and dark');
  await changeHarness(group, 'Remove from Claude', true);
  await waitStatus(group, 'Drift · managed entry changed');
  const [removal] = await Promise.all([
    page.waitForRequest((req) => req.method() === 'PUT' && req.url().endsWith(syncPath(grafana, 'claude'))),
    changeHarness(group, 'Remove from Claude'),
  ]);
  assert.deepEqual(removal.postDataJSON(), { enabled: false });
  await waitStatus(group, 'Off');
  assert.deepEqual(config().mcpServers, { personal: foreign });
  assert((await proxy.call('tools/call', { name: 'query_metrics', arguments: {} })).error,
    'already-running external clients must be refused after OFF');
  if (claude) assert.equal(await runClaude(), 'fixture unavailable', 'new Claude session cannot discover the removed entry');
  assert.equal(toolCalls, allowedCalls, 'revoked call never reached upstream');
  const audit = await api(`/activity?action=mcp_server.proxy_call&entity_id=${grafana.id}`);
  assert.deepEqual(audit.items.filter((item) => item.data.method === 'tools/call').map((item) => item.data.allowed),
    [...Array(allowedCalls).fill(true), false]);
  assert(!JSON.stringify(audit).includes(authorization), 'activity contains no upstream secret');
  proxy.close();
  await changeHarness(group, 'Install in Claude');
  await waitStatus(group, 'Synced');
  await api(`/mcp-servers/${grafana.id}`, 'DELETE');
  assert.deepEqual(config().mcpServers, { personal: foreign });
  assert.equal(config().numStartups >= 3, true);
  pass('OFF revokes the running proxy, activity records both attempts, and delete preserves unrelated config');

  const offlineServer = await api('/mcp-servers', 'POST', {
    name: 'Offline fixture', transport: grafana.transport, endpoint: grafana.endpoint, enabled: true, authorization,
  });
  const offlinePath = syncPath(offlineServer, 'claude');
  const offlineKey = `studio-${offlineServer.id}`;
  await api(offlinePath, 'PUT', { enabled: true });
  await openManagedApps(page);
  await openAppDetail(page, offlineServer.name);
  await namedButton(page, 'Pause').click();
  await namedButton(page, 'Confirm change').click();
  await namedButton(page, 'Resume').waitFor();
  const offlineGroup = harnessGroup(page, offlineServer.name);
  const driftedConfig = config();
  delete driftedConfig.mcpServers[offlineKey];
  saveConfig(driftedConfig);
  await namedButton(page, 'Harness sync').click();
  await waitStatus(offlineGroup, 'Drift · managed entry changed');
  assert(await namedButton(offlineGroup, 'Re-sync Claude').isDisabled(), 'paused connection blocks Re-sync');
  assert(await namedButton(offlineGroup, 'Remove from Claude').isEnabled(), 'paused connection allows direct Remove');
  const [pausedRemoval] = await Promise.all([
    page.waitForRequest((req) => req.method() === 'PUT' && req.url().endsWith(offlinePath)),
    changeHarness(offlineGroup, 'Remove from Claude'),
  ]);
  assert.deepEqual(pausedRemoval.postDataJSON(), { enabled: false });
  await waitStatus(offlineGroup, 'Off');
  pass('paused connection allows guarded removal of an enabled drifted installation');

  await namedButton(page, 'Connection').click();
  await namedButton(page, 'Resume').click();
  await namedButton(page, 'Confirm change').click();
  await namedButton(page, 'Pause').waitFor();
  await api(offlinePath, 'PUT', { enabled: true });
  const validConfig = config();
  const running = openProxy(validConfig.mcpServers[offlineKey]);
  assert((await running.call('initialize', initParams)).result?.capabilities.tools);
  running.notify('notifications/initialized');
  assert.equal((await running.call('tools/list')).result.tools[0].name, 'query_metrics');

  writeFileSync(claudeConfig, '{');
  const failedOff = await request(offlinePath, 'PUT', { enabled: false }, token);
  assert.equal(failedOff.status, 409);
  assert.match((await failedOff.json()).detail, /Server disabled for this harness\. Config cleanup failed:/);
  const pending = (await api('/gateway')).servers[offlineServer.id].find((item) => item.harness === 'claude');
  assert.deepEqual(pending, { harness: 'claude', enabled: false, status: 'drift' });
  assert((await running.call('tools/call', { name: 'query_metrics', arguments: {} })).error);
  assert.equal(toolCalls, allowedCalls, 'config cleanup failure does not keep the revoked upstream active');
  running.close();

  saveConfig(validConfig);
  await openSettings(page, webOrigin);
  await openManagedApps(page);
  await openAppDetail(page, offlineServer.name, 'Harness sync');
  await waitStatus(offlineGroup, 'Drift · cleanup pending');
  const [cleanup] = await Promise.all([
    page.waitForRequest((req) => req.method() === 'PUT' && req.url().endsWith(offlinePath)),
    changeHarness(offlineGroup, 'Retry cleanup in Claude'),
  ]);
  assert.deepEqual(cleanup.postDataJSON(), { enabled: false });
  await waitStatus(offlineGroup, 'Off');
  assert.deepEqual(config().mcpServers, { personal: foreign });
  pass('OFF revokes access despite malformed config and Retry cleanup keeps it off');

  await api(offlinePath, 'PUT', { enabled: true });
  const offline = openProxy(config().mcpServers[offlineKey]);
  const daemonStopped = once(daemon, 'exit');
  daemon.kill();
  await daemonStopped;
  const unavailable = await offline.call('initialize', initParams);
  assert.match(unavailable.error?.message || '', /unavailable/i);
  assert(config().mcpServers[offlineKey], 'entry remains discoverable while daemon is stopped');
  offline.close();
  pass('stopped node leaves the server configured and reports unavailable');
} finally {
  await browser?.close();
  children.forEach((child) => child.kill());
  upstream.close();
  rmSync(temp, { recursive: true, force: true });
}
