#!/usr/bin/env node
// Chat renderer, composer list/backtick edits, changed-files card and cd-prefix hiding in a worktree session (light and dark screenshots).
// Usage: node e2e/chat-render-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine [--shots e2e/screenshots]
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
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
const shots = resolve(arg('shots', 'e2e/screenshots'));
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-chat-render-'));
const repo = join(dir, 'payments-api');
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin')); mkdirSync(repo);
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(repo, 'README.md'), '# Payments API\n');
const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: repo, encoding: 'utf8' });
git('init', '-b', 'main'); git('add', '.'); git('commit', '-m', 'Initial');

const reply = [
  'Done:', '',
  '1. step one', '   - nested a', '   ```bash', '   ls -la', '   ```', '2. step two', '',
  '**Amf-prod already moved it to kubedns:** `http://svc:80/x` ([docs](https://example.com)).',
  'second line with `code`',
].join('\n');
writeFileSync(join(dir, 'turns.json'), JSON.stringify({
  Rhea: [[
    { tool: { sessionUpdate: 'tool_call', toolCallId: 't1', kind: 'execute', title: 'cd /tmp/.legos/worktrees/wt_01ABCDEF; ls', status: 'completed' } },
    { tool: { sessionUpdate: 'tool_call', toolCallId: 't2', kind: 'execute', title: 'cd ~ && rm -rf build', status: 'completed' } },
    { write: { path: 'notes.md', content: 'hello\nworld\n' } },
    { text: reply },
  ], [
    { write: { path: 'second.md', content: 'again\n' } },
    { text: 'Second turn done.' },
  ]],
}));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'), NO_PROXY: '127.0.0.1,localhost' };

const daemonPort = await freePort();
const webPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
];
process.on('exit', () => procs.forEach((p) => p.kill()));
for (const url of [`http://127.0.0.1:${daemonPort}/api/v1/health`, `http://127.0.0.1:${webPort}/`]) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) break; } catch { /* not up yet */ }
    assert(i < 100, `${url} did not start`);
    await sleep(100);
  }
}

const origin = `http://127.0.0.1:${daemonPort}`;
let token = '';
const api = async (path, method = 'GET', body) => {
  const response = await fetch(`${origin}/api/v1${path}`, { method, body: body && JSON.stringify(body),
    headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) } });
  const data = await response.json().catch(() => null);
  assert(response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
  return data;
};
const paired = await api('/pair', 'POST', { code, device_name: 'Render UI', platform: 'macos' });
token = paired.token;
const space = (await api('/spaces', 'POST', { name: 'Payments' })).id;
const lead = (await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [space] })).id;
await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: space });
const source = await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'payments-api', path: repo });
await api(`/spaces/${space}/sessions`, 'POST', { mode: 'branch', source_id: source.id, branch: 'session/render', title: 'Render check', lead_agent_id: lead });

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value), [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  const page = await context.newPage();
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await page.getByText('Render check').first().click();
  const composer = page.getByRole('textbox', { name: 'Message' });
  const put = async (text) => { await composer.press('Meta+a'); await composer.press('Backspace'); if (text) await composer.fill(text); };

  await put('- one');
  await composer.press('Shift+Enter');
  assert.equal(await composer.getAttribute('data-value'), '- one\n- ');
  await composer.type('two');
  await composer.press('Shift+Enter');
  await composer.press('Shift+Enter');
  assert.equal(await composer.getAttribute('data-value'), '- one\n- two\n', 'Shift+Enter on an empty item removes the marker');
  await put('1. a');
  await composer.press('Shift+Enter');
  assert.equal(await composer.getAttribute('data-value'), '1. a\n2. ');
  await put('use foo here');
  await composer.press('Home');
  for (let i = 0; i < 4; i++) await composer.press('ArrowRight');
  for (let i = 0; i < 3; i++) await composer.press('Shift+ArrowRight');
  await page.keyboard.press('Backquote');
  assert.equal(await composer.getAttribute('data-value'), 'use `foo` here');
  await composer.press('Meta+z');
  assert.equal(await composer.getAttribute('data-value'), 'use foo here', 'undo reverts the wrap');
  await put('- one\n- two\n1. a\n`code` and **bold**\n```\nfence\n```');
  const live = page.locator('.composer-editor');
  assert.deepEqual(await live.locator('.cm-marker').allInnerTexts(), ['•', '•', '1.'], 'list markers render as bullets and numbers while typing');
  assert.equal(await live.locator('.cm-code').innerText(), '`code`');
  assert.equal(await live.locator('.cm-bold').count(), 1);
  assert.equal(await live.locator('.cm-fence').count(), 3);
  await page.screenshot({ path: join(shots, 'chat-composer-live.png'), clip: { x: 300, y: 560, width: 1000, height: 340 } });
  step('composer renders bullets, numbers, inline code, bold and fences live while typing');
  await put('');
  step('composer: Shift+Enter continues bullets and numbers, removes an empty marker; backtick wraps a selection and undo works');

  await put('Please write notes\n- a\n- b\n\n`x` and *y*');
  await page.getByRole('button', { name: 'Send message' }).click();
  const agent = page.locator('.agent-message .markdown').last();
  await agent.locator('ol > li > ul > li', { hasText: 'nested a' }).waitFor({ timeout: 30000 });
  await agent.locator('ol > li > figure code', { hasText: 'ls -la' }).waitFor();
  assert.equal(await agent.locator('strong').count(), 1);
  assert.equal(await agent.locator('a[href="https://example.com"]').count(), 1);
  const user = page.locator('.user-message .markdown').last();
  assert.equal(await user.locator('ul > li').count(), 2);
  assert.equal(await user.locator('em').innerText(), 'y');
  step('agent reply renders nested list, fence inside a list item, bold, code and link; user message renders its list and inline markup');

  const before = await agent.innerText();
  for (let i = 0; i < 3; i++) await agent.getByText('already moved it to kubedns').dblclick();
  assert.equal(await agent.innerText(), before, 'double-click re-renders must not change the text');
  assert.equal(await agent.locator('strong').count(), 1);
  step('double-clicking message text does not duplicate bold spans');

  const group = page.locator('.tool-group-toggle').last();
  await group.click();
  await page.locator('.tool-step-title', { hasText: /^ls$/ }).waitFor();
  await page.locator('.tool-step-title', { hasText: 'cd ~ && rm -rf build' }).waitFor();
  step('cd to the session worktree is hidden in tool steps; any other cd stays visible');

  const card = page.getByRole('region', { name: 'Changed files' });
  await card.getByText('1 changed file this turn').waitFor({ timeout: 15000 });
  await card.getByRole('button', { name: /notes\.md/ }).click();
  await card.getByText('hello').first().waitFor();
  step('changed-files card lists notes.md and expands its diff');

  await put('Now one more file: src/*.ts and 2*3*4\n>= 5 fails\n\n- p\n\n- q');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.getByText('Second turn done.').waitFor({ timeout: 30000 });
  await card.getByRole('button', { name: /second\.md/ }).waitFor({ timeout: 15000 });
  await card.getByText('1 changed file this turn').waitFor();
  assert.equal(await card.getByRole('button', { name: /notes\.md/ }).count(), 0, 'the card shows only what the last turn changed');
  const second = page.locator('.user-message .markdown').last();
  assert.equal(await second.locator('em, blockquote').count(), 0, 'globs and >= are plain text');
  assert.equal(await second.locator('ul').count(), 1, 'a blank line between items keeps one list');
  assert.equal(await second.locator('ul > li').count(), 2);
  step('changed-files card after a second turn shows only that turn\'s file; globs and >= stay plain, a loose list stays one list');

  await put('x'.repeat(19_999));
  await composer.press('End');
  await page.keyboard.insertText('abc');
  let full = await composer.getAttribute('data-value');
  assert.equal(full.length, 20_000, 'a paste over the limit is cut to the limit');
  assert.equal(full.slice(-2), 'xa', 'the cut takes the end of the pasted text, not existing text');
  await composer.press('Backspace');
  full = await composer.getAttribute('data-value');
  assert.equal(full.length, 19_999, 'the cursor sits after the cut paste, so Backspace removes the pasted character');
  assert.equal(full.slice(-1), 'x');
  await page.keyboard.insertText('a');
  await composer.press('Home');
  await page.keyboard.type('Z');
  full = await composer.getAttribute('data-value');
  assert.equal(full.length, 20_000, 'typing at the limit adds nothing');
  assert.equal(full.slice(0, 3), 'xxx', 'typing at the limit does not delete the tail either');
  for (let i = 0; i < 3; i++) await composer.press('Shift+ArrowRight');
  await page.keyboard.press('Backquote');
  full = await composer.getAttribute('data-value');
  assert.equal(full.length, 20_000, 'wrapping a selection at the limit changes nothing');
  assert.equal(full.slice(0, 3), 'xxx', 'wrapping a selection at the limit keeps the selected text');
  step('composer cuts a paste to 20,000 characters without dropping existing text, and a wrap that would overflow does nothing');

  await put('sent with ctrl enter');
  await composer.press('Control+Enter');
  await page.locator('.user-message', { hasText: 'sent with ctrl enter' }).waitFor({ timeout: 15000 });
  step('Ctrl+Enter sends from the composer');

  await page.evaluate(() => document.documentElement.classList.add('mac-app', 'mac-fullscreen'));
  const sidebarToggle = page.getByRole('button', { name: 'Toggle sidebar' });
  for (const pinned of [true, false]) {
    await page.evaluate((value) => { if (document.querySelector('.studio-rail-zone').dataset.pinned !== String(value)) document.querySelector('.studio-rail-grip').click(); }, pinned);
    await sleep(300);
    const title = await page.locator('.sidebar-cluster > :first-child > span').first().boundingBox();
    assert(title && title.x >= 0 && title.x < 24, `fullscreen title sits in the window corner with the rail ${pinned ? 'pinned' : 'hidden'} (x=${title?.x})`);
    const box = await sidebarToggle.boundingBox();
    assert(box && box.x >= 0 && box.x < 160, `fullscreen sidebar toggle stays on screen with the rail ${pinned ? 'pinned' : 'hidden'} (x=${box?.x})`);
  }
  await page.evaluate(() => { if (document.querySelector('.studio-rail-zone').dataset.pinned !== 'true') document.querySelector('.studio-rail-grip').click(); document.documentElement.classList.remove('mac-app', 'mac-fullscreen'); });
  step('fullscreen header keeps the sidebar toggle on screen with the rail pinned or hidden');

  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => { localStorage.setItem('legos.theme', value); document.documentElement.classList.toggle('dark', value === 'dark'); }, theme);
    await sleep(200);
    await page.screenshot({ path: join(shots, `chat-render-${theme}.png`) });
  }
} catch (err) {
  failed = true;
  console.error(err);
} finally {
  await browser.close();
  procs.forEach((p) => p.kill());
}
process.exit(failed ? 1 : 0);
