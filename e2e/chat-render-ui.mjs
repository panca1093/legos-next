#!/usr/bin/env node
// Chat renderer, composer list/backtick edits, changed-files card and cd-prefix hiding in a worktree session (light and dark screenshots).
// Usage: node e2e/chat-render-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots]
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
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

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`PASS ${text}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-chat-render-'));
const repo = join(dir, 'payments-api');
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin')); mkdirSync(repo);
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(repo, 'README.md'), '# Payments API\n');
writeFileSync(join(repo, 'config.uat.yaml'), Array.from({ length: 80 }, (_, i) => `key_${i + 1}: value`).join('\n') + '\n');
mkdirSync(join(repo, 'app/(auth)'), { recursive: true });
writeFileSync(join(repo, 'app/(auth)/page.tsx'), 'one\ntwo\nthree\n');
const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: repo, encoding: 'utf8' });
git('init', '-b', 'main'); git('add', '.'); git('commit', '-m', 'Initial');

const reply = [
  'Done:', '',
  '1. step one', '   - nested a', '   ```bash', '   ls -la', `   echo ${'wide '.repeat(80)}`, '   ```', '2. step two', '',
  `   | ${Array.from({ length: 12 }, (_, i) => `wide_column_${i}`).join(' | ')} |`, `   |${'---|'.repeat(12)}`, `   |${' x |'.repeat(12)}`, '',
  '> ```bash', `> echo ${'wide '.repeat(80)}`, '> ```', '',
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
  ], [{ text: 'Third turn done.' }], [{ sleep_ms: 30_000 }, { text: 'Never reached.' }]],
  Kai: [[{ sleep_ms: 30_000 }, { text: 'Never reached.' }]],
}));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'), NO_PROXY: '127.0.0.1,localhost' };

const daemonPort = await freePort();
const webPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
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
const kai = (await api('/agents', 'POST', { name: 'Kai', role: 'Reviewer', engine_id: 'eng_codex', space_ids: [space] })).id;
const source = await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'payments-api', path: repo });
const session = await api(`/spaces/${space}/sessions`, 'POST', { mode: 'branch', source_id: source.id, branch: 'session/render', title: 'Render check', lead_agent_id: lead });
// The worktree path exists only now, so the reply that links to it is added here.
const tree = (await api(`/spaces/${space}/tree`)).repos.flatMap((item) => item.worktrees).find((item) => item.id === session.worktree_id);
const turns = JSON.parse(readFileSync(join(dir, 'turns.json'), 'utf8'));
turns.Rhea[2][0].text = ['Third turn done.', '', '| File | host | port | db_name |', '|---|---|---|---|',
  `| [config.uat.yaml](file://${tree.path}/config.uat.yaml#L60-L65) | \`a-uat-pgbouncer.uat.example.com\` | \`6432\` | \`loan_state_machine\` |`,
  `| [README.md:1](${tree.path}/README.md:1) | \`""\` | \`""\` | \`""\` |`,
  '| [other.yaml](file:///elsewhere/other.yaml#L3) | `""` | `""` | `""` |', '',
  `Sign-in is in [page.tsx](${tree.path}/app/(auth)/page.tsx:3), setup in [README](${tree.path}/README.md#setup), keys in [${tree.path}/config.uat.yaml](${tree.path}/config.uat.yaml).`, '',
  `The route is [GET](/api/users), handled in [/api/users](${tree.path}/README.md:1).`].join('\n');
writeFileSync(join(dir, 'turns.json'), JSON.stringify(turns));

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ['clipboard-read', 'clipboard-write'] });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value), [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  const page = await context.newPage();
  let streamLag = 0;
  await page.routeWebSocket(/\/stream/, (socket) => {
    const server = socket.connectToServer();
    server.onMessage((frame) => { if (streamLag) setTimeout(() => socket.send(frame), streamLag); else socket.send(frame); });
  });
  // The first diff is what the changed-files card compares with; here it arrives only after the first turn.
  let releaseFirstDiff;
  const firstTurnDone = new Promise((done) => { releaseFirstDiff = done; });
  await page.route(/\/worktrees\/[^/]+\/diff$/, async (route) => {
    const response = await route.fetch();
    await firstTurnDone;
    await route.fulfill({ response });
  }, { times: 1 });
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await page.getByText('Render check').first().click();
  const composer = page.getByRole('textbox', { name: 'Message' });
  const put = async (text) => { await composer.press('ControlOrMeta+a'); await composer.press('Backspace'); if (text) await composer.fill(text); };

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
  await composer.press('ControlOrMeta+z');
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

  const scrolls = (locator) => locator.evaluate((element) => element.scrollWidth > element.clientWidth);
  const desktop = page.viewportSize();
  for (const [name, size] of [['desktop', desktop], ['phone', { width: 390, height: 844 }]]) {
    await page.setViewportSize(size);
    await agent.waitFor();
    assert.deepEqual({
      code: await scrolls(agent.locator('ol > li > figure pre')),
      table: await scrolls(agent.locator('ol > li > .md-table')),
      quote: await scrolls(agent.locator('blockquote pre')),
      chat: await scrolls(page.locator('.chat-scroll')),
    }, { code: true, table: true, quote: true, chat: false }, `${name}: wide content scrolls in its own box, the chat does not`);
    await agent.scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(shots, `chat-wide-${name}.png`) });
  }
  await page.setViewportSize(desktop);
  step('wide code and tables in a list, and code in a quote, scroll in their own box and do not widen the message, on desktop and phone');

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
  releaseFirstDiff();
  await card.getByText('1 changed file this turn').waitFor({ timeout: 15000 });
  await card.getByRole('button', { name: /notes\.md/ }).click();
  await card.getByText('hello').first().waitFor();
  step('changed-files card lists notes.md and expands its diff');

  // The page hears late that the agent works, when the file is already written.
  streamLag = 800;
  await put('Now one more file: src/*.ts and 2*3*4\n>= 5 fails\n\n- p\n\n- q');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.getByText('Second turn done.').waitFor({ timeout: 30000 });
  await card.getByRole('button', { name: /second\.md/ }).waitFor({ timeout: 15000 });
  await card.getByText('1 changed file this turn').waitFor();
  await sleep(streamLag);
  streamLag = 0;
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

  await page.getByText('Third turn done.').waitFor({ timeout: 15000 });
  const stop = page.getByRole('button', { name: 'Stop turn' });
  const queue = page.getByRole('button', { name: 'Queue message' });
  const shot = async (name) => {
    for (const theme of ['light', 'dark']) {
      await page.evaluate((value) => document.documentElement.classList.toggle('dark', value === 'dark'), theme);
      await sleep(300);
      await page.locator('.studio-composer').screenshot({ path: join(shots, `composer-${name}-${theme}.png`) });
    }
  };
  await stop.waitFor({ state: 'hidden' });

  const files = page.locator('.md-table').last();
  assert.deepEqual(await files.locator('tbody td:first-child').allInnerTexts(), ['config.uat.yaml:60-65', 'README.md:1', 'other.yaml:3'], 'file links show names and lines, not paths');
  assert.equal(await files.getByRole('button').count(), 2, 'a file outside the workspace is plain text');
  const port = files.locator('tbody code', { hasText: '6432' });
  assert.equal(await port.evaluate((el) => el.getClientRects().length), 1, 'a short value is not split over two lines');
  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => document.documentElement.classList.toggle('dark', value === 'dark'), theme);
    await sleep(200);
    await page.screenshot({ path: join(shots, `chat-file-links-${theme}.png`) });
  }
  await page.evaluate(() => document.documentElement.classList.remove('dark'));
  await files.getByRole('button', { name: 'config.uat.yaml:60-65' }).click();
  await page.getByRole('tab', { name: 'config.uat.yaml', selected: true }).waitFor();
  await page.locator('.cm-activeLine', { hasText: 'key_60: value' }).waitFor();
  // The view scrolls one frame after the line is marked.
  await page.waitForFunction(() => {
    const { top, bottom } = document.querySelector('.cm-activeLine').getBoundingClientRect();
    return top > innerHeight / 4 && bottom < innerHeight * 3 / 4;
  }).catch(() => assert.fail('line 60 is in the middle of the screen'));
  await page.screenshot({ path: join(shots, 'chat-file-open-light.png') });
  await page.getByRole('button', { name: 'Back to session thread' }).click();
  await files.waitFor();
  const prose = page.locator('.agent-message .markdown').last().locator('p');
  assert.equal(await prose.nth(1).innerText(), 'Sign-in is in page.tsx:3, setup in README, keys in config.uat.yaml.');
  assert.equal(await prose.nth(2).innerText(), 'The route is [GET](/api/users), handled in /api/users:1.', 'a route is not taken for a file, nor replaced by one');
  const opened = async (name, tab, line) => {
    const link = prose.nth(1).getByRole('button', { name, exact: true });
    await link.focus();
    await page.keyboard.press('Enter');
    await page.getByRole('tab', { name: tab, selected: true }).waitFor();
    await page.locator('.cm-activeLine', { hasText: line }).waitFor();
    await page.getByRole('button', { name: 'Back to session thread' }).click();
    await files.waitFor();
  };
  await opened('page.tsx:3', 'page.tsx', /^three$/);
  await opened('README', 'README.md', '# Payments API');
  await opened('config.uat.yaml', 'config.uat.yaml', /^key_1: value$/);
  await page.setViewportSize({ width: 390, height: 844 });
  const link = prose.nth(1).getByRole('button').first();
  assert(await link.evaluate((el) => el.getClientRects()[0].height < 30), 'a link inside text keeps the line height on a phone');
  await page.setViewportSize({ width: 1440, height: 900 });
  step('file links show the name and lines and open the file at that line; a file outside the workspace is plain text');

  await put('slow turn');
  await page.getByRole('button', { name: 'Send message' }).click();
  await stop.waitFor({ timeout: 15000 });
  assert.equal(await page.locator('.composer-actions button').count(), 1, 'the composer has one button while a turn runs');
  await shot('stop');
  await put('follow up');
  await queue.waitFor();
  assert.equal(await stop.count(), 0, 'typing turns Stop into Queue');
  await shot('queue');
  await queue.dblclick();
  await page.getByLabel('Queued message', { exact: true }).getByText('follow up').waitFor();
  await sleep(1000);
  assert.equal(await stop.count(), 1, 'a double-click on Queue does not stop the turn');
  await stop.click();
  await page.getByText('Stopped', { exact: true }).waitFor({ timeout: 15000 });
  await page.locator('.user-message', { hasText: 'follow up' }).waitFor({ timeout: 15000 });
  await stop.waitFor({ state: 'hidden', timeout: 15000 });
  const { items } = await api(`/sessions/${session.id}/messages`);
  const at = items.findIndex((m) => m.parts.some((part) => part.text === 'follow up'));
  assert(items.slice(at + 1).some((m) => m.author.kind === 'agent' && m.state === 'completed'), 'the queued message is answered after Stop');
  assert.equal(await page.getByText('Never reached.').count(), 0);
  step('one composer button: Stop with an empty box, Queue once there is text, and stopping runs the queued message');

  // The engine restarted on Stop, so its script is back at the first turn: two short turns lead to the slow one again.
  for (const text of ['short one', 'short two']) {
    await put(text);
    await page.getByRole('button', { name: 'Send message' }).click();
    await page.locator('.user-message', { hasText: text }).waitFor({ timeout: 15000 });
    await stop.waitFor({ state: 'hidden', timeout: 15000 });
  }
  await put('slow again');
  await page.getByRole('button', { name: 'Send message' }).click();
  await stop.waitFor({ timeout: 15000 });
  const waiting = page.getByRole('group', { name: 'Queued message' });
  for (const text of ['steer this way', 'edit this one']) {
    await put(text);
    if (text === 'edit this one') {
      await page.locator('input[type=file]').first().setInputFiles({ name: 'note.txt', mimeType: 'text/plain', buffer: Buffer.from('kept') });
      await page.locator('.agent-message .markdown strong').first().dblclick();
      await page.getByRole('toolbar', { name: 'Selection actions' }).getByRole('button', { name: /Quote/ }).click();
      await page.getByRole('list', { name: 'Attached quotes' }).waitFor();
    }
    await queue.click();
    await waiting.getByText(text).waitFor();
  }
  assert.equal(await page.getByRole('button', { name: 'Steer all' }).count(), 1, 'several queued messages share one Steer');
  const steerAll = page.getByRole('button', { name: 'Steer all' });
  await page.mouse.move(0, 0);
  await sleep(300);
  assert((await steerAll.boundingBox()).width <= 26, 'Steer rests as an icon');
  await page.screenshot({ path: join(shots, 'composer-steer-rest.png'), clip: { x: 520, y: 420, width: 730, height: 440 } });
  await steerAll.hover();
  await sleep(300);
  assert((await steerAll.boundingBox()).width > 50, 'Steer opens to its word on hover');
  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => document.documentElement.classList.toggle('dark', value === 'dark'), theme);
    await sleep(300);
    await page.screenshot({ path: join(shots, `composer-steer-${theme}.png`), clip: { x: 520, y: 420, width: 730, height: 440 } });
  }
  await page.getByRole('button', { name: 'Kai Home chat' }).click();
  await waiting.first().waitFor({ state: 'detached' });
  await page.getByText('Render check', { exact: true }).first().click();
  await waiting.last().waitFor();
  await put('typed since');
  await waiting.last().getByRole('button', { name: 'Edit' }).click();
  await page.waitForFunction(() => document.querySelectorAll('[aria-label="Queued message"]').length === 1);
  // Edit puts the message back ahead of the current draft.
  await page.waitForFunction(() => document.querySelector('[data-value]')?.getAttribute('data-value') === 'edit this one\n\ntyped since', null, { timeout: 5000 });
  const [filesBack, quotesBack] = [page.getByRole('list', { name: 'Attached files' }).last(), page.getByRole('list', { name: 'Attached quotes' })];
  assert.match(await filesBack.innerText(), /note\.txt/, 'Edit brings the attached file back');
  assert.equal(await quotesBack.getByRole('listitem').count(), 1, 'Edit brings the quote back, also after switching tabs');
  await filesBack.getByRole('button', { name: 'Remove note.txt' }).click();
  await quotesBack.getByRole('button', { name: 'Remove quote' }).click();
  assert.equal(await page.locator('.user-message', { hasText: 'edit this one' }).count(), 0, 'an edited message leaves the chat');
  await put('');
  await waiting.getByRole('button', { name: 'Steer', exact: true }).click();
  await waiting.waitFor({ state: 'detached', timeout: 15000 });
  await page.locator('.user-message', { hasText: 'steer this way' }).waitFor({ timeout: 15000 });
  await stop.waitFor({ state: 'hidden', timeout: 15000 });
  const after = (await api(`/sessions/${session.id}/messages`)).items;
  const steered = after.findIndex((m) => m.parts.some((part) => part.text === 'steer this way'));
  assert(after.slice(steered + 1).some((m) => m.author.kind === 'agent' && m.state === 'completed'), 'the steered message is answered');
  assert.equal(await page.getByText('Never reached.').count(), 0, 'Steer stops the running turn');
  assert.equal(await page.getByText('Unexpected end of JSON input').count(), 0, 'Stop and Steer show no error');
  step('queued messages: Edit takes one back into the composer with its file and quote, Steer stops the turn and sends the rest');

  const sent = page.locator('.user-message', { hasText: 'steer this way' });
  const rowOpacity = (message) => message.locator('.lx-msg-actions').evaluate((node) => getComputedStyle(node).opacity);
  const reply = page.locator('.agent-message', { hasText: 'Done:' }).last();
  await composer.hover();
  await sleep(300);
  assert.deepEqual([await rowOpacity(sent), await rowOpacity(reply)], ['0', '0'], 'time and buttons are hidden until hover');
  await reply.hover();
  await sleep(300);
  assert.equal(await rowOpacity(reply), '1', 'hover shows when the agent finished');
  const [bodyBox, timeBox] = [await reply.locator('.message-body').boundingBox(), await reply.locator('time').boundingBox()];
  assert(timeBox.y >= bodyBox.y + bodyBox.height && Math.abs(timeBox.x - bodyBox.x) < 2, 'the agent time is below its message, on the left');
  await page.screenshot({ path: join(shots, 'agent-time-light.png'), clip: { x: 520, y: timeBox.y - 200, width: 730, height: 260 } });
  await sent.hover();
  assert.match(await sent.locator('time').textContent(), /^(just now|\d+ minutes? ago)$/, 'a recent message shows how long ago it was sent');
  await sent.getByRole('button', { name: 'Copy' }).click();
  await sent.getByRole('button', { name: 'Copied' }).waitFor();
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), 'steer this way');
  await sent.getByRole('button', { name: 'Edit' }).click();
  await page.waitForFunction(() => document.querySelector('[data-value]')?.getAttribute('data-value') === 'steer this way', null, { timeout: 5000 });
  await put('');
  await sent.evaluate((node) => node.scrollIntoView({ block: 'center' }));
  await sent.getByRole('button', { name: 'Fork' }).hover();
  await sleep(500);
  const around = await sent.boundingBox();
  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => document.documentElement.classList.toggle('dark', value === 'dark'), theme);
    await sleep(300);
    await page.screenshot({ path: join(shots, `message-actions-${theme}.png`), clip: { x: 520, y: around.y - 110, width: 730, height: 260 } });
  }
  await sent.getByRole('button', { name: 'Fork' }).evaluate((node) => { node.click(); node.click(); });
  await page.getByText('Render check (fork)').first().waitFor({ timeout: 15000 });
  const { items: spaces } = await api('/spaces');
  const forks = (await Promise.all(spaces.map((item) => api(`/spaces/${item.id}/sessions`)))).flatMap((list) => list.items).filter((item) => item.title === 'Render check (fork)');
  assert.equal(forks.length, 1, 'two quick clicks on Fork create one session');
  assert.equal(forks[0].worktree_id, session.worktree_id, 'the fork stays in the same worktree');
  const copies = (await api(`/sessions/${forks[0].id}/messages`)).items;
  assert.equal(copies.at(-1).parts[0].text, 'steer this way', 'the fork ends at the chosen message');
  assert(!copies.some((m) => m.parts.some((part) => part.text === 'edit this one')), 'the fork leaves out withdrawn messages');
  await page.getByRole('tab', { name: /^Render check(?! \(fork\))/ }).first().click();
  step('sent messages: relative time, Copy, Edit into the composer, and Fork into a new session on the same worktree');

  await page.getByRole('button', { name: 'Kai Home chat' }).click();
  await put('slow direct');
  await page.getByRole('button', { name: 'Send message' }).click();
  await stop.waitFor({ timeout: 15000 });
  await put('steer the direct chat');
  await queue.click();
  await waiting.getByRole('button', { name: 'Steer', exact: true }).click();
  await waiting.waitFor({ state: 'detached', timeout: 15000 });
  await page.locator('.user-message', { hasText: 'steer the direct chat' }).waitFor({ timeout: 15000 });
  const direct = (await api(`/agents/${kai}/chat/messages`)).items;
  assert(direct.some((m) => m.author.kind === 'agent' && m.state === 'cancelled'), 'Steer stops the running turn in a direct chat');
  await stop.click();
  await stop.waitFor({ state: 'hidden', timeout: 15000 });
  step('a direct agent chat has the same Steer and Stop');
  await page.getByText('Render check', { exact: true }).first().click();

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
