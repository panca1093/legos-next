#!/usr/bin/env node
// Usage: node e2e/f2-ui.mjs [--studio server/target/debug/studio] [--fakeengine server/target/fakeengine] [--shots /tmp/legos-shots] [--prototype http://127.0.0.1:3000]
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { mkdtempSync, mkdirSync, realpathSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const args = new Map(Array.from({ length: (process.argv.length - 2) / 2 }, (_, i) => process.argv.slice(i * 2 + 2, i * 2 + 4)));
const studio = resolve(args.get('--studio') || 'server/target/debug/studio');
const fakeengine = resolve(args.get('--fakeengine') || 'server/target/fakeengine');
const shots = resolve(args.get('--shots') || '/tmp/legos-shots');
const prototype = args.get('--prototype');
const freePort = () => new Promise((resolve) => {
  const listener = createServer().listen(0, '127.0.0.1', () => {
    const { port } = listener.address();
    listener.close(() => resolve(port));
  });
});
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function eventually(check, description) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await sleep(100);
  }
  assert.fail(description);
}
const step = (message) => console.log(`PASS ${message}`);
const dir = realpathSync(mkdtempSync(join(tmpdir(), 'legos-f2-ui-')));
const repo = join(dir, 'payments-api');
const homedir = join(dir, 'home');
const dataDir = join(homedir, '.legos');
const env = { ...process.env, HOME: homedir, ZDOTDIR: homedir, SHELL: '/bin/zsh', PATH: `${dir}/bin:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'engine.json') };
const git = (...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args],
  { cwd: repo, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });

const processes = [];
const tickets = new Set();
const logs = [];
const viewport = { width: 1440, height: 860 };
let browser;
try {
  for (const path of [repo, homedir, join(dir, 'bin'), shots]) mkdirSync(path, { recursive: true });
  symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
  writeFileSync(env.LEGOS_FAKE_SCRIPT, '{}');
  writeFileSync(join(repo, 'README.md'), '# Payments API\n');
  // Ubuntu's own zshrc may ask a question about its folders, and that swallows the first command.
  writeFileSync(join(homedir, '.zshenv'), 'skip_global_compinit=1\n');
  writeFileSync(join(homedir, '.zshrc'), `unset HISTFILE
autoload -Uz vcs_info
zstyle ':vcs_info:git:*' formats '%b'
precmd() {
  vcs_info
  PROMPT="%K{white}%F{black} shell %f%k%K{blue}%F{white} payments-api %f%k%K{green}%F{black} ${'${vcs_info_msg_0_}'} %f%k"$'\\n%# '
}
`);
  git('init', '-b', 'main');
  git('add', '.');
  git('commit', '-m', 'Add health handler and tests');
  git('branch', 'unmounted');
  const port = await freePort();
  const origin = `http://127.0.0.1:${port}`;
  const code = execFileSync(studio, ['init', '--port', String(port)], { env, encoding: 'utf8' })
    .match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
  const daemon = spawn(studio, ['serve'], { env, stdio: ['ignore', 'pipe', 'pipe'] });
  processes.push(daemon);
  daemon.stdout.on('data', (data) => logs.push(data.toString()));
  daemon.stderr.on('data', (data) => logs.push(data.toString()));
  const healthy = (url) => fetch(url).then((res) => res.ok, () => false);
  await eventually(() => healthy(`${origin}/api/v1/health`), 'daemon startup');
  let token = '';
  const api = async (path, method = 'GET', body, status = 200, credential = token) => {
    const response = await fetch(`${origin}/api/v1${path}`, { method,
      body: body === undefined ? undefined : JSON.stringify(body),
      headers: { 'content-type': 'application/json', ...(credential && { authorization: `Bearer ${credential}` }) },
    });
    const data = await response.json().catch(() => null);
    assert.equal(response.status, status, `${method} ${path} ${JSON.stringify(data)}`);
    return data;
  };
  const pair = await api('/pair', 'POST', { code, device_name: 'F2 owner', platform: 'macos' }, 201);
  token = pair.token;
  const invite = await api('/pairing-codes', 'POST', undefined, 201);
  const guest = await api('/pair', 'POST', { code: invite.code, device_name: 'F2 guest', platform: 'macos' }, 201, '');
  assert.deepEqual(pair.device.permissions, ['terminal']);
  assert.deepEqual(guest.device.permissions, []);
  const space = (await api('/spaces', 'POST', { name: 'Payments' }, 201)).id;
  await api('/spaces', 'POST', { name: 'Empty Space' }, 201);
  const lead = (await api('/agents', 'POST', {
    name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [space],
  }, 201)).id;
  await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: space });
  const source = await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'payments-api', path: repo }, 201);
  const first = await api(`/spaces/${space}/sessions`, 'POST', {
    mode: 'checkout', source_id: source.id, branch: 'main', title: 'Add health-check endpoint', lead_agent_id: lead,
  }, 201);
  const second = await api(`/spaces/${space}/sessions`, 'POST', {
    mode: 'branch', source_id: source.id, branch: 'session/healthz', title: 'Implement health checks', lead_agent_id: lead,
  }, 201);
  const input = { worktree_id: first.worktree_id, cols: 80, rows: 24 };
  assert.equal((await api('/terminals', 'POST', input, 403, guest.token)).detail, 'terminal_forbidden');
  await api('/node/settings', 'PATCH', { terminal: { enabled: false } });
  assert.equal((await api('/terminals', 'POST', input, 403)).detail, 'terminal_disabled');
  execFileSync(studio, ['config', 'set', 'terminal.enabled', 'true'], { env });
  await eventually(async () => (await api('/node/settings')).terminal.enabled, 'node CLI enabled terminals');
  step('POST /terminals returned 403 terminal_forbidden without the device gate and 403 terminal_disabled without the node gate');

  const webPort = await freePort();
  const webUrl = `http://127.0.0.1:${webPort}`;
  processes.push(spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--bypass-lock'],
    { cwd: join(root, 'web'), stdio: 'inherit' }));
  await eventually(() => healthy(webUrl), 'web startup');
  browser = await chromium.launch({ channel: 'chrome', headless: true });
  const errors = [];
  const socketPaths = [];
  async function studioPage(device, kind = 'local') {
    const context = await browser.newContext({ viewport, reducedMotion: 'reduce' });
    await context.addInitScript((pairing) => sessionStorage.setItem('legos.pairing', pairing),
      JSON.stringify({ id: 'f2-node', origin, token: device.token, deviceId: device.device.id, kind }));
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('websocket', (socket) => {
      const url = new URL(socket.url());
      const ticket = url.searchParams.get('ticket');
      if (!ticket) return;
      assert.deepEqual([...url.searchParams.keys()], ['ticket']);
      assert(!url.href.includes(token) && !url.href.includes(guest.token));
      tickets.add(ticket);
      socketPaths.push(url.pathname);
    });
    await page.goto(webUrl);
    await page.getByRole('contentinfo', { name: 'Status bar' }).waitFor();
    return page;
  }
  const ownerPage = await studioPage(pair);
  const guestPage = await studioPage(guest);
  const toggle = (page) => page.getByRole('button', { name: 'Toggle terminal' });
  const account = (page) => page.getByRole('button', { name: 'Account menu' });
  const settings = async (page = ownerPage) => {
    await account(page).click();
    await page.getByRole('button', { name: 'Settings, MCP & skills' }).click();
    await page.getByRole('region', { name: 'Devices and terminal' }).waitFor();
  };
  await toggle(ownerPage).waitFor();
  assert.equal(await toggle(guestPage).count(), 0);
  const openGuest = guestPage.getByRole('button', { name: 'Rhea', exact: false }).first();
  await openGuest.waitFor();
  await guestPage.keyboard.press('ControlOrMeta+j');
  assert.equal(await guestPage.getByRole('region', { name: /Terminal in/ }).count(), 0);
  const newTab = ownerPage.getByRole('button', { name: 'New tab', exact: true });
  const newTerminal = ownerPage.getByRole('button', { name: 'Terminal session', exact: true });
  await ownerPage.getByRole('button', { name: 'New session in Empty Space' }).click();
  await newTab.click();
  assert.equal(await newTerminal.isDisabled(), true, 'an empty space cannot use another space’s terminal target');
  assert.deepEqual((await api('/terminals')).items, []);
  const healthSession = ownerPage.getByRole('button', { name: 'Implement health checks', exact: true });
  const pinnedDraft = ownerPage.getByRole('button', { name: 'New session on session/healthz in payments-api' });
  const scope = ownerPage.getByRole('group', { name: 'Session scope' });
  async function choose(field, name) {
    await scope.getByRole('button', { name: field, exact: true }).click();
    await ownerPage.getByRole('menuitemradio', { name }).click();
  }
  async function readLaunch() {
    await eventually(async () => (await api('/terminals')).items.length === 1, 'one fresh terminal');
    const [terminal] = (await api('/terminals')).items;
    await ownerPage.getByRole('button', { name: 'Close Terminal', exact: true }).click();
    await eventually(async () => (await api('/terminals')).items.length === 0, 'terminal closed');
    return terminal.worktree_id;
  }
  await healthSession.click();
  await ownerPage.keyboard.press('ControlOrMeta+j');
  assert.equal(await readLaunch(), second.worktree_id, 'shortcut');
  await healthSession.click();
  await toggle(ownerPage).click();
  assert.equal(await readLaunch(), second.worktree_id, 'status bar');
  await pinnedDraft.click();
  await newTab.click();
  await newTerminal.click();
  assert.equal(await readLaunch(), second.worktree_id, 'pinned draft');
  step('⌘J, status bar and pinned draft + menu launch the selected worktree');

  await healthSession.click();
  await newTab.click();
  await ownerPage.getByLabel('Open a tab').getByRole('button', { name: 'New session', exact: true }).click();
  await scope.getByRole('button', { name: 'Branch', exact: true }).waitFor();
  assert.match(await scope.innerText(), /session\/healthz/);
  await ownerPage.keyboard.press('ControlOrMeta+j');
  const fromTab = await readLaunch();

  await pinnedDraft.click();
  await choose('Repository', /payments-api/);
  await choose('Worktree mode', /On branch/);
  await choose('Branch', /^main/);
  await newTab.click();
  await newTerminal.click();
  const switchedBranch = await readLaunch();

  await pinnedDraft.click();
  await choose('Branch', /^unmounted/);
  await newTab.click();
  const unmountedDisabled = await newTerminal.isDisabled();
  await newTab.click();

  await healthSession.click();
  await ownerPage.keyboard.press('ControlOrMeta+j');
  await eventually(async () => (await api('/terminals')).items[0]?.worktree_id === second.worktree_id, 'health shell');
  await ownerPage.getByRole('button', { name: 'Close pane' }).click();
  await eventually(async () => (await api('/terminals')).items.length === 0, 'last pane closed');
  await ownerPage.getByRole('button', { name: 'New session in Empty Space' }).click();
  await ownerPage.keyboard.press('ControlOrMeta+j');
  await ownerPage.getByRole('tab', { name: 'Terminal', selected: true }).waitFor();
  const restart = ownerPage.getByRole('button', { name: 'New terminal', exact: true });
  assert.deepEqual({ unmountedDisabled, staleRestart: await restart.count() }, { unmountedDisabled: true, staleRestart: 0 });
  await ownerPage.getByRole('button', { name: 'Close Terminal', exact: true }).click();
  await pinnedDraft.click();
  await ownerPage.keyboard.press('ControlOrMeta+j');
  await toggle(ownerPage).click();
  assert.equal(await ownerPage.getByRole('tab', { name: 'Terminal' }).count(), 0);
  assert.deepEqual((await api('/terminals')).items, []);
  step('no stale restart after closing the last pane and no shell on an unchecked-out branch');

  await pinnedDraft.click();
  await ownerPage.locator('.tab[data-active=true]').getByRole('button', { name: /Close New session/ }).click();
  await pinnedDraft.click();
  await ownerPage.getByText('Continue in the selected session/healthz worktree.').waitFor();
  await choose('Space', 'Empty Space');
  await newTab.click();
  const emptyDisabled = await newTerminal.isDisabled();
  await newTab.click();
  assert.deepEqual({ fromTab, switchedBranch, emptyDisabled },
    { fromTab: second.worktree_id, switchedBranch: first.worktree_id, emptyDisabled: true });
  await ownerPage.keyboard.press('ControlOrMeta+j');
  await ownerPage.getByText('Add a repository or folder to open a terminal.').waitFor();
  assert.equal(await ownerPage.getByRole('button', { name: 'New terminal', exact: true }).count(), 0);
  assert.deepEqual((await api('/terminals')).items, []);
  await ownerPage.getByRole('button', { name: 'Close Terminal', exact: true }).click();
  step('fresh terminals follow the tab draft branch, branch changes and switching to an empty space');
  await ownerPage.getByRole('button', { name: 'Add health-check endpoint', exact: false }).click();
  await newTab.click();
  await newTerminal.click();
  const pane = (page, branch) => page.getByRole('region', { name: `Terminal in payments-api · ${branch}`, exact: true });
  const original = pane(ownerPage, 'main');
  const screen = (target) => target.locator('.xterm-rows');
  async function command(page, target, text, expected) {
    await screen(target).getByText('payments-api').first().waitFor();
    await target.locator('.xterm-helper-textarea').focus();
    await page.keyboard.insertText(text);
    await page.keyboard.press('Enter');
    await screen(target).getByText(expected, { exact: false }).last().waitFor()
      .catch(async (error) => { throw new Error(`${text}: the terminal shows\n${await screen(target).innerText()}`, { cause: error }); });
  }
  const tab = ownerPage.getByRole('tab', { name: 'Terminal', exact: true });
  await original.waitFor();
  assert.equal(await tab.getAttribute('aria-selected'), 'true');
  await eventually(async () => (await api('/terminals')).items.length === 1, 'one terminal');
  const launched = (await api('/terminals')).items[0];
  assert.equal(launched.space_id, space);
  assert.equal(launched.worktree_id, first.worktree_id);
  const originalId = launched.id;
  step('the + menu requires a terminal target in the current space and opens its session worktree');
  await command(ownerPage, original, 'git status --short --branch', '## main');
  await toggle(ownerPage).click();
  assert.equal(await tab.getAttribute('aria-selected'), 'false');
  await ownerPage.keyboard.press('ControlOrMeta+j');
  assert.equal(await tab.getAttribute('aria-selected'), 'true');
  assert.equal((await api('/terminals')).items[0].id, originalId);
  assert.equal(await screen(original).getByText('## main').count(), 1);
  await original.getByRole('button', { name: 'Split right' }).click();
  const split = ownerPage.getByRole('region', { name: /Terminal in payments-api/ });
  await split.nth(1).getByRole('combobox', { name: 'Worktree' }).selectOption(second.worktree_id);
  const candidate = pane(ownerPage, 'session/healthz');
  await candidate.waitFor();
  await eventually(async () => (await api('/terminals')).items.length === 2, 'two live terminal sessions');
  let terms = (await api('/terminals')).items;
  assert.deepEqual(terms.map((terminal) => terminal.worktree_id).sort(), [first.worktree_id, second.worktree_id].sort());
  const term = terms.find(({ worktree_id }) => worktree_id === second.worktree_id);
  assert.equal(term.space_id, space);
  await command(ownerPage, candidate, 'git status --short --branch', '## session/healthz');
  await command(ownerPage, original, 'git log -1 --oneline', 'Add health handler and tests');
  const delimiter = ownerPage.getByRole('separator', { name: 'Resize terminal panes' });
  await delimiter.focus();
  await ownerPage.keyboard.press('ArrowLeft');
  const area = await delimiter.boundingBox();
  await ownerPage.mouse.move(area.x + area.width / 2, area.y + area.height / 2);
  await ownerPage.mouse.down();
  await ownerPage.mouse.move(area.x + 55, area.y + area.height / 2, { steps: 5 });
  await ownerPage.mouse.up();
  await eventually(async () => (await api(`/terminals/${term.id}`)).cols !== term.cols, 'PTY accepted browser resize');
  await delimiter.dblclick();
  await candidate.getByRole('button', { name: 'Maximize pane' }).click();
  assert.equal(await original.isVisible(), false);
  await candidate.getByRole('button', { name: 'Restore pane' }).click();
  await original.waitFor();
  step('⌘J restores the full Terminal tab, toggling preserves its PTY, and a split has two worktree IDs and resizes the real PTY');

  const marker = `private-pty-${randomUUID()}`;
  await command(ownerPage, candidate, `printf '%s%s\\n' '${marker.slice(0, 15)}' '${marker.slice(15)}'`, marker);
  const database = join(dataDir, 'legos-rs.db');
  const dbOutput = execFileSync('sqlite3', ['-readonly', database,
    "SELECT type, data FROM events WHERE type GLOB 'terminal.*' ORDER BY seq;"], { encoding: 'utf8' });
  assert.match(dbOutput, /terminal.created/);
  assert(!dbOutput.includes(marker));
  const files = [database, `${database}-wal`].map((path) => readFileSync(path));
  for (const needle of [marker, token, guest.token, ...tickets]) {
    assert(!files.some((file) => file.includes(needle)), 'raw credential or PTY bytes persisted');
  }
  assert.match(logs.join(''), /GET \/api\/v1\/stream 101/);
  assert.match(logs.join(''), /GET \/api\/v1\/terminals\/trm_[a-zA-Z0-9]+\/stream 101/);
  for (const needle of [marker, token, guest.token, ...tickets]) assert(!logs.join('').includes(needle), 'secret in daemon logs');
  assert(!logs.join('').includes('?ticket='));
  assert(socketPaths.some((path) => path.includes(term.id)));
  step('unique PTY output absent from SQLite and event log; access logs show both 101 routes without queries, raw tickets or bearer tokens');

  await command(ownerPage, candidate, 'clear; git status --short --branch', '## session/healthz');
  let reference;
  if (prototype) {
    const context = await browser.newContext({ viewport, reducedMotion: 'reduce' });
    await context.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
    reference = await context.newPage();
    await reference.goto(prototype);
    await reference.getByRole('button', { name: 'Sessions & code' }).click();
    await reference.keyboard.press('ControlOrMeta+j');
    const referencePane = reference.locator('.term-pane');
    await referencePane.first().getByRole('button', { name: 'Split right' }).click();
    const select = referencePane.nth(1).getByRole('combobox', { name: 'Worktree' });
    const next = await select.locator('option').allTextContents();
    if (next.length > 1) await select.selectOption({ index: 1 });
    const [app, proto] = await Promise.all([
      ownerPage.locator('.terminal-pane').evaluateAll((panes) => panes.map((p) => [p.clientWidth, p.querySelector('header').clientHeight])),
      referencePane.evaluateAll((panes) => panes.map((p) => [p.clientWidth, p.querySelector('header').clientHeight])),
    ]);
    const ratio = (set) => set[0][0] / (set[0][0] + set[1][0]);
    assert(Math.abs(ratio(app) - ratio(proto)) < 0.03, JSON.stringify({ app, proto }));
    assert(app.every(([, height], i) => height === proto[i][1]), JSON.stringify({ app, proto }));
    step(`prototype and web have matching ${app[0][1]} px pane headers and balanced split columns (${ratio(app).toFixed(2)} / ${ratio(proto).toFixed(2)})`);
  }

  async function theme(page, mode) {
    if (await page.evaluate(() => document.documentElement.classList.contains('dark')) !== (mode === 'dark')) {
      await account(page).click();
      const menu = page === ownerPage ? page.locator('.account-menu') : page;
      await menu.getByRole('button', { name: mode === 'dark' ? 'Dark theme' : 'Light theme', exact: true }).click();
      await page.waitForFunction((mode) => document.documentElement.classList.contains('dark') === (mode === 'dark'), mode);
    }
    await page.evaluate(() => document.fonts.ready);
  }
  for (const mode of ['light', 'dark']) {
    await theme(ownerPage, mode);
    await ownerPage.waitForFunction(() => {
      const grid = document.querySelector('.xterm-scrollable-element');
      const pane = document.querySelector('.terminal-pane');
      return grid && pane && getComputedStyle(grid).backgroundColor === getComputedStyle(pane).backgroundColor;
    });
    await ownerPage.screenshot({ path: join(shots, `f2-ui-terminal-${mode}.png`), animations: 'disabled' });
    if (reference) {
      await theme(reference, mode);
      await reference.screenshot({ path: join(shots, `f2-prototype-terminal-${mode}.png`), animations: 'disabled' });
    }
  }
  step('full-page split terminal captured at 1440 × 860 in light and dark');

  await original.getByRole('button', { name: 'Split below' }).click();
  assert.equal(await ownerPage.getByRole('region', { name: /Terminal in/ }).count(), 3);
  const close = candidate.getByRole('button', { name: 'Close pane' });
  await close.click();
  await candidate.waitFor({ state: 'hidden' });
  await eventually(async () => !(await api('/terminals')).items.some(({ id }) => id === term.id), 'closing a pane ends its terminal');
  await settings();
  const fold = (page) => page.getByRole('button', { name: /^\d+ other devices?$/ });
  const guestGrant = ownerPage.getByRole('switch', { name: /^Terminal for F2 guest, paired \d/ });
  assert.equal(await fold(ownerPage).getAttribute('aria-expanded'), 'false');
  assert.equal(await guestGrant.count(), 0, 'other devices start folded');
  await fold(ownerPage).click();
  await ownerPage.getByRole('switch', { name: 'Terminal for this device', exact: true }).waitFor();
  await ownerPage.getByRole('button', { name: /^Remove F2 owner, paired \d/ }).waitFor();
  await guestGrant.click();
  await toggle(guestPage).waitFor();
  await toggle(guestPage).click();
  await eventually(async () => (await api('/terminals', 'GET', undefined, 200, guest.token)).items.length === 3, 'guest opened real terminal');
  await guestGrant.click();
  await toggle(guestPage).waitFor({ state: 'hidden' });
  await eventually(async () => (await api('/terminals')).items.length === 2, 'revoking device closes only the guest terminal');
  await ownerPage.getByRole('switch', { name: 'Terminal on this Mac', exact: true }).click();
  await toggle(ownerPage).waitFor({ state: 'hidden' });
  assert.equal((await api('/terminals', 'GET', undefined, 403)).detail, 'terminal_disabled');
  await ownerPage.getByText('F2 owner · allowed once the terminal is on', { exact: true }).waitFor();
  await guestGrant.click();
  await ownerPage.getByText(/^Paired .* · allowed once the terminal is on$/).waitFor();
  await guestGrant.click();
  await ownerPage.getByText(/^Paired .* · allowed once the terminal is on$/).waitFor({ state: 'detached' });

  const remotePage = await studioPage(pair, 'remote');
  await settings(remotePage);
  assert(await remotePage.getByRole('switch', { name: 'Terminal on this server', exact: true }).isDisabled());
  await remotePage.getByText('studio config set terminal.enabled true', { exact: true }).waitFor();
  await remotePage.close();
  await settings(guestPage);
  const guestNode = guestPage.getByRole('switch', { name: 'Terminal on this Mac', exact: true });
  assert(await guestNode.isDisabled());
  await guestPage.getByText('Only a device with terminal access can change these settings.', { exact: true }).waitFor();
  await fold(guestPage).click();
  await guestPage.getByText('F2 owner', { exact: true }).waitFor();
  assert.equal(await guestPage.getByRole('switch', { name: /^Terminal for/ }).count(), 0);
  assert.equal(await guestPage.getByRole('button', { name: /^Remove F2 owner/ }).count(), 0);
  assert(await guestPage.getByRole('button', { name: /^Remove F2 guest, paired/ }).isEnabled());
  assert.equal(await guestPage.getByRole('region', { name: 'Pending approvals' }).count(), 0);

  await api('/node/settings', 'PATCH', { terminal: { enabled: true } });
  await eventually(() => guestNode.isEnabled(), 'a device without access can still turn the node terminal off');
  await guestPage.getByRole('button', { name: 'Back from settings' }).click();
  await toggle(ownerPage).waitFor();
  assert.deepEqual((await api('/terminals')).items, []);
  step('General closes terminals when either gate is disabled, and honors remote and device authorization');

  const general = ownerPage.getByRole('region', { name: 'General', exact: true });
  const policy = general.getByRole('button', { name: /^Chat access ·/ });
  const labels = { plan: 'Plan', 'accept-edits': 'Accept edits', 'full-access': 'Full access' };
  const pick = async (level) => {
    await policy.click();
    await general.getByRole('menuitemradio', { name: new RegExp(`^${labels[level]}`) }).click();
  };
  const shown = (level) => eventually(async () => await policy.getAttribute('aria-label') === `Chat access · ${labels[level]}`, `Chat access shows ${level}`);
  const defaultPolicy = (await api('/workspace/settings')).default_policy;
  await shown(defaultPolicy);
  await policy.click();
  await general.getByRole('menuitemradio', { name: /^Plan.*Engines without a read-only mode ask before each change\./ }).waitFor();
  await ownerPage.keyboard.press('Escape');
  assert.equal(await general.getByRole('menu').count(), 0);
  assert(await general.isVisible(), 'Escape closes only the menu');
  const confirm = general.getByRole('button', { name: 'Use for new chats' });
  assert.equal(await confirm.count(), 0);
  await pick('full-access');
  await confirm.waitFor();
  assert.equal((await api('/workspace/settings')).default_policy, defaultPolicy, 'a broader default waits for confirmation');
  await general.getByRole('button', { name: 'Cancel access change' }).click();
  await shown(defaultPolicy);
  assert.equal(await confirm.count(), 0);
  assert.equal((await api('/workspace/settings')).default_policy, defaultPolicy);
  await pick('full-access');
  await confirm.click();
  await eventually(async () => (await api('/workspace/settings')).default_policy === 'full-access', 'confirmed broader default saved');
  await shown('full-access');
  await eventually(() => policy.isEnabled(), 'save finished');
  await pick(defaultPolicy);
  await eventually(async () => (await api('/workspace/settings')).default_policy === defaultPolicy, 'narrower default saved immediately');
  assert.equal(await confirm.count(), 0);
  const studioGroup = general.getByRole('region', { name: 'Studio', exact: true });
  await studioGroup.getByText(new URL(origin).host, { exact: false }).waitFor();
  await studioGroup.getByText((await api('/node')).version, { exact: false }).waitFor();
  await studioGroup.getByText('Connected', { exact: true }).waitFor();
  const appearance = general.getByRole('group', { name: 'Appearance' });
  for (const theme of ['light', 'dark']) {
    const option = appearance.getByRole('button', { name: theme === 'light' ? 'Light' : 'Dark', exact: true });
    await option.click();
    assert.equal(await option.getAttribute('aria-pressed'), 'true');
    await ownerPage.waitForFunction((dark) => document.documentElement.classList.contains('dark') === dark, theme === 'dark');
    await general.getByRole('heading', { name: 'New chats' }).scrollIntoViewIfNeeded();
    await ownerPage.screenshot({ path: join(shots, `g13-general-${theme}.png`), animations: 'disabled' });
  }
  step('General confirms broader workspace access, saves narrower access directly, and shows theme and server details');

  const organization = general.getByRole('button', { name: 'Open organization' });
  await organization.click();
  await ownerPage.getByRole('heading', { name: 'Org chart & structured A2A' }).waitFor();
  await ownerPage.getByRole('button', { name: 'Back to Settings' }).click();
  await organization.waitFor();
  assert(await organization.evaluate((button) => document.activeElement === button));
  const requested = await api('/pair-requests', 'POST', { device_name: 'F2 disposable', platform: 'macos' }, 201, '');
  const approved = ownerPage.waitForResponse((res) => res.request().method() === 'POST' && res.url().includes(`/pair-requests/${requested.id}/`));
  await general.getByRole('region', { name: 'Pending approvals' }).getByRole('button', { name: 'Approve', exact: true }).click();
  assert((await approved).ok());
  const approval = await fetch(`${origin}/api/v1/pair-requests/${requested.id}`, { headers: { 'X-Pair-Secret': requested.secret } });
  assert.equal(approval.status, 200);
  const disposable = await approval.json();
  assert.equal(disposable.state, 'approved');
  const revoke = general.getByRole('button', { name: /^Remove F2 disposable, paired/ });
  await fold(ownerPage).click();
  await revoke.click();
  await general.getByRole('button', { name: 'Keep', exact: true }).click();
  const remainsPaired = await api('/devices', 'GET', undefined, 200, disposable.token);
  assert(remainsPaired.items.some(({ id, revoked_at }) => id === disposable.device.id && !revoked_at));
  await revoke.click();
  await general.getByRole('button', { name: 'Remove device' }).click();
  await revoke.waitFor({ state: 'hidden' });
  await api('/devices', 'GET', undefined, 401, disposable.token);
  step('General approves a disposable device, cancels revocation, then confirms revocation and invalidates its token');

  const emptyPage = await studioPage(pair);
  await emptyPage.getByRole('button', { name: 'New session in Empty Space' }).click();
  await emptyPage.keyboard.press('ControlOrMeta+j');
  await emptyPage.getByText('Add a repository or folder to open a terminal.').waitFor();
  assert.equal(await emptyPage.getByRole('button', { name: 'New terminal', exact: true }).count(), 0, '⌘J in an empty space must not offer another space’s repo');
  assert.deepEqual((await api('/terminals')).items, []);
  assert.deepEqual(errors, []);
  step('closing a pane ends its shell; Settings revokes the guest and hides its toggle, then disabling the node closes all remaining terminals');
} finally {
  await browser?.close();
  await Promise.all(processes.map(async (process) => {
    if (process.exitCode !== null || process.signalCode !== null) return;
    process.kill();
    await Promise.race([once(process, 'exit'), sleep(1_000)]).catch(() => undefined);
  }));
  rmSync(dir, { recursive: true, force: true });
}
