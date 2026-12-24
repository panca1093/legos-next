#!/usr/bin/env node
// F7 UI & E2E acceptance: org chart, cycle rejection, REVIEW_REQUEST -> CHANGE_REQUEST -> fix,
// multi-hop ESCALATE_APPROVAL along reports_to, packet list with status, light & dark screenshots.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => {
  const index = process.argv.indexOf(`--${name}`);
  return index > 0 ? process.argv[index + 1] : fallback;
};
const studio = resolve(arg('studio', join(root, 'daemon/target/debug/studio')));
const fakeengine = resolve(arg('fakeengine', join(root, 'daemon/target/fakeengine')));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
const prototype = arg('prototype', '');
const dir = mkdtempSync(join(tmpdir(), 'legos-f7-ui-'));
const viewport = { width: 1440, height: 900 };
const children = [];
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const step = (text) => console.log(`PASS ${text}`);
const freePort = () => new Promise((resolve) => {
  const server = createServer().listen(0, '127.0.0.1', () => {
    const { port } = server.address();
    server.close(() => resolve(port));
  });
});

mkdirSync(shots, { recursive: true });
mkdirSync(join(dir, 'home'));
mkdirSync(join(dir, 'bin'));
const repo = join(dir, 'payments-api');
mkdirSync(repo, { recursive: true });
execFileSync('git', ['init', '-b', 'main'], { cwd: repo, stdio: 'ignore' });
execFileSync('git', ['config', 'user.name', 'Test'], { cwd: repo, stdio: 'ignore' });
execFileSync('git', ['config', 'user.email', 'test@example.com'], { cwd: repo, stdio: 'ignore' });
writeFileSync(join(repo, 'health.txt'), 'init\n');
execFileSync('git', ['add', '.'], { cwd: repo, stdio: 'ignore' });
execFileSync('git', ['commit', '-m', 'init'], { cwd: repo, stdio: 'ignore' });

symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
const scriptPath = join(dir, 'turns.json');
const changeRequested = join(dir, 'change-requested');
writeFileSync(scriptPath, JSON.stringify({
  Rhea: [[{ mcp: 'issue_report', args: { status: 'done', summary: 'ok' } }]],
}));
const env = {
  ...process.env,
  HOME: join(dir, 'home'),
  PATH: `${join(dir, 'bin')}:/usr/bin:/bin`,
  LEGOS_FAKE_SCRIPT: scriptPath,
};

let browser;
try {
  const daemonPort = await freePort();
  const webPort = await freePort();
  const origin = `http://127.0.0.1:${daemonPort}`;
  const web = `http://127.0.0.1:${webPort}`;
  const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
  const code = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
  children.push(spawn(studio, ['serve'], { env, stdio: 'ignore' }));
  children.push(spawn(
    join(root, 'web/node_modules/.bin/vite'),
    ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'],
    { cwd: join(root, 'web'), stdio: 'ignore' },
  ));
  for (const url of [`${origin}/api/v1/health`, web]) {
    for (let attempt = 0; ; attempt++) {
      try { if ((await fetch(url)).ok) break; } catch { /* starting */ }
      assert(attempt < 200, `${url} did not start`);
      await sleep(100);
    }
  }

  let token;
  async function request(path, { method = 'GET', body, expect = 200, headers = {} } = {}) {
    const response = await fetch(`${origin}/api/v1${path}`, {
      method,
      body: body !== undefined ? JSON.stringify(body) : undefined,
      headers: {
        'content-type': 'application/json',
        ...(token && { authorization: `Bearer ${token}` }),
        ...headers,
      },
    });
    const data = await response.json().catch(() => null);
    assert.equal(response.status, expect, `${method} ${path}: ${JSON.stringify(data)}`);
    return { data, etag: response.headers.get('etag') };
  }

  async function waitFor(read, ready, label) {
    for (let attempt = 0; attempt < 200; attempt++) {
      const value = await read();
      if (ready(value)) return value;
      await sleep(100);
    }
    throw new Error(`Timed out: ${label}`);
  }

  const { data: pair } = await request('/pair', {
    method: 'POST',
    body: { code, device_name: 'F7 UI', platform: 'macos' },
    expect: 201,
  });
  token = pair.token;

  const { data: space } = await request('/spaces', {
    method: 'POST',
    body: { name: 'Payments platform', budget_monthly_usd: 300 },
    expect: 201,
  });
  await request(`/spaces/${space.id}/sources`, {
    method: 'POST',
    body: { kind: 'repo', name: 'payments-api', path: repo },
    expect: 201,
  });

  // Org chart: human <- Rhea <- Kai <- Tess, and Iris -> Rhea
  const { data: rhea } = await request('/agents', {
    method: 'POST',
    body: {
      name: 'Rhea',
      role: 'lead',
      title: 'Lead Planner & Orchestrator',
      reports_to: 'human',
      engine_id: 'eng_codex',
      space_ids: [space.id],
      can_lead: true,
      can_delegate: true,
      budget_monthly_usd: 200,
    },
    expect: 201,
  });
  const { data: kai } = await request('/agents', {
    method: 'POST',
    body: {
      name: 'Kai',
      role: 'builder',
      title: 'Senior Go Builder',
      reports_to: rhea.id,
      engine_id: 'eng_codex',
      space_ids: [space.id],
      can_lead: false,
      can_delegate: true,
      budget_monthly_usd: 150,
    },
    expect: 201,
  });
  const { data: iris } = await request('/agents', {
    method: 'POST',
    body: {
      name: 'Iris',
      role: 'reviewer',
      title: 'Security & Diff Reviewer',
      reports_to: rhea.id,
      engine_id: 'eng_codex',
      space_ids: [space.id],
      can_lead: false,
      can_delegate: true,
      budget_monthly_usd: 120,
    },
    expect: 201,
  });
  const { data: tess } = await request('/agents', {
    method: 'POST',
    body: {
      name: 'Tess',
      role: 'tester',
      title: 'QA & Release Engineer',
      reports_to: kai.id,
      engine_id: 'eng_codex',
      space_ids: [space.id],
      can_lead: false,
      can_delegate: false,
      budget_monthly_usd: 80,
    },
    expect: 201,
  });

  // Verify cycle rejection (Rhea -> Tess closes a 3-node cycle)
  const { etag: rheaEtag } = await request(`/agents/${rhea.id}`);
  const { data: cycleErr } = await request(`/agents/${rhea.id}`, {
    method: 'PATCH',
    headers: { 'if-match': rheaEtag },
    body: { reports_to: tess.id },
    expect: 422,
  });
  assert.equal(cycleErr.code, 'validation_failed');
  step('org chart tree created and reports_to cycle rejected with 422');

  await request('/engines/eng_codex/test', { method: 'POST', body: {} });

  // Flow 1: Propose a code goal where Kai edits, sends REVIEW_REQUEST -> Iris answers -> fix via CHANGE_REQUEST
  writeFileSync(scriptPath, JSON.stringify({
    Rhea: [[{
      mcp: 'goal_propose',
      args: {
        title: 'Add /healthz endpoint',
        type: 'code',
        // The check waits, or its automatic fix races with the CHANGE_REQUEST below and still uses Kai's first script.
        checks: [{ kind: 'command', spec: { run: `while [ ! -e '${changeRequested}' ]; do sleep 0.05; done; grep -q '^ok$' health.txt` } }],
        issues: [{
          key: 'impl',
          agent: 'Kai',
          kind: 'edit',
          source: 'payments-api',
          title: 'Implement /healthz handler',
          brief: 'Write health.txt and request review.',
        }],
      },
    }]],
  }));
  const f7Session = (await request(`/spaces/${space.id}/sessions`, { method: 'POST', body: { mode: 'none', title: 'F7 goals' }, expect: 201 })).data;
  await request(`/sessions/${f7Session.id}/messages`, {
    method: 'POST',
    headers: { 'idempotency-key': 'f7-propose-healthz' },
    body: { text: 'Add /healthz endpoint' },
    expect: 202,
  });
  const [goal1] = await waitFor(
    async () => (await request(`/spaces/${space.id}/goals`)).data.items,
    (items) => items.length === 1,
    'code goal proposed',
  );
  const editIssueId = goal1.issues[0].id;

  // Script Kai to write draft + send REVIEW_REQUEST to Iris, and Iris to report a note
  writeFileSync(scriptPath, JSON.stringify({
    Kai: [[
      { write: { path: 'health.txt', content: 'draft\n' } },
      {
        mcp: 'a2a_send',
        args: {
          type: 'REVIEW_REQUEST',
          to: 'Iris',
          goal_id: goal1.id,
          summary: 'Review /healthz candidate diff',
          token_budget: 15000,
          input: { issue_id: editIssueId },
        },
      },
      { mcp: 'issue_report', args: { status: 'done', summary: 'Implemented draft' } },
    ]],
    Iris: [[
      {
        mcp: 'issue_report',
        args: {
          status: 'done',
          summary: 'Change draft to ok',
          verdict: 'changes',
          notes: [{ file: 'health.txt', line: 1, text: 'Must return ok' }],
        },
      },
    ]],
  }));
  await request(`/goals/${goal1.id}/start`, { method: 'POST', expect: 202 });
  await waitFor(
    async () => (await request(`/goals/${goal1.id}`)).data,
    (g) => g.issues.some((i) => i.kind === 'review' && i.status === 'done'),
    'Iris review issue done',
  );

  // Dispatch CHANGE_REQUEST to Kai to fix the review note and pass checks
  writeFileSync(scriptPath, JSON.stringify({
    Kai: [[
      { write: { path: 'health.txt', content: 'ok\n' } },
      { mcp: 'issue_report', args: { status: 'done', summary: 'Fixed health.txt to ok' } },
    ]],
  }));
  await request('/packets', {
    method: 'POST',
    body: {
      type: 'CHANGE_REQUEST',
      to_agent_id: kai.id,
      goal_id: goal1.id,
      summary: 'Update health.txt from draft to ok per review note',
      token_budget: 10000,
    },
    expect: 201,
  });
  writeFileSync(changeRequested, '');
  await waitFor(
    async () => (await request(`/goals/${goal1.id}`)).data,
    (g) => g.status === 'review',
    'code goal reaches review after fix',
  );
  step('REVIEW_REQUEST -> CHANGE_REQUEST -> builder fix -> checks pass');

  // Flow 2: Multi-hop ESCALATE_APPROVAL along reports_to (Tess -> Kai -> Rhea -> human)
  writeFileSync(scriptPath, JSON.stringify({
    Rhea: [[{
      mcp: 'goal_propose',
      args: {
        title: 'Verify prod webhook key',
        type: 'ops',
        checks: [],
        issues: [{
          key: 'coord',
          agent: 'Iris',
          kind: 'read',
          title: 'Coordinate prod check',
          brief: 'Delegate prod check to Tess',
        }],
      },
    }]],
  }));
  await request(`/sessions/${f7Session.id}/messages`, {
    method: 'POST',
    headers: { 'idempotency-key': 'f7-propose-esc' },
    body: { text: 'Verify prod webhook key' },
    expect: 202,
  });
  const goals2 = await waitFor(
    async () => (await request(`/spaces/${space.id}/goals`)).data.items,
    (items) => items.length === 2,
    'escalation goal proposed',
  );
  const escGoal = goals2.find((g) => g.id !== goal1.id);

  writeFileSync(scriptPath, JSON.stringify({
    Iris: [[{ mcp: 'issue_create', args: { title: 'Probe prod webhook', brief: 'Needs prod secret', assignee: 'Tess' } }]],
    Tess: [[{ mcp: 'issue_report', args: { status: 'blocked', reason: 'Missing prod webhook key' } }]],
    Kai: [[{ mcp: 'issue_report', args: { status: 'blocked', reason: 'Escalating prod key approval to Rhea' } }]],
    Rhea: [[{ mcp: 'issue_report', args: { status: 'blocked', reason: 'Only human board can approve prod webhook key' } }]],
  }));
  await request(`/goals/${escGoal.id}/start`, { method: 'POST', expect: 202 });
  await waitFor(
    async () => (await request(`/packets?goal_id=${escGoal.id}&type=ESCALATE_APPROVAL`)).data.items,
    (items) => items.some((p) => p.to?.kind === 'human' && p.status === 'awaiting'),
    'escalation reaches human one hop at a time',
  );

  const { data: allPackets } = await request('/packets?limit=100');
  const escHops = allPackets.items.filter((p) => p.goal_id === escGoal.id && p.type === 'ESCALATE_APPROVAL');
  assert.equal(escHops.length, 3, `expected 3 hops, got ${JSON.stringify(escHops)}`);
  step('ESCALATE_APPROVAL walked Tess -> Kai -> Rhea -> human one hop at a time');

  // Open UI in headless Chrome and verify Agents view in light and dark mode
  browser = await chromium.launch({ channel: 'chrome', headless: true });
  const context = await browser.newContext({ viewport });
  await context.addInitScript((value) => sessionStorage.setItem('legos.pairing', value), JSON.stringify({
    activeId: 'local',
    nodes: [{ id: 'local', name: 'Local', kind: 'local', origin, token, deviceId: pair.device.id }],
  }));
  const page = await context.newPage();
  await page.goto(web, { waitUntil: 'networkidle' });
  await page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Open organization' }).click();
  await page.getByRole('heading', { name: 'Org chart & structured A2A' }).waitFor();

  // Verify org chart shows all 4 agents and A2A bus shows packets with status
  for (const name of ['Human Board', 'Rhea', 'Kai', 'Iris', 'Tess']) {
    await page.getByText(name, { exact: false }).first().waitFor();
  }
  await page.getByText('REVIEW_REQUEST').first().waitFor();
  await page.getByText('CHANGE_REQUEST').first().waitFor();
  await page.getByText('ESCALATE_APPROVAL').first().waitFor();
  await page.getByText('Awaiting human approval').first().waitFor();

  await page.screenshot({ path: join(shots, 'f7-agents-light.png') });
  step('captured f7-agents-light.png');

  // Toggle dark mode and capture dark screenshot
  await page.getByRole('button', { name: 'Account menu' }).click();
  await page.locator('.account-menu').getByRole('button', { name: 'Dark theme', exact: true }).click();
  await sleep(200);
  await page.screenshot({ path: join(shots, 'f7-agents-dark.png') });
  step('captured f7-agents-dark.png');

  // Switch back to light mode and verify Agent roster tab
  await page.getByRole('button', { name: 'Account menu' }).click();
  await page.locator('.account-menu').getByRole('button', { name: 'Light theme', exact: true }).click();
  await page.getByRole('tab', { name: /Agent roster/ }).click();
  await page.getByText('Issues 7d').first().waitFor();
  await sleep(300);
  await page.screenshot({ path: join(shots, 'f7-roster-light.png') });
  step('captured f7-roster-light.png');

  // Switch back to Org chart & A2A, complete the awaiting human escalation via UI
  await page.getByRole('tab', { name: 'Org chart & A2A' }).click();
  writeFileSync(scriptPath, JSON.stringify({
    Tess: [[{ mcp: 'issue_report', args: { status: 'done', summary: 'Verified webhook key' } }]],
    Iris: [[{ mcp: 'issue_report', args: { status: 'done', summary: 'Prod check complete' } }]],
  }));
  const humanPkt = escHops.find((p) => p.to?.kind === 'human');
  await page.getByLabel(`Answer for ${humanPkt.id}`).fill('Approved: use vault key #42');
  await page.getByRole('button', { name: 'Complete', exact: true }).first().click();
  await waitFor(
    async () => (await request(`/packets/${humanPkt.id}`)).data,
    (p) => p.status === 'completed' && p.answer === 'Approved: use vault key #42',
    'human escalation completed from UI',
  );
  await waitFor(
    async () => (await request(`/goals/${escGoal.id}`)).data,
    (g) => g.status === 'review',
    'escalation goal resumed and reached review after UI answer',
  );
  step('human completed ESCALATE_APPROVAL from AgentsView UI and goal resumed to review');

  // Optional prototype comparison screenshots
  if (prototype) {
    const pPage = await browser.newPage({ viewport });
    await pPage.addInitScript(() => localStorage.setItem('legos.onboarded.v1', 'true'));
    await pPage.goto(prototype, { waitUntil: 'networkidle' });
    await pPage.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
    await pPage.getByRole('button', { name: 'Open organization' }).click();
    await pPage.getByRole('heading', { name: 'Org chart & structured A2A' }).waitFor();
    await sleep(300);
    await pPage.screenshot({ path: join(shots, 'f7-prototype-light.png') });
    await pPage.evaluate(() => document.documentElement.classList.add('dark'));
    await sleep(200);
    await pPage.screenshot({ path: join(shots, 'f7-prototype-dark.png') });
    step('captured prototype light & dark screenshots');
  }

  console.log('ALL F7 UI & E2E CHECKS PASSED');
} finally {
  if (browser) await browser.close();
  for (const child of children) child.kill('SIGTERM');
  rmSync(dir, { recursive: true, force: true });
}
