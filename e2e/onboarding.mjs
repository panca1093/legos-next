import assert from 'node:assert/strict';
import { chmodSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// G7 enables "Start with" only when `codex login status` reports signed in.
export function fakeCodexLogin(bin) {
  writeFileSync(join(bin, 'codex'), '#!/bin/sh\n[ "$*" = "login status" ] && { echo "Logged in using ChatGPT"; exit 0; }\nexit 1\n');
  chmodSync(join(bin, 'codex'), 0o755);
}

export async function startCodex(page) {
  await page.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
  await page.getByRole('textbox', { name: /^Agent name/ }).fill('Codex');
  await page.getByLabel('Harness').selectOption({ label: 'Codex' });
  await page.getByRole('button', { name: /^Start with / }).click();
  await page.getByLabel('Direct agents').getByText('Codex', { exact: true }).waitFor();
}

export async function addTestRepo(page, path) {
  const store = JSON.parse(await page.evaluate(() => sessionStorage.getItem('legos.pairing')));
  const { origin, token } = store.nodes.find(n => n.id === store.activeId);
  const api = async (route, body) => {
    const res = await fetch(origin + '/api/v1' + route, {
      method: body ? 'POST' : 'GET',
      headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
    assert.ok(res.ok, `${route} returned ${res.status}`);
    return res.json();
  };
  assert.deepEqual((await api('/spaces')).items, []);
  const [agent] = (await api('/agents')).items;
  const space = await api('/spaces', { name: 'My first space', agent_ids: [agent.id], lead_agent_id: agent.id });
  await api(`/spaces/${space.id}/sources`, { kind: 'repo', name: 'repo', path, base_branch: 'main' });
}
