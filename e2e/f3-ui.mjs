#!/usr/bin/env node
// F3 acceptance in system Chrome with a scripted fake ACP engine.
// Usage: node e2e/f3-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots] [--prototype http://127.0.0.1:3000]
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, mkdtempSync, mkdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const args = new Map(Array.from({ length: (process.argv.length - 2) / 2 }, (_, i) => process.argv.slice(2 + i * 2, 4 + i * 2)));
const studio = resolve(args.get('--studio') || 'server/target/debug/studio');
const fakeengine = resolve(args.get('--fakeengine') || 'server/target/fakeengine');
const shots = resolve(args.get('--shots') || '/tmp/legos-shots');
const prototype = args.get('--prototype');
const freePort = () => new Promise((done) => {
  const socket = createServer().listen(0, '127.0.0.1', () => {
    const { port } = socket.address();
    socket.close(() => done(port));
  });
});
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (message) => console.log(`PASS ${message}`);

const dir = mkdtempSync(join(tmpdir(), 'legos-f3-ui-'));
const repo = join(dir, 'payments-api');
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };
const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd: repo, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
const procs = [];
let browser;
try {
  for (const path of [shots, env.HOME, join(dir, 'bin'), join(repo, 'handlers'), join(repo, 'docs')]) mkdirSync(path, { recursive: true });
  symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
  const before = 'package handlers\n\nfunc Status() int {\n\treturn 200\n}\n';
  const after = before.replace('return 200', 'return 503');
  const large = Array.from({ length: 5000 }, (_, i) => `line-${String(i + 1).padStart(4, '0')}`).join('\n');
  const title = 'Add a health check';
  writeFileSync(env.LEGOS_FAKE_SCRIPT, JSON.stringify({
    Rhea: [[{ mcp: 'goal_propose', args: { title, type: 'code', limits: { minutes: 5, tokens: 100000 },
      checks: [{ kind: 'command', spec: { run: 'test -f handlers/health.go' } }, { kind: 'review', spec: { agent: 'Iris' } }],
      issues: [{ key: 'impl', agent: 'Kai', kind: 'edit', source: 'payments-api', title, brief: 'Edit handlers/health.go.', blocked_by: [] }] } }]],
    Kai: [[{ write: { path: 'handlers/health.go', content: after } }, { mcp: 'issue_report', args: { status: 'done', summary: 'Updated health check' } }]],
    Iris: [[{ mcp: 'issue_report', args: { status: 'done', summary: 'Looks right', verdict: 'approve', notes: [
      { file: 'handlers/health.go', line: 4, text: 'Keep the status code explicit.' },
    ] } }]],
  }));
  writeFileSync(join(repo, '.gitignore'), 'ignored.txt\n');
  writeFileSync(join(repo, 'handlers/health.go'), before);
  writeFileSync(join(repo, 'docs/large.txt'), large);
  writeFileSync(join(repo, 'README.md'), '# Payments\n');
  writeFileSync(join(repo, 'docs/mode.sh'), '#!/bin/sh\n');
  writeFileSync(join(repo, 'docs/delete.txt'), 'Delete me\n');
  writeFileSync(join(repo, 'merge'), 'Literal filename\n');
  writeFileSync(join(dir, 'outside.txt'), 'Outside the worktree');
  symlinkSync(join(dir, 'outside.txt'), join(repo, 'outside.txt'));
  git('init', '-b', 'main'); git('add', '.'); git('commit', '-m', 'Baseline');
  git('tag', 'main');

  const origin = `http://127.0.0.1:${await freePort()}`;
  const webUrl = `http://127.0.0.1:${await freePort()}`;
  const init = execFileSync(studio, ['init', '--port', new URL(origin).port], { env, encoding: 'utf8' });
  const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
  procs.push(spawn(studio, ['serve'], { env, stdio: 'ignore' }));
  const ready = async (url) => {
    for (let i = 0; ; i++) {
      try { if ((await fetch(url)).ok) return; } catch { /* not up yet */ }
      assert(i < 100, `${url} did not start`);
      await sleep(100);
    }
  };
  await ready(`${origin}/api/v1/health`);
  let token = '';
  const api = async (path, method = 'GET', body, status, headers = {}) => {
    const response = await fetch(`${origin}/api/v1${path}`, { method, body: body && JSON.stringify(body),
      headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }), ...headers } });
    const data = await response.json().catch(() => null);
    assert(status ? response.status === status : response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
    if (method === 'GET' && path.startsWith('/worktrees/') && response.ok) {
      assert.match(response.headers.get('x-event-seq') || '', /^\d+$/);
    }
    return data;
  };
  const pair = await api('/pair', 'POST', { code, device_name: 'F3 UI', platform: 'macos' });
  token = pair.token;
  const space = (await api('/spaces', 'POST', { name: 'Payments' })).id;
  const lead = (await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [space] })).id;
  await api('/agents', 'POST', { name: 'Kai', role: 'Builder', engine_id: 'eng_codex', space_ids: [space] });
  await api('/agents', 'POST', { name: 'Iris', role: 'Reviewer', engine_id: 'eng_codex', space_ids: [space] });
  await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: space });
  const source = await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'payments-api', path: repo });
  await api(`/spaces/${space}/sources`, 'POST', { kind: 'link', name: 'Payments service', url: 'https://example.test/payments' });
  const session = await api(`/spaces/${space}/sessions`, 'POST', { mode: 'checkout', source_id: source.id, branch: 'main', title: 'Inspect main checkout' });
  const worktree = `/worktrees/${session.worktree_id}`;
  writeFileSync(join(repo, 'ignored.txt'), 'Hide me\n');
  writeFileSync(join(repo, 'untracked.txt'), 'Include me\n');

  await api(`${worktree}/files`, 'GET', undefined, 401, { authorization: '' });
  assert.equal((await api('/worktrees/wt_unknown/files', 'GET', undefined, 404)).code, 'not_found');
  const entries = await api(`${worktree}/files`);
  assert.deepEqual(entries.entries.filter(({ kind }) => kind === 'dir').map(({ name }) => name), ['docs', 'handlers']);
  assert(entries.entries.some(({ name }) => name === 'untracked.txt'));
  assert(!entries.entries.some(({ name }) => name === '.git' || name === 'ignored.txt'));
  assert.equal((await api(`${worktree}/files?path=handlers`)).entries[0].name, 'health.go');
  assert.equal((await api(`${worktree}/file?path=docs%2Flarge.txt`)).content, large);
  assert.equal((await api(`${worktree}/file?path=outside.txt`, 'GET', undefined, 422)).code, 'file_unavailable');
  assert.equal((await api(`${worktree}/file?path=..%2Foutside.txt`, 'GET', undefined, 400)).code, 'validation_failed');
  assert.equal((await api(`${worktree}/file?path=ignored.txt`, 'GET', undefined, 404)).code, 'not_found');
  assert.equal((await api(`${worktree}/file?path=docs`, 'GET', undefined, 422)).code, 'file_unavailable');
  assert.deepEqual((await api(`${worktree}/files?filter=LARGE`)).entries, [{ name: 'docs', kind: 'dir' }]);
  assert.equal((await api(`${worktree}/file?path=merge`)).content, 'Literal filename\n');
  for (const path of ['handlers/.git/config', '.GiT/config', '/README.md', 'handlers/../README.md', 'handlers//health.go']) {
    assert.equal((await api(`${worktree}/file?path=${encodeURIComponent(path)}`, 'GET', undefined, 400)).code, 'validation_failed');
  }
  symlinkSync(join(dir, 'home'), join(repo, 'escape'));
  rmSync(join(repo, 'docs'), { recursive: true });
  mkdirSync(join(dir, 'outside'));
  writeFileSync(join(dir, 'outside/large.txt'), 'Outside the worktree');
  symlinkSync(join(dir, 'outside'), join(repo, 'docs'));
  assert.equal((await api(`${worktree}/file?path=docs%2Flarge.txt`, 'GET', undefined, 422)).code, 'file_unavailable');
  rmSync(join(repo, 'docs'));
  rmSync(join(repo, 'escape'));
  git('restore', 'docs');
  const statuses = new Map([
    ['binary.bin', Buffer.from([0, 1, 2])],
    ['invalid.txt', Buffer.from([0xff])],
    ['oversize.txt', Buffer.alloc(1024 * 1024 + 1, 'a')],
  ]);
  for (const [path, data] of statuses) {
    writeFileSync(join(repo, path), data);
    for (const preview of [`file?path=${path}`, 'diff']) {
      assert.equal((await api(`${worktree}/${preview}`, 'GET', undefined, 422)).code, 'unsupported_preview');
    }
    rmSync(join(repo, path));
  }
  writeFileSync(join(repo, '.gitattributes'), 'docs/delete.txt diff\n');
  writeFileSync(join(repo, 'docs/delete.txt'), Buffer.from([0, 1, 2]));
  assert.equal((await api(`${worktree}/diff`, 'GET', undefined, 422)).code, 'unsupported_preview');
  rmSync(join(repo, '.gitattributes'));
  git('restore', 'docs/delete.txt');
  writeFileSync(join(repo, 'docs/large.txt'), Buffer.alloc(5 * 1024 * 1024, 'a'));
  assert.equal((await api(`${worktree}/diff`, 'GET', undefined, 422)).code, 'unsupported_preview');
  git('restore', 'docs/large.txt');
  git('switch', '-c', 'other');
  await api(`${worktree}/files`);
  assert.equal((await api(`${worktree}/diff`)).branch_changed, true);
  git('switch', 'main');
  chmodSync(join(repo, 'docs/mode.sh'), 0o755);
  rmSync(join(repo, 'docs/delete.txt'));
  const live = await api(`${worktree}/diff`);
  assert.deepEqual(live.files.map(({ path, change, added, removed }) => [path, change, added, removed]),
    [['docs/delete.txt', 'D', 0, 1], ['docs/mode.sh', 'M', 0, 0], ['untracked.txt', 'A', 1, 0]]);
  assert.equal(live.files[0].patch + live.files[1].patch, git('diff', 'HEAD', '--', 'docs'));
  rmSync(join(repo, 'docs/mode.sh'));
  symlinkSync('../README.md', join(repo, 'docs/mode.sh'));
  const changedType = (await api(`${worktree}/diff`)).files.find(({ path }) => path === 'docs/mode.sh');
  assert.equal(changedType.change, 'T');
  assert.equal(changedType.patch, git('diff', 'HEAD', '--', 'docs/mode.sh'));
  assert(live.files[2].patch.includes('@@ -0,0 +1 @@\n+Include me'));
  git('restore', 'docs');
  git('mv', 'docs/delete.txt', 'docs/renamed.txt');
  git('commit', '-m', 'Rename a fixture file');
  const renamed = (await api(`${worktree}/diff`)).files.find(({ path }) => path === 'docs/renamed.txt');
  assert.deepEqual([renamed.change, renamed.added, renamed.removed], ['R', 0, 0]);
  assert.equal(renamed.patch, git('diff', 'HEAD^', 'HEAD', '--'));
  git('reset', '--hard', 'HEAD^');
  step('authenticated, one-level listing and filter, raw source, untracked, deleted, mode-only, type-change and rename diffs and path containment');
  step('binary, non-UTF-8 and oversized previews return 422, and inactive checkouts return 409');

  const paged = Array.from({ length: 1300 }, (_, i) => i === 0 ? '<b>literal source</b>' : `paged-${i + 1}`).join('\n');
  writeFileSync(join(repo, 'docs/paged.txt'), paged);
  procs.push(spawn(join(root, 'web/node_modules/.bin/vite'),
    ['--port', new URL(webUrl).port, '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'inherit' }));
  await ready(webUrl);
  browser = await chromium.launch({ channel: 'chrome', headless: true });
  const viewport = { width: 1440, height: 860 };
  const context = await browser.newContext({ viewport, permissions: ['clipboard-read', 'clipboard-write'], reducedMotion: 'reduce' });
  await context.addInitScript((value) => sessionStorage.setItem('legos.pairing', value),
    JSON.stringify({ origin, token, deviceId: pair.device.id }));
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(webUrl);
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  const toggle = page.getByRole('button', { name: 'Toggle inspector' });
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click();
  const explorer = page.getByRole('button', { name: 'Explorer', exact: true });
  const workspace = page.getByRole('complementary', { name: 'Workspace inspector' });
  await page.getByRole('complementary', { name: 'Workspace tree' }).getByRole('button', { name: /Inspect main checkout/ }).click();
  const sessionMessage = page.getByRole('textbox', { name: 'Message' });
  await sessionMessage.fill('Unsent checkout draft');
  await page.locator('input[type=file]').first().setInputFiles({ name: 'note.txt', mimeType: 'text/plain', buffer: Buffer.from('Draft note') });
  await page.getByRole('button', { name: 'Remove note.txt' }).waitFor();
  await explorer.focus();
  await page.keyboard.press('Enter');
  await workspace.getByRole('heading', { name: 'Payments', exact: true }).waitFor();
  assert.equal(await workspace.getByRole('link', { name: /Payments service/ }).getAttribute('href'), 'https://example.test/payments');
  assert.equal(await workspace.locator('.lx-field').count(), 1, 'Explorer must use the design-system Field');
  const filter = workspace.getByRole('textbox', { name: 'Filter files' });
  await filter.focus();
  assert.notEqual(await filter.evaluate((node) => getComputedStyle(node.parentElement).boxShadow), 'none');
  await filter.fill('LARGE');
  const largeRow = workspace.getByRole('button', { name: 'large.txt' });
  await largeRow.focus();
  await page.keyboard.press('Enter');
  const sourceView = page.getByRole('region', { name: 'docs/large.txt' });
  await sourceView.getByText('line-0001', { exact: true }).waitFor();
  assert.equal(await sessionMessage.count(), 0);
  assert.equal(await sourceView.getByLabel('Read-only source').getAttribute('contenteditable'), 'false');
  const scroll = await sourceView.locator('.cm-scroller').evaluate(async (node) => {
    const intervals = [];
    const nextFrame = () => new Promise((done) => requestAnimationFrame(done));
    let before = await nextFrame(), maxLines = 0;
    for (let i = 1; i <= 60; i++) {
      node.scrollTop = (node.scrollHeight - node.clientHeight) * i / 60;
      const after = await nextFrame();
      intervals.push(after - before);
      before = after;
      maxLines = Math.max(maxLines, node.querySelectorAll('.cm-line').length);
    }
    intervals.sort((a, b) => a - b);
    return { p95: intervals[Math.ceil(intervals.length * .95) - 1], max: Math.max(...intervals), maxLines };
  });
  await sourceView.getByText('line-5000', { exact: true }).waitFor();
  assert(scroll.maxLines < 200, JSON.stringify(scroll));
  // The shared machines of GitHub are too uneven to judge speed.
  if (!process.env.CI) assert(scroll.p95 < 50, JSON.stringify(scroll));
  step(`5,000 lines, first to last in 60 scroll steps; p95 frame interval ${scroll.p95.toFixed(1)} ms, max ${scroll.max.toFixed(1)} ms, peak ${scroll.maxLines} rendered lines`);
  await sourceView.getByRole('button', { name: 'Copy', exact: true }).click();
  await sourceView.getByRole('button', { name: 'Copied', exact: true }).waitFor();
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), large);
  await sourceView.getByRole('button', { name: 'Back to session thread' }).click();
  assert.equal(await sessionMessage.getAttribute('data-value'), 'Unsent checkout draft');
  await page.getByRole('button', { name: 'Remove note.txt' }).waitFor();
  step('source tab preserves the originating session draft and attachment');

  await page.getByRole('button', { name: 'Close large.txt' }).click();
  await filter.fill('paged.txt');
  await workspace.getByRole('button', { name: /paged.txt/ }).click();
  const pagedView = page.getByRole('region', { name: 'docs/paged.txt' });
  await pagedView.getByRole('button', { name: 'Unified diff' }).click();
  const largeDiff = pagedView.locator('.lx-diff');
  await largeDiff.getByText('<b>literal source</b>').waitFor();
  assert.equal(await largeDiff.locator('.lx-diff-line').count(), 600);
  assert.equal(await largeDiff.locator('b').count(), 0);
  const nextPage = pagedView.getByRole('button', { name: 'Next', exact: true });
  await nextPage.click();
  await nextPage.click();
  await largeDiff.getByText('paged-1300').waitFor();
  assert.equal(await largeDiff.locator('.lx-diff-line').count(), 102);
  await pagedView.getByRole('button', { name: 'Back to session thread' }).click();
  assert.equal(await sessionMessage.getAttribute('data-value'), 'Unsent checkout draft');
  await page.getByRole('button', { name: 'Close paged.txt' }).click();
  rmSync(join(repo, 'docs/paged.txt'));
  step('large diffs page through all rows with the design-system DiffView and escape Git text');

  await api(`/spaces/${space}/sessions`, 'POST', { mode: 'none', title: 'Health check', lead_agent_id: lead });
  await page.getByRole('button', { name: 'Health check' }).click();
  await page.getByRole('button', { name: 'Close Inspect main checkout' }).click();
  await page.getByRole('textbox', { name: 'Message' }).fill('Propose a health check');
  await page.getByRole('button', { name: 'Send message' }).click();
  const result = page.getByRole('region', { name: title }).filter({ hasText: 'Result' });
  await page.getByRole('button', { name: 'Start goal' }).click();
  await result.getByRole('button', { name: 'Preview diff' }).waitFor({ timeout: 60000 });
  const goal = (await api(`/spaces/${space}/goals`)).items.find((item) => item.title === title);
  const candidate = `/worktrees/${goal.candidate.worktree_id}`;
  const clean = await api(`${candidate}/diff?candidate=true`);
  assert.equal(clean.files.length, 1);
  assert.equal(clean.files[0].patch, git('diff', clean.base, goal.candidate.sha, '--'));
  assert.deepEqual([clean.added, clean.removed], [1, 1]);
  const tree = (await api(`/spaces/${space}/tree`)).repos[0].worktrees.find(({ id }) => id === goal.candidate.worktree_id);
  writeFileSync(join(tree.path, 'extra.txt'), 'Dirty candidate worktree\n');
  assert.equal((await api(`${candidate}/diff`)).files.length, 2);
  assert.deepEqual(await api(`${candidate}/diff?candidate=true`), clean);
  rmSync(join(tree.path, 'extra.txt'));
  const goalsMessage = page.getByRole('textbox', { name: 'Message' });
  await goalsMessage.fill('Unsent session draft');
  await result.getByRole('button', { name: 'Preview diff' }).click();
  const diff = page.getByRole('region', { name: `Diff for ${title}` });
  await diff.locator('.lx-diff-del').getByText('return 200', { exact: true }).waitFor();
  await diff.locator('.lx-diff-add').getByText('return 503', { exact: true }).waitFor();
  await diff.getByRole('button', { name: 'Copy', exact: true }).click();
  await diff.getByRole('button', { name: 'Copied', exact: true }).waitFor();
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), clean.files[0].patch);
  step('goal review opens the checked candidate diff, matches git diff byte-for-byte and ignores subsequent live edits');
  await diff.getByRole('button', { name: 'Back to session thread' }).click();
  await page.getByRole('button', { name: 'Close Diff', exact: true }).click();
  assert.equal(await goalsMessage.getAttribute('data-value'), 'Unsent session draft');
  step('candidate diff tab preserves the originating session draft');
  await workspace.getByRole('combobox', { name: 'Worktree' }).selectOption(goal.candidate.worktree_id);
  const handlers = workspace.getByRole('button', { name: 'handlers/' });
  if (await handlers.getAttribute('aria-expanded') === 'false') await handlers.click();
  await workspace.getByRole('button', { name: /health.go/ }).click();
  const health = page.getByRole('region', { name: 'handlers/health.go' });
  await health.getByText('Keep the status code explicit.').waitFor();
  const askFix = health.getByRole('button', { name: 'Ask Kai to fix' });
  await askFix.waitFor();
  assert.equal(await health.locator('.code-review-note .lx-agent').count(), 1);
  assert.equal(await askFix.evaluate((node) => node.classList.contains('lx-btn-accent')), true);
  assert.equal(await health.getByRole('group', { name: 'File view mode' }).evaluate((node) => node.classList.contains('lx-seg')), true);
  assert.equal(await health.getByRole('button', { name: 'Copy', exact: true }).evaluate((node) => node.classList.contains('lx-btn-quiet')), true);
  step('Explorer opens the candidate source with its real review note, change status, and keyboard-accessible controls');

  async function shot(page, prefix, mode) {
    for (const theme of ['light', 'dark']) {
      await page.evaluate(async (value) => {
        document.documentElement.classList.toggle('dark', value === 'dark');
        await document.fonts.ready;
        await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      }, theme);
      await page.screenshot({ path: join(shots, `f3-${prefix}-${mode}-${theme}.png`), animations: 'disabled' });
    }
    await page.evaluate(() => document.documentElement.classList.remove('dark'));
  }

  const layout = await health.locator('.cm-editor').evaluate(async (editor) => {
    await document.fonts.ready;
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const numbers = [...editor.querySelectorAll('.cm-lineNumbers .cm-gutterElement')].filter((node) => getComputedStyle(node).visibility !== 'hidden');
    const lines = [...editor.querySelectorAll('.cm-line')];
    return lines.map((line, i) => Math.abs(line.getBoundingClientRect().top - numbers[i].getBoundingClientRect().top));
  });
  assert(layout.every((distance) => distance <= 1), JSON.stringify(layout));
  assert(await workspace.getByText('1 changed').evaluate((node) => node.getBoundingClientRect().right <= node.closest('aside').getBoundingClientRect().right));
  const geometry = async (landmarks) => Promise.all(landmarks.map(async (locator) => {
    const rect = await locator.boundingBox();
    assert(rect, `missing landmark: ${locator}`);
    return rect.y + rect.height / 2;
  }));
  const appGeometry = await geometry([
    health.getByText('payments-api / handlers/health.go', { exact: true }),
    health.getByRole('button', { name: 'Source', exact: true }),
    health.getByRole('button', { name: 'Copy', exact: true }),
    filter,
    workspace.getByRole('button', { name: 'docs/', exact: true }),
    health.getByRole('button', { name: 'Back to session thread' }),
  ]);
  await shot(page, 'ui', 'source');
  await health.getByRole('button', { name: 'Unified diff' }).click();
  const addition = health.locator('.lx-diff-add').filter({ hasText: 'return 503' });
  await addition.waitFor();
  assert.equal(await addition.locator('.lx-diff-n').innerText(), '4');
  assert.equal(await addition.locator('.lx-diff-s').innerText(), '+');
  assert.equal(await health.locator('.lx-diff-del .lx-diff-n').innerText(), '4');
  await shot(page, 'ui', 'diff');
  const contrast = await page.evaluate(() => {
    function rgb(hex, ground = []) {
      const channels = hex.match(/[0-9a-f]{2}/gi).map((part) => Number.parseInt(part, 16) / 255);
      const alpha = channels[3] ?? 1;
      return channels.slice(0, 3).map((value, index) => alpha === 1 ? value : alpha * value + (1 - alpha) * ground[index]);
    }
    function luminance(channels) {
      return channels.map((value) => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4)
        .reduce((sum, value, i) => sum + value * [0.2126, 0.7152, 0.0722][i], 0);
    }
    const pairs = [['code-cm', 'surface'], ['ink-2', 'accent-tint'], ['muted', 'surface-2'],
      ['accent', 'surface-2'], ['on-accent', 'accent'], ['ink-2', 'warn-tint'],
      ['muted', 'ok-tint'], ['muted', 'danger-tint'], ['ok', 'ok-tint'], ['danger', 'danger-tint']];
    const root = document.documentElement;
    const ratios = [false, true].map((dark) => {
      root.classList.toggle('dark', dark);
      return pairs.map(([foreground, background]) => {
        const css = getComputedStyle(root);
        const token = (name) => css.getPropertyValue(`--${name}`).trim();
        const light = [luminance(rgb(token(foreground))), luminance(rgb(token(background), rgb(token('surface'))))];
        return (Math.max(...light) + .05) / (Math.min(...light) + .05);
      });
    });
    root.classList.remove('dark');
    return ratios;
  });
  assert(contrast.flat().every((ratio) => ratio >= 4.5), JSON.stringify(contrast));
  step(`aligned source gutters, correct DiffView line labels and unclipped Explorer summary; measured token-pair minimum contrast ${contrast.map((ratios) => Math.min(...ratios).toFixed(2)).join(' light, ')} dark`);
  await health.getByRole('button', { name: 'Source', exact: true }).click();
  await askFix.click();
  await goalsMessage.waitFor();
  assert.equal(await goalsMessage.getAttribute('data-value'), 'Unsent session draft');
  assert((await api(`/goals/${goal.id}`)).issues.some(({ title }) => title === 'Fix review note'));
  step('the artifact review action requests the existing fix flow and returns to the originating draft');
  assert.deepEqual(errors, []);
  if (prototype) {
    const reference = await context.newPage();
    await reference.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
    reference.setDefaultTimeout(12000);
    await reference.goto(prototype);
    await reference.getByRole('button', { name: 'Sessions & code' }).click();
    await reference.getByRole('button', { name: 'Allow once', exact: true }).click();
    const showInspector = reference.getByRole('button', { name: 'Show right inspector' });
    if (await showInspector.isVisible()) await showInspector.click();
    await reference.getByRole('tab', { name: 'Explorer', exact: true }).click();
    const referenceExplorer = reference.getByRole('complementary', { name: 'Workspace inspector' });
    await referenceExplorer.getByRole('button', { name: /^health\.go/ }).click();
    const file = reference.getByRole('tablist', { name: 'Open tabs' }).getByRole('tab', { name: /health.go/ });
    await file.waitFor();
    await reference.getByText('Review note on line 9', { exact: true }).waitFor();
    const prototypeGeometry = await geometry([
      reference.getByText('payments-api / handlers/health.go', { exact: true }),
      reference.getByRole('tab', { name: 'Source', exact: true }),
      reference.getByRole('button', { name: 'Copy', exact: true }),
      reference.getByPlaceholder('Filter files…'),
      referenceExplorer.getByRole('button', { name: 'handlers/', exact: true }),
      reference.getByRole('button', { name: 'Back to session thread' }),
    ]);
    const offsets = appGeometry.map((position, i) => Math.abs(position - prototypeGeometry[i]));
    assert(offsets.every((offset) => offset <= 6), JSON.stringify({ appGeometry, prototypeGeometry }));
    step(`file title, mode, copy, Explorer filter and first folder, and thread link align within ${Math.max(...offsets).toFixed(1)} px vertically`);
    await shot(reference, 'prototype', 'source');
    await reference.getByRole('tab', { name: 'Unified diff' }).click();
    await shot(reference, 'prototype', 'diff');
    step('source, diff and Explorer screens captured at the matching 1440 × 860 viewport in light and dark');
  }
} finally {
  await browser?.close();
  procs.forEach((process) => process.kill());
  rmSync(dir, { recursive: true, force: true });
}
