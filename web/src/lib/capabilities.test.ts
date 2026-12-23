import assert from 'node:assert/strict';
import { afterEach, describe, it } from 'node:test';
import { Client, copyCapability, moveCapability, patchMcpServer, setAgentAccess, setAgentTools, type Schema } from './client.ts';

type Call = { method: string; path: string; body?: unknown; ifMatch?: string | null };
const realFetch = globalThis.fetch;
afterEach(() => { globalThis.fetch = realFetch; });

// Network boundary fixture: answers are queued per "METHOD /path"; every request is recorded.
function daemon(routes: Record<string, Array<{ status?: number; json?: unknown; versioned?: boolean }>>) {
  const calls: Call[] = [];
  globalThis.fetch = (async (url: string, init: RequestInit) => {
    const path = new URL(url).pathname.replace('/api/v1', '');
    const method = init.method ?? 'GET';
    calls.push({ method, path, body: init.body ? JSON.parse(String(init.body)) : undefined, ifMatch: new Headers(init.headers).get('if-match') });
    const next = routes[`${method} ${path}`]?.shift();
    if (!next) return new Response(JSON.stringify({ title: 'unexpected' }), { status: 500 });
    return new Response(JSON.stringify(next.json ?? {}), { status: next.status ?? 200, headers: next.versioned === false ? undefined : { etag: '"v1"' } });
  }) as typeof fetch;
  return { api: new Client('http://127.0.0.1:7420', 't'), calls };
}

for (const [kind, id] of [['server', 'src-server'], ['skill', 'src-skill']] as const) {
  describe(`${kind} import`, () => {
    it('copy sends only the source and keeps the original', async () => {
      const { api, calls } = daemon({ 'POST /harness/found/copy': [{ json: { kind, id: 'x' } }] });
      await copyCapability(api, id);
      assert.deepEqual(calls.map((c) => [c.method, c.path, c.body]), [['POST', '/harness/found/copy', { source_id: id }]]);
    });

    it('move submits only the reviewed snapshot for the exact source', async () => {
      const { api, calls } = daemon({
        'POST /harness/found/move': [{ json: { status: 'moved', source_id: id, destination: { kind, id: 'x' } } }],
      });
      assert.deepEqual(await moveCapability(api, id, 'snap-1'), { kind: 'moved', detail: undefined });
      assert.deepEqual(calls.map((c) => [c.method, c.path, c.body]), [['POST', '/harness/found/move', { source_id: id, confirmation: 'snap-1' }]]);
    });

    for (const status of [403, 404, 409]) it(`a ${status} requires fresh review`, async () => {
      const { api } = daemon({
        'POST /harness/found/move': [{ status, json: { title: 'Conflict', detail: 'The source changed.' } }],
      });
      assert.deepEqual(await moveCapability(api, id, 'snap-1'), { kind: 'conflict', message: 'The source changed.' });
    });

    it('partial removal is reported and a freshly confirmed retry completes it', async () => {
      const { api, calls } = daemon({
        'POST /harness/found/move': [
          { json: { status: 'partial', detail: 'Could not remove.', source_id: id, destination: { kind, id: 'x' } } },
          { json: { status: 'moved', source_id: id, destination: { kind, id: 'x' } } },
        ],
      });
      assert.deepEqual(await moveCapability(api, id, 'snap-1'), { kind: 'partial', detail: 'Could not remove.' });
      assert.equal((await moveCapability(api, id, 'snap-2')).kind, 'moved');
      assert.deepEqual(calls.filter((c) => c.method === 'POST').map((c) => (c.body as { confirmation: string }).confirmation), ['snap-1', 'snap-2']);
    });
  });
}

describe('agent access', () => {
  it('allows one agent through scope with the current etag and keeps other overrides', async () => {
    const server = { id: 'mcp_1', scope: { harnesses: 'all', agents: { other: 'exclude' } } } as Schema['McpServer'];
    const { api, calls } = daemon({ 'GET /mcp-servers/mcp_1': [{ json: server }], 'PATCH /mcp-servers/mcp_1': [{ json: server }] });
    await setAgentAccess(api, server, 'ag_1', true);
    assert.equal(calls[1].ifMatch, '"v1"');
    assert.deepEqual(calls[1].body, { scope: { harnesses: 'all', agents: { other: 'exclude', ag_1: 'include' } } });
  });

  it('explicit exclusion overrides the harness default and preserves the latest grants', async () => {
    const server = { id: 'mcp_composio', scope: { harnesses: 'all', agents: { ag_1: 'include' } } } as Schema['McpServer'];
    const fresh = { ...server, scope: { harnesses: 'all', agents: { ag_1: 'include', ag_2: 'include' } } };
    const { api, calls } = daemon({ 'GET /mcp-servers/mcp_composio': [{ json: fresh }], 'PATCH /mcp-servers/mcp_composio': [{ json: server }] });
    await setAgentAccess(api, server, 'ag_1', false);
    assert.deepEqual(calls[1].body, { scope: { harnesses: 'all', agents: { ag_1: 'exclude', ag_2: 'include' } } });
  });
});

it('requires a new review when another client changed the scope', async () => {
  const { api, calls } = daemon({ 'GET /mcp-servers/shared': [{ json: { scope: { harnesses: [], agents: { kai: 'exclude' } } } }] });
  const reviewed = { scope: { harnesses: 'all' as const, agents: {} } };
  await assert.rejects(patchMcpServer(api, 'shared', { scope: { harnesses: [], agents: {} } }, reviewed), /changed/);
  assert.deepEqual(calls.map((call) => call.method), ['GET']);
});

describe('agent tool policy', () => {
  const path = '/mcp-servers/shared';

  it('rejects a draft after another client revokes the agent’s tools', async () => {
    const { api, calls } = daemon({ [`GET ${path}`]: [{ json: { tools_allowed: { rhea: [] } } }] });
    await assert.rejects(setAgentTools(api, 'shared', 'rhea', ['write'], ['search', 'write']), /tool policy changed/);
    assert.deepEqual(calls.map((call) => call.method), ['GET']);
  });

  it('rejects a tool update without an ETag', async () => {
    const { api, calls } = daemon({ [`GET ${path}`]: [{ json: { tools_allowed: {} }, versioned: false }] });
    await assert.rejects(setAgentTools(api, 'shared', 'rhea', [], undefined), /did not return a version/);
    assert.deepEqual(calls.map((call) => call.method), ['GET']);
  });

  it('preserves the latest choices for other agents and writes with If-Match', async () => {
    const { api, calls } = daemon({
      [`GET ${path}`]: [{ json: { tools_allowed: { rhea: ['search', 'write'], kai: [] } } }],
      [`PATCH ${path}`]: [{}],
    });
    await setAgentTools(api, 'shared', 'rhea', ['write'], ['search', 'write']);
    assert.deepEqual(calls[1], {
      method: 'PATCH',
      path,
      body: { tools_allowed: { rhea: ['write'], kai: [] } },
      ifMatch: '"v1"',
    });
  });
});
