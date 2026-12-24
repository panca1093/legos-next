#!/usr/bin/env node
// G10 UI acceptance in system Chrome: no Goals chat, tabs per space, close moves to Session history & reopen restores,
// and Workspace dialog Create new repo + Clone from URL, in light and dark.
// Usage: node e2e/g10-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots /tmp/legos-shots]
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer as createHttpServer } from 'node:http';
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
const waitFor = async (condition, label) => {
  for (let attempt = 0; attempt < 100; attempt++) {
    if (await condition()) return;
    await sleep(100);
  }
  assert.fail(label);
};

const dir = mkdtempSync(join(tmpdir(), 'legos-g10-ui-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
writeFileSync(join(dir, 'turns.json'), JSON.stringify({
  Rhea: [
    [{ text: 'Webhooks chat intact after reopen.' }],
    [{ permission: { kind: 'execute', title: 'History rollover approval' } }, { text: 'Second turn reply.' }],
  ],
}));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };

// Prepare a bare repo served over local HTTP for Clone from URL.
const workRepo = join(dir, 'work-repo');
const bareRepo = join(dir, 'cloned-demo.git');
const git = (cwd, ...args) => execFileSync('git', ['-c', 'user.name=E2E', '-c', 'user.email=e2e@example.test', ...args], { cwd, env, stdio: 'ignore' });
mkdirSync(workRepo);
git(workRepo, 'init', '-b', 'main');
writeFileSync(join(workRepo, 'README.md'), '# Cloned Demo\n');
git(workRepo, 'add', 'README.md');
git(workRepo, 'commit', '-m', 'init');
git(dir, 'clone', '--bare', workRepo, bareRepo);
git(bareRepo, 'update-server-info');

const gitHttpPort = await freePort();
const gitServer = createHttpServer((req, res) => {
  const rel = (req.url || '/').replace(/^\/+/, '').split('?')[0];
  try {
    const data = readFileSync(join(bareRepo, rel));
    res.writeHead(200);
    res.end(data);
  } catch {
    res.writeHead(404);
    res.end('not found');
  }
});
await new Promise((done) => gitServer.listen(gitHttpPort, '127.0.0.1', done));

const daemonPort = await freePort();
const webPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1', '--bypass-lock'], { cwd: join(root, 'web'), stdio: 'ignore' }),
];
const cleanup = () => { procs.forEach((p) => p.kill()); gitServer.close(); };
process.on('exit', cleanup);
for (const url of [`http://127.0.0.1:${daemonPort}/api/v1/health`, `http://127.0.0.1:${webPort}/`]) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) break; } catch { /* wait */ }
    assert(i < 100, `${url} did not start`);
    await sleep(100);
  }
}

const origin = `http://127.0.0.1:${daemonPort}`;
let token = '';
const rawApi = async (path, method = 'GET', body) => {
  const response = await fetch(`${origin}/api/v1${path}`, {
    method, body: body && JSON.stringify(body),
    headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) },
  });
  return { status: response.status, data: await response.json().catch(() => null) };
};
const api = async (path, method = 'GET', body) => {
  const { status, data } = await rawApi(path, method, body);
  assert(status >= 200 && status < 300, `${method} ${path}: ${status} ${JSON.stringify(data)}`);
  return data;
};

const paired = await api('/pair', 'POST', { code, device_name: 'G10 UI', platform: 'macos' });
token = paired.token;
const payments = (await api('/spaces', 'POST', { name: 'Payments' })).id;
const research = (await api('/spaces', 'POST', { name: 'Research' })).id;
const lead = (await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [payments, research] })).id;
await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: payments });

const healthz = await api(`/spaces/${payments}/sessions`, 'POST', { mode: 'none', title: 'Healthz', lead_agent_id: lead });
const webhooks = await api(`/spaces/${payments}/sessions`, 'POST', { mode: 'none', title: 'Webhooks', lead_agent_id: lead });
const pricing = await api(`/spaces/${research}/sessions`, 'POST', { mode: 'none', title: 'Pricing', lead_agent_id: lead });

// 1. Daemon has no goals-chat endpoint.
const gc = await rawApi(`/spaces/${payments}/goals-chat`);
assert.equal(gc.status, 404, 'GET /spaces/{id}/goals-chat must return 404');
step('daemon returns 404 for /spaces/{id}/goals-chat');

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
let page;
const shot = async (name) => {
  for (const theme of ['light', 'dark']) {
    await page.evaluate((value) => { localStorage.setItem('legos.theme', value); document.documentElement.classList.toggle('dark', value === 'dark'); }, theme);
    await page.screenshot({ path: join(shots, `g10-ui-${name}-${theme}.png`) });
  }
  await page.evaluate(() => { localStorage.setItem('legos.theme', 'light'); document.documentElement.classList.remove('dark'); });
};

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  await context.addInitScript(([value]) => sessionStorage.setItem('legos.pairing', value),
    [JSON.stringify({ origin, token, deviceId: paired.device.id })]);
  page = await context.newPage();
  let suppressHistoryEvent = false;
  await page.routeWebSocket('**/api/v1/stream?*', (socket) => {
    socket.connectToServer().onMessage((message) => {
      const frame = JSON.parse(message.toString());
      if (suppressHistoryEvent && frame.type === 'session.updated' && frame.data?.id === webhooks.id) return;
      socket.send(message);
    });
  });
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('button', { name: 'Sessions & code' }).click();

  const sidebar = page.getByRole('complementary', { name: 'Workspace tree' });
  const tablist = page.getByRole('tablist', { name: 'Open conversations' });

  // No Goals chat row anywhere.
  await sidebar.getByRole('button', { name: 'Healthz' }).waitFor();
  assert.equal(await page.getByRole('button', { name: 'Goals chat' }).count(), 0, 'no Goals chat row');
  step('no Goals chat row in sidebar');

  await sidebar.getByRole('button', { name: 'Settings for Payments' }).click();
  const spaceDialog = page.getByRole('dialog', { name: 'Space settings' });
  await spaceDialog.getByRole('radio', { name: 'orange' }).click();
  await shot('space-settings');
  await spaceDialog.getByRole('button', { name: 'Save' }).click();
  await spaceDialog.waitFor({ state: 'detached' });
  await sidebar.locator('.space-mark[data-emblem="orange"]').first().waitFor();
  step('space settings from the sidebar save the chosen color');

  // 2. Tabs per space.
  await sidebar.getByRole('button', { name: 'Healthz' }).click();
  await sidebar.getByRole('button', { name: 'Webhooks' }).click();
  await tablist.getByRole('tab', { name: 'Healthz' }).waitFor();
  await tablist.getByRole('tab', { name: 'Webhooks' }).waitFor();
  assert.equal(await sidebar.getByRole('button', { name: 'Rhea Home chat', exact: true }).count(), 1,
    'the library shows a separate Home chat for Rhea');
  const inspectorToggle = page.getByRole('button', { name: 'Toggle inspector', exact: true });
  const inspectorWasClosed = await inspectorToggle.getAttribute('aria-expanded') === 'false';
  if (inspectorWasClosed) await inspectorToggle.click();
  assert.equal(await page.getByRole('button', { name: 'Goals', exact: true }).count(), 0,
    'workspace inspector has no Goals tab');
  assert.equal(await page.getByRole('button', { name: 'Explorer', exact: true }).getAttribute('aria-pressed'), 'true');
  step('library separates Home chat and workspace inspector opens Explorer');
  assert.equal(await tablist.getByRole('tab', { name: 'Pricing' }).count(), 0);
  await shot('tabs-payments');
  if (inspectorWasClosed) await inspectorToggle.click();

  const newSession = tablist.getByRole('tab', { name: 'New session' });
  const firstMessage = page.getByRole('textbox', { name: 'First message' });
  const openNewSession = async () => {
    await page.getByRole('button', { name: 'New tab', exact: true }).click();
    await page.getByLabel('Open a tab').getByRole('button', { name: 'New session', exact: true }).click();
  };
  await openNewSession();
  const scope = page.getByRole('group', { name: 'Session scope' });
  assert.equal((await scope.getByRole('button', { name: 'Space', exact: true }).boundingBox()).height, 32,
    'launch scope controls use the approved compact row height');
  const compactField = await firstMessage.boundingBox();
  await firstMessage.fill('First line\nSecond line\nThird line');
  assert((await firstMessage.boundingBox()).height > compactField.height, 'first message grows with its draft');
  await firstMessage.fill('Payments draft');
  assert.equal((await firstMessage.boundingBox()).height, compactField.height, 'first message returns to one line');
  step('New Session uses compact scope controls and the first message grows and shrinks with the draft');
  await firstMessage.locator('..').locator('input[type=file]').first().setInputFiles({
    name: 'payments.txt', mimeType: 'text/plain', buffer: Buffer.from('Only for the Payments draft'),
  });
  const paymentsFile = page.getByRole('button', { name: 'Remove payments.txt' });
  await paymentsFile.waitFor();
  await page.getByRole('button', { name: 'Previous tab' }).click();
  assert.equal(await tablist.getByRole('tab', { name: 'Webhooks' }).getAttribute('aria-selected'), 'true');
  assert.equal(await firstMessage.count(), 0, 'Previous tab must hide the launch form');
  assert.equal(await paymentsFile.count(), 0, 'Previous tab must hide the draft attachment');
  await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
  await page.getByRole('button', { name: 'Next tab' }).click();
  assert.equal(await newSession.getAttribute('aria-selected'), 'true');
  assert.equal(await firstMessage.inputValue(), 'Payments draft');
  await paymentsFile.waitFor();
  step('Previous and Next switch between the conversation and its space draft');

  // Switch to Research space: tab strip shows only Pricing.
  await sidebar.getByRole('button', { name: 'Pricing' }).click();
  await tablist.getByRole('tab', { name: 'Pricing' }).waitFor();
  assert.equal(await tablist.getByRole('tab', { name: 'Healthz' }).count(), 0, 'Payments tabs hidden in Research');
  assert.equal(await tablist.getByRole('tab', { name: 'Webhooks' }).count(), 0, 'Payments tabs hidden in Research');
  assert.equal(await newSession.count(), 0, 'Payments draft tab hidden in Research');
  assert.equal(await firstMessage.count(), 0, 'Payments draft form hidden in Research');
  step('switching spaces swaps tab strip to only that space');

  // Closing the last tab of Research lands on New session.
  await tablist.getByRole('button', { name: 'Close Pricing' }).click();
  await tablist.getByRole('tab', { name: 'New session' }).waitFor();
  await sidebar.getByRole('button', { name: 'Pricing' }).waitFor({ state: 'hidden' });
  await page.getByRole('heading', { name: 'What are we working on?', exact: true }).waitFor();
  assert.match(await scope.getByRole('button', { name: 'Space', exact: true }).innerText(), /Research/);
  assert.equal(await firstMessage.inputValue(), '');
  assert.equal(await paymentsFile.count(), 0, 'Research starts without Payments attachments');
  await firstMessage.fill('Research draft');
  await page.getByRole('button', { name: 'Space', exact: true }).click();
  await page.getByRole('menuitemradio', { name: 'Payments', exact: true }).click();
  step('closing a space last tab lands on New session');

  // Switch back to Payments: Healthz and Webhooks tabs are restored.
  await sidebar.getByRole('button', { name: 'Webhooks' }).click();
  await tablist.getByRole('tab', { name: 'Healthz' }).waitFor();
  await tablist.getByRole('tab', { name: 'Webhooks' }).waitFor();
  await newSession.click();
  await page.getByRole('heading', { name: 'What are we working on?', exact: true }).waitFor();
  assert.match(await scope.getByRole('button', { name: 'Space', exact: true }).innerText(), /Payments/);
  assert.equal(await firstMessage.inputValue(), 'Payments draft');
  await page.getByRole('button', { name: 'Previous tab' }).click();
  await page.getByRole('button', { name: 'Previous tab' }).click();
  await page.getByRole('heading', { name: 'What are we working on?', exact: true }).waitFor();
  assert.match(await scope.getByRole('button', { name: 'Space', exact: true }).innerText(), /Payments/);
  assert.equal(await tablist.getByRole('tab', { name: 'Webhooks' }).count(), 0, 'changing launch scope keeps the draft in its owning tab dock');
  assert.equal(await firstMessage.inputValue(), 'Research draft');
  assert.equal(await paymentsFile.count(), 0, 'changing launch scope does not import the other draft attachments');
  await page.getByRole('button', { name: 'Next tab' }).click();
  await newSession.click();
  await tablist.getByRole('button', { name: 'Close New session' }).click();
  await openNewSession();
  assert.equal(await firstMessage.inputValue(), '', 'closing a draft clears it');
  assert.equal(await paymentsFile.count(), 0, 'closing a draft clears its files');
  await tablist.getByRole('button', { name: 'Close New session' }).click();
  await tablist.getByRole('tab', { name: 'Webhooks' }).click();
  step('switching spaces restores independent drafts and closing clears only that space draft');

  // 3. Send a message in Webhooks, close its tab -> moves to Session history & off sidebar -> reopen restores it with chat intact.
  await page.getByRole('textbox', { name: 'Message' }).fill('Hello from Webhooks');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.getByText('Webhooks chat intact after reopen.').waitFor({ timeout: 30000 });

  const webhooksPath = `${origin}/api/v1/sessions/${webhooks.id}`;
  const webhooksRow = sidebar.getByRole('button', { name: 'Webhooks', exact: true });
  const holdPatch = async (rejection) => {
    const entered = Promise.withResolvers();
    const release = Promise.withResolvers();
    let intercepted = false;
    const intercept = async (route) => {
      if (intercepted || route.request().method() !== 'PATCH') return route.continue();
      intercepted = true;
      entered.resolve();
      await release.promise;
      if (rejection) {
        await route.fulfill({ status: 409, json: { detail: rejection },
          headers: { 'access-control-allow-origin': new URL(page.url()).origin } });
      } else {
        await route.continue();
      }
      await page.unroute(webhooksPath, intercept);
    };
    await page.route(webhooksPath, intercept);
    return { entered: entered.promise, release: release.resolve };
  };

  const rejectedClose = await holdPatch('History close rejected by fixture');
  await tablist.getByRole('button', { name: 'Close Webhooks' }).click();
  await rejectedClose.entered;
  assert.equal(await webhooksRow.count(), 1, 'sidebar keeps the session during an unconfirmed close');
  rejectedClose.release();
  await page.getByText('History close rejected by fixture', { exact: true }).waitFor();
  assert.equal((await api(`/sessions/${webhooks.id}`)).in_history, false);
  await webhooksRow.click();

  const supersededClose = await holdPatch();
  await tablist.getByRole('button', { name: 'Close Webhooks' }).click();
  await supersededClose.entered;
  await webhooksRow.click();
  const restored = page.waitForResponse((response) => response.url() === webhooksPath
    && response.request().method() === 'PATCH' && response.request().postDataJSON().in_history === false);
  supersededClose.release();
  assert.equal((await restored).ok(), true);
  await webhooksRow.waitFor();
  assert.equal(await tablist.getByRole('tab', { name: 'Webhooks', exact: true }).count(), 1);
  step('a delayed close and overlapping reopen retain the latest intent');

  const treePath = `${origin}/api/v1/spaces/${payments}/tree`;
  let capturedTree = false;
  let replayingTree = false;
  const releaseTree = Promise.withResolvers();
  const holdOldTree = async (route) => {
    if (replayingTree) return route.continue();
    const response = await route.fetch();
    const snapshot = await response.json();
    // An earlier request goes through: the page sends the next one only after its answer.
    if (!snapshot.loose_sessions.some((session) => session.title === 'Healthz refreshed')) return route.fulfill({ response });
    if (!capturedTree) {
      assert.equal(snapshot.loose_sessions.find((session) => session.id === webhooks.id).in_history, false);
      capturedTree = true;
    }
    await releaseTree.promise;
    await route.fulfill({ response });
  };
  const confirmedClose = await holdPatch();
  suppressHistoryEvent = true;
  await page.route(treePath, holdOldTree);
  await tablist.getByRole('button', { name: 'Close Webhooks' }).click();
  await confirmedClose.entered;
  await api(`/sessions/${healthz.id}`, 'PATCH', { title: 'Healthz refreshed' });
  await waitFor(() => capturedTree, 'a stale workspace snapshot was captured');
  confirmedClose.release();
  await webhooksRow.waitFor({ state: 'hidden' });
  replayingTree = true;
  releaseTree.resolve();
  await sidebar.getByRole('button', { name: 'Healthz refreshed', exact: true }).waitFor();
  assert.equal(await webhooksRow.count(), 0, 'stale tree refresh preserves the confirmed close');
  await page.unrouteAll({ behavior: 'wait' });
  suppressHistoryEvent = false;
  step('an older workspace snapshot preserves newer confirmed History');

  const closedSession = await api(`/sessions/${webhooks.id}`);
  assert.equal(closedSession.in_history, true, 'daemon persists in_history=true');

  // Open Session history in inspector.
  await page.getByRole('button', { name: 'Toggle inspector' }).click();
  await page.getByRole('button', { name: 'Session history' }).click();
  const historyRegion = page.getByRole('complementary', { name: 'Workspace inspector' });
  await historyRegion.getByRole('button', { name: /Webhooks/ }).waitFor();
  const dismiss = page.getByRole('button', { name: 'Dismiss error' });
  if (await dismiss.count()) await dismiss.click();
  await shot('history');
  const groupHeader = historyRegion.getByRole('button', { name: /^Payments\s*1$/ });
  await groupHeader.waitFor();
  assert.equal(await groupHeader.getAttribute('aria-expanded'), 'true');
  await historyRegion.getByText('Latest first').waitFor();
  step('closed session moves off sidebar into Session history');

  // Reopen from Session history.
  const historyRow = historyRegion.getByRole('button', { name: /Webhooks/ });
  const rejectedReopen = await holdPatch('History reopen rejected by fixture');
  await historyRow.click();
  await rejectedReopen.entered;
  await historyRow.waitFor();
  await tablist.getByRole('tab', { name: 'Webhooks', exact: true }).waitFor({ state: 'hidden' });
  rejectedReopen.release();
  await page.getByText('History reopen rejected by fixture', { exact: true }).waitFor();
  assert.equal((await api(`/sessions/${webhooks.id}`)).in_history, true);
  await historyRow.click();
  await sidebar.getByRole('button', { name: 'Webhooks' }).waitFor();
  await tablist.getByRole('tab', { name: 'Webhooks' }).waitFor();
  await page.getByText('Webhooks chat intact after reopen.').waitFor();
  const reopenedSession = await api(`/sessions/${webhooks.id}`);
  assert.equal(reopenedSession.in_history, false, 'daemon persists in_history=false after reopen');
  step('reopening from Session history restores sidebar row, tab, and intact chat');

  // 4. Workspace dialog: Create new repo and Clone from URL cards enabled & working.
  await sidebar.getByRole('button', { name: 'Add space or repository' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'Add repository instead' }).click();
  const createCard = dialog.getByRole('radio', { name: /New repo/ });
  const cloneCard = dialog.getByRole('radio', { name: /Clone URL/ });
  assert.equal(await createCard.isDisabled(), false, 'New repo card enabled');
  assert.equal(await cloneCard.isDisabled(), false, 'Clone URL card enabled');

  await createCard.click();
  await dialog.getByRole('textbox', { name: 'Repository name' }).fill('fresh-repo');
  await shot('workspace-dialog');
  await dialog.getByRole('button', { name: 'Add repository', exact: true }).click();
  await dialog.waitFor({ state: 'hidden' });
  await sidebar.getByRole('button', { name: /fresh-repo/ }).first().waitFor();
  step('Workspace dialog Create new repo creates and attaches a repository');

  await sidebar.getByRole('button', { name: 'Add space or repository' }).click();
  await dialog.getByRole('button', { name: 'Add repository instead' }).click();
  await cloneCard.click();
  await dialog.getByRole('textbox', { name: 'Repository URL' }).fill(`http://127.0.0.1:${gitHttpPort}/`);
  await dialog.getByRole('textbox', { name: 'Name (optional)' }).fill('cloned-demo');
  await dialog.getByRole('button', { name: 'Add repository', exact: true }).click();
  await dialog.waitFor({ state: 'hidden' });
  await sidebar.getByRole('button', { name: /cloned-demo/ }).first().waitFor();
  step('Workspace dialog Clone from URL clones and attaches a repository');

  const researchChat = await api(`/spaces/${research}/sessions`, 'POST', { mode: 'none', title: 'Research follow-up', lead_agent_id: lead });
  await sidebar.getByRole('button', { name: researchChat.title, exact: true }).click();
  await newSession.click();
  assert.equal(await firstMessage.inputValue(), 'Research draft');
  await page.getByRole('button', { name: 'Start session', exact: true }).click();
  await tablist.getByRole('tab', { name: 'Research draft', exact: true }).waitFor();
  assert.equal(await newSession.count(), 0, 'creating a session clears its draft tab');
  assert((await api(`/spaces/${payments}/sessions`)).items.some(({ title }) => title === 'Research draft'));
  step('successful creation uses the retained launch target and clears the draft');

  const sendForApproval = async () => {
    await page.getByRole('textbox', { name: 'Message' }).fill('Ask for approval');
    await page.getByRole('button', { name: 'Send message' }).click();
    let approval;
    await waitFor(async () => {
      approval = (await api('/permissions?state=all')).items.find((item) => item.session_id === webhooks.id && item.state === 'pending');
      return approval;
    }, 'Webhooks waits for approval');
    await page.getByText('History rollover approval', { exact: true }).first().waitFor();
    return approval;
  };
  const answerApproval = (approval) => api(`/permissions/${approval.id}/answer`, 'POST', { option_id: approval.options[0].optionId });
  const closeWebhooks = () => tablist.getByRole('button', { name: 'Close Webhooks' }).click();

  await webhooksRow.click();
  const cancelledClose = await sendForApproval();
  await closeWebhooks();
  await webhooksRow.click();
  await page.reload();
  await webhooksRow.waitFor();
  await page.getByRole('button', { name: 'Needs you & activity' }).click();
  const activityPanel = page.getByRole('complementary', { name: 'Activity' });
  await activityPanel.locator('summary').filter({ hasText: 'Webhooks' }).click();
  await activityPanel.getByRole('button', { name: /^Allow once/ }).click();
  await waitFor(async () => !(await api('/permissions')).items.some((item) => item.id === cancelledClose.id), 'Activity approval answers the request');
  await activityPanel.getByRole('button', { name: 'Workspace' }).click();
  await waitFor(async () => !(await api(`/sessions/${webhooks.id}`)).busy, 'Webhooks settles after approval');
  await webhooksRow.getByText(/^\d+ msgs$/).waitFor();
  await webhooksRow.click();
  await page.getByText('Second turn reply.', { exact: true }).waitFor();
  assert.equal((await api(`/sessions/${webhooks.id}`)).in_history, false);
  step('reopening a waiting session cancels deferred close across reload');

  const deferred = await sendForApproval();
  await closeWebhooks();
  await webhooksRow.waitFor();
  await page.reload();
  await webhooksRow.waitFor();
  assert.equal((await api(`/sessions/${webhooks.id}`)).in_history, false);
  await answerApproval(deferred);
  await webhooksRow.waitFor({ state: 'hidden' });
  assert.equal((await api(`/sessions/${webhooks.id}`)).in_history, true);
  step('deferred close survives reload and enters History after approval settles');

  // 4. Worktree rows launch into their own worktree id; same-name rows keep separate drafts.
  const wtRepo = join(dir, 'wt-repo');
  mkdirSync(wtRepo);
  git(wtRepo, 'init', '-b', 'main');
  writeFileSync(join(wtRepo, 'README.md'), '# wt\n');
  git(wtRepo, 'add', 'README.md');
  git(wtRepo, 'commit', '-m', 'init');
  const wtSource = await api(`/spaces/${payments}/sources`, 'POST', { kind: 'repo', name: 'wt-repo', path: wtRepo, base_branch: 'main' });
  const seeded = [];
  for (const title of ['Seed A', 'Seed B']) {
    const seed = await api(`/spaces/${payments}/sessions`, 'POST', { mode: 'branch', source_id: wtSource.id, from_branch: 'main', title, lead_agent_id: lead });
    await api(`/sessions/${seed.id}`, 'PATCH', { in_history: true });
    seeded.push({ id: seed.worktree_id });
  }
  const [wtA, wtB] = seeded;
  const detachedPattern = new RegExp(`/spaces/${payments}/tree`);
  await page.route(detachedPattern, async (route) => {
    const response = await route.fetch();
    const tree = await response.json();
    for (const repo of tree.repos || []) for (const worktree of repo.worktrees || []) {
      if (worktree.id === wtA.id || worktree.id === wtB.id) worktree.branch = null;
    }
    await route.fulfill({ response, json: tree });
  });
  await page.reload();
  const detachedPlus = page.getByRole('button', { name: 'New session on Detached worktree in wt-repo' });
  await detachedPlus.nth(1).waitFor();
  await detachedPlus.nth(0).click();
  await firstMessage.fill('draft A');
  await detachedPlus.nth(1).click();
  assert.equal(await firstMessage.inputValue(), '', 'a different worktree row opens its own draft');
  await firstMessage.fill('draft B');
  await detachedPlus.nth(0).click();
  assert.equal(await firstMessage.inputValue(), 'draft A', 'first worktree draft survives switching');
  await detachedPlus.nth(1).click();
  assert.equal(await firstMessage.inputValue(), 'draft B', 'second worktree draft survives switching');
  await detachedPlus.nth(0).click();
  const launch = page.waitForRequest((request) => request.method() === 'POST' && request.url() === `${origin}/api/v1/spaces/${payments}/sessions`);
  await firstMessage.press('Enter');
  const body = (await launch).postDataJSON();
  assert.equal(body.mode, 'reuse', 'detached worktree row reuses its worktree');
  assert.equal(body.worktree_id, wtA.id, 'request carries the row worktree id');
  await waitFor(async () => (await api(`/spaces/${payments}/sessions`)).items.some((item) => item.worktree_id === wtA.id), 'session lands in the selected worktree');
  step('detached worktree rows launch into their own worktree with separate drafts');

  await detachedPlus.nth(1).click();
  assert.equal(await firstMessage.inputValue(), 'draft B');
  let stalePosts = 0;
  page.on('request', (request) => { if (request.method() === 'POST' && request.url().endsWith(`/spaces/${payments}/sessions`)) stalePosts++; });
  await api(`/worktrees/${wtB.id}`, 'DELETE');
  await page.getByRole('alert').filter({ hasText: 'no longer available' }).waitFor();
  assert.equal(await page.getByRole('button', { name: 'Start session' }).isDisabled(), true, 'missing worktree cannot launch');
  assert.equal(stalePosts, 0, 'missing worktree sent no launch request');
  step('a removed worktree shows why launch is unavailable instead of falling back');
} catch (error) {
  failed = true;
  console.error(error);
  await page?.screenshot({ path: join(shots, 'g10-ui-failure.png') }).catch(() => undefined);
} finally {
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
