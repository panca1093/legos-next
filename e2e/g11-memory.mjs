#!/usr/bin/env node
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { setTimeout as sleep } from 'node:timers/promises';

const { chromium } = createRequire(new URL('../web/package.json', import.meta.url))('playwright-core');
const run = process.argv[2];
assert(run && /^[\w.-]+$/.test(run));
const state = JSON.parse(readFileSync(join(tmpdir(), 'legos-verify-' + run, 'state.json')));
const { daemon_url: origin, token, evidence_dir: evidence } = state;
assert.equal(new URL(origin).hostname, '127.0.0.1');

async function api(path, body, method = body ? 'POST' : 'GET', extra = {}) {
  const response = await fetch(origin + '/api/v1' + path, {
    method, body: JSON.stringify(body),
    headers: { authorization: 'Bearer ' + token, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID(), ...extra },
  });
  assert(response.ok, method + ' ' + path + ' ' + response.status);
  return { data: await response.json(), etag: response.headers.get('etag') };
}
const create = async (path, body) => (await api(path, body)).data;
const notes = async (scope, id) => (await api('/memory?scope=' + scope + '&scope_id=' + id)).data.items;
async function completed(session) {
  for (let i = 0; i < 80; i++) {
    const { data } = await api('/sessions/' + session.id + '/messages');
    const turn = data.items.find(item => item.author.kind === 'agent' && item.state === 'completed');
    if (turn) return turn;
    await sleep(125);
  }
  assert.fail('Timed out waiting for fakeengine in ' + session.title);
}

const suffix = Date.now().toString().slice(-6);
const name = 'Learner' + suffix;
const peerName = 'Recall' + suffix;
const space = await create('/spaces', { name: 'Learning ' + suffix });
const other = await create('/spaces', { name: 'Independent ' + suffix });
const hire = (name, space_ids) => create('/agents', { name, role: 'builder', engine_id: 'eng_codex', space_ids, can_lead: true });
const lead = await hire(name, [space.id]);
const peer = await hire(peerName, [space.id, other.id]);
const session = (title, space_id, lead_agent_id) => create('/spaces/' + space_id + '/sessions', { mode: 'none', title: title + ' ' + suffix, lead_agent_id });
const source = await session('Learn conventions', space.id, lead.id);
const recall = await session('Recall conventions', space.id, peer.id);
const outside = await session('Outside space', other.id, peer.id);
const privateTitle = 'Private branches ' + suffix;
const sharedTitle = 'Update the existing PR branch for review fixes.';
const unverifiedTitle = 'Shared branches ' + suffix;
const prompt = 'Remember for this space: ' + sharedTitle;
const fixture = join(state.state_dir, 'turns.json');
const script = JSON.parse(readFileSync(fixture));
script[name] = [[
  { mcp: 'memory_save', args: { title: privateTitle, body: 'Check branch ancestry before opening a follow-up branch.' } },
  { mcp: 'memory_save', args: { scope: 'space', title: unverifiedTitle, body: sharedTitle, evidence: { kind: 'owner' } } },
  { text: 'Review convention recorded.' },
]];
script[peerName] = [[{ text: 'Recall review finished.' }]];
writeFileSync(fixture, JSON.stringify(script));

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(9000);
const workspace = page.getByRole('complementary', { name: 'Workspace inspector' });
const agentPanel = page.getByLabel(name + ' inspector', { exact: true });
const button = (root, name) => root.getByRole('button', { name, exact: typeof name === 'string' });
const tab = title => page.getByRole('tab', { name: title, exact: true });
const count = (panel, value) => value ? panel.getByText(value + ' saved', { exact: true }).waitFor()
  : panel.getByText('Nothing remembered yet', { exact: true }).waitFor();
const note = title => new RegExp('^' + title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
const openMemory = async () => {
  await tab('Files').click();
  await button(agentPanel, /^Memory/).click();
};
const inspector = button(page, 'Toggle inspector');
async function openSession(session) {
  if (await tab(session.title).count()) await tab(session.title).click();
  else await page.getByText(session.title, { exact: true }).first().click();
  if (await inspector.getAttribute('aria-expanded') === 'false') await inspector.click();
}
async function openFiles() {
  await page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  await button(page, 'View organization').click();
  await page.getByRole('tab', { name: /^Agent roster/ }).click();
  await button(page, 'Open ' + name).click();
  await agentPanel.waitFor();
}
async function checkSource(panel, title) {
  await button(panel, note(title)).click();
  await panel.getByText('By ' + name, { exact: true }).waitFor();
  await button(panel, 'Open source').click();
  await page.getByRole('tab', { name: source.title, exact: true, selected: true }).waitFor();
  await page.getByText(prompt, { exact: true }).waitFor();
}
const memoryRead = (scope, id) => url => url.pathname.endsWith('/api/v1/memory') &&
  url.searchParams.get('scope') === scope && url.searchParams.get('scope_id') === id && !url.searchParams.has('review');

async function checkRetry(open, panel, scope, id) {
  const matches = memoryRead(scope, id);
  // Fails every read until the alert shows: the hidden workspace panel and live refreshes read this scope too.
  await page.route(matches, route => route.fulfill({ status: 503, json: { detail: 'Fixture read failure' } }));
  await open();
  await panel.getByRole('alert').getByText(/Could not load memory/).waitFor();
  await page.unroute(matches);
  const delayed = Promise.withResolvers();
  const release = Promise.withResolvers();
  await page.route(matches, async route => {
    const response = await route.fetch();
    delayed.resolve();
    await release.promise;
    await route.fulfill({ response });
  }, { times: 1 });
  await button(panel, 'Retry').click();
  try {
    await delayed.promise;
    await panel.getByRole('status').filter({ hasText: 'Loading memory…' }).waitFor();
    assert.equal(await panel.getByText('Nothing remembered yet').count(), 0);
  } finally {
    release.resolve();
  }
  await count(panel, 1);
}

try {
  await page.addInitScript(value => sessionStorage.setItem('legos.pairing', value), JSON.stringify({ origin, token, deviceId: 'verify', kind: 'remote' }));
  await page.goto(state.web_url);
  await button(page, 'Sessions & code').click();
  await openSession(source);
  await button(page, 'Space memory').click();
  await count(workspace, 0);
  await workspace.getByText('Notes shared in this space show up here.').waitFor();
  await create('/sessions/' + source.id + '/messages', { text: prompt });
  const sourceTurn = await completed(source);
  await count(workspace, 1);
  await button(workspace, note(sharedTitle)).waitFor();
  assert.equal(await button(workspace, note(privateTitle)).count(), 0);
  const [shared] = await notes('space', space.id);
  assert.equal(shared.title, sharedTitle);
  assert.equal(await button(workspace, note(unverifiedTitle)).count(), 0);
  const [privateNote] = await notes('agent', lead.id);
  for (const note of [shared, privateNote]) {
    assert.equal(note.saved_by, 'agent:' + lead.id);
    assert.equal(note.source.chat_id, source.id);
    assert.equal(note.source.turn_id, sourceTurn.id);
  }
  await page.getByText(/^Saved memory ·/).click();
  await button(page, 'Saved in Space Memory').waitFor();
  await button(page, 'Saved in Agent Memory').waitFor();
  console.log('PASS AF-12 workspace reflection, receipt, live refresh, count, attribution and exact turn provenance');

  await openFiles();
  await checkRetry(openMemory, agentPanel, 'agent', lead.id);
  await checkSource(agentPanel, privateTitle);
  await openSession(recall);
  await button(page, 'Explorer').click();
  await checkRetry(() => button(page, 'Space memory').click(), workspace, 'space', space.id);
  await checkSource(workspace, sharedTitle);
  console.log('PASS AF-12 delayed loading, failed read, retry, saved counts and source navigation in Workspace inspector and direct-chat Agent Files');

  const matchesSpace = memoryRead('space', space.id);
  const captured = Promise.withResolvers();
  const release = Promise.withResolvers();
  await page.route(matchesSpace, async route => {
    const response = await route.fetch();
    captured.resolve();
    await release.promise;
    await route.fulfill({ response, headers: { ...response.headers(), 'x-verify-legos-stale': '1' } });
  }, { times: 1 });
  await button(page, 'Explorer').click();
  await button(page, 'Space memory').click();
  try {
    await captured.promise;
    const { etag } = await api('/memory/' + shared.id);
    await api('/memory/' + shared.id, { title: 'Updated ' + sharedTitle }, 'PATCH', { 'If-Match': etag });
    await button(workspace, note('Updated ' + sharedTitle)).waitFor();
    const stale = page.waitForResponse(response => response.headers()['x-verify-legos-stale'] === '1');
    release.resolve();
    await (await stale).finished();
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await button(workspace, note('Updated ' + sharedTitle)).waitFor();
  } finally {
    release.resolve();
  }
  console.log('PASS AF-12 a delayed prior response cannot overwrite a newer live refresh');

  const { etag } = await api('/memory/' + shared.id);
  await api('/memory/' + shared.id, { pinned: true }, 'PATCH', { 'If-Match': etag });
  await page.reload();
  const recallPrompt = 'Recall the review conventions for ' + suffix + '.';
  await openSession(recall);
  await create('/sessions/' + recall.id + '/messages', { text: recallPrompt });
  const recalled = await completed(recall);
  assert(recalled.memory.included.some(note => note.note_id === shared.id));
  assert(!recalled.memory.included.some(note => note.note_id === privateNote.id));
  await page.getByText('No new memory notes · 1 recalled').click();
  await button(page, 'Recalled from Space Memory').click();
  await button(workspace, note('Updated ' + sharedTitle)).waitFor();
  await page.screenshot({ path: join(evidence, 'af12-recalled-space-memory.png') });

  await openSession(outside);
  await create('/sessions/' + outside.id + '/messages', { text: recallPrompt });
  const excluded = await completed(outside);
  assert.deepEqual(excluded.memory.included, []);
  await count(workspace, 0);
  const promptLog = process.env.LEGOS_FAKE_PROMPT_LOG;
  if (promptLog && existsSync(promptLog)) {
    const log = readFileSync(promptLog, 'utf8').split('\n');
    const probes = log.filter(line => line.includes(recallPrompt));
    assert.equal(probes.length, 2);
    assert(probes[0].includes(sharedTitle));
    assert(!probes[0].includes(privateTitle));
    assert(!probes[1].includes(sharedTitle));
    assert(!probes[1].includes(privateTitle));
  }
  console.log('PASS AF-12 second-agent recall after reload and cross-space exclusion in prompt receipts');
} catch (error) {
  await page.screenshot({ path: join(evidence, 'af12-failure.png') });
  console.error((await page.locator('body').innerText()).slice(-1800));
  throw error;
} finally {
  await browser.close();
}
