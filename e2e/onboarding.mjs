import assert from 'node:assert/strict';

export async function startCodex(page) {
  await page.getByRole('heading', { name: 'Meet your teammate' }).waitFor();
  await page.getByRole('textbox', { name: /^Name/ }).fill('Codex');
  await page.getByRole('button', { name: /^Codex/ }).click();
  await page.getByRole('button', { name: /Start together/ }).click();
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
