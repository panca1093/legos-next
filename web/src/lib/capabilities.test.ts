import assert from 'node:assert/strict';
import { afterEach, describe, it } from 'node:test';
import { Client, copyCapability, moveCapability, setAgentAccess, type Schema } from './client.ts';

type Call = { method: string; path: string; body?: unknown; ifMatch?: string | null };
const realFetch = globalThis.fetch;
afterEach(() => { globalThis.fetch = realFetch; });

// Network boundary fixture: answers are queued per "METHOD /path"; every request is recorded.
function daemon(routes: Record<string, Array<{ status?: number; json?: unknown }>>) {
  const calls: Call[] = [];
  globalThis.fetch = (async (url: string, init: RequestInit) => {
    const path = new URL(url).pathname.replace('/api/v1', '');
    const method = init.method ?? 'GET';
    calls.push({ method, path, body: init.body ? JSON.parse(String(init.body)) : undefined, ifMatch: new Headers(init.headers).get('if-match') });
    const next = routes[`${method} ${path}`]?.shift();
    if (!next) return new Response(JSON.stringify({ title: 'unexpected' }), { status: 500 });
    return new Response(JSON.stringify(next.json ?? {}), { status: next.status ?? 200, headers: { etag: '"v1"' } });
  }) as typeof fetch;
  return { api: new Client('http://127.0.0.1:7420', 't'), calls };
}

const found = (sourceId: string, confirmation?: string, kind: 'server' | 'skill' = 'server') => ({
  json: { items: [{ kind, name: sourceId, studio_matches: [], sources: [{ source_id: sourceId, harness: 'claude', access: 'copyable', has_env: false, has_headers: false, confirmation }] }] },
});

for (const [kind, id] of [['server', 'src-server'], ['skill', 'src-skill']] as const) {
  describe(`${kind} import`, () => {
    it('copy sends only the source and keeps the original', async () => {
      const { api, calls } = daemon({ 'POST /harness/found/copy': [{ json: { kind, id: 'x' } }] });
      await copyCapability(api, id);
      assert.deepEqual(calls.map((c) => [c.method, c.path, c.body]), [['POST', '/harness/found/copy', { source_id: id }]]);
    });

    it('move binds the fresh discovery confirmation to the exact source', async () => {
      const { api, calls } = daemon({
        'GET /harness/found': [found(id, 'snap-1', kind)],
        'POST /harness/found/move': [{ json: { status: 'moved', source_id: id, destination: { kind, id: 'x' } } }],
      });
      assert.deepEqual(await moveCapability(api, id), { kind: 'moved', detail: undefined });
      assert.deepEqual(calls[1].body, { source_id: id, confirmation: 'snap-1' });
    });

    it('move refuses a source that is no longer confirmable and sends nothing to remove it', async () => {
      const { api, calls } = daemon({ 'GET /harness/found': [found(id, undefined, kind)] });
      const result = await moveCapability(api, id);
      assert.equal(result.kind, 'conflict');
      assert.deepEqual(calls.map((c) => c.method), ['GET']);
    });

    it('a 409 from the daemon is a conflict that preserves the original', async () => {
      const { api } = daemon({
        'GET /harness/found': [found(id, 'snap-1', kind)],
        'POST /harness/found/move': [{ status: 409, json: { title: 'Conflict', detail: 'The source changed.' } }],
      });
      assert.deepEqual(await moveCapability(api, id), { kind: 'conflict', message: 'The source changed.' });
    });

    it('partial removal is reported and a freshly confirmed retry completes it', async () => {
      const { api, calls } = daemon({
        'GET /harness/found': [found(id, 'snap-1', kind), found(id, 'snap-2', kind)],
        'POST /harness/found/move': [
          { json: { status: 'partial', detail: 'Could not remove.', source_id: id, destination: { kind, id: 'x' } } },
          { json: { status: 'moved', source_id: id, destination: { kind, id: 'x' } } },
        ],
      });
      assert.deepEqual(await moveCapability(api, id), { kind: 'partial', detail: 'Could not remove.' });
      assert.equal((await moveCapability(api, id)).kind, 'moved');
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

  it('drawer checkbox revokes one agent and leaves the rest; Composio uses the same scope PATCH on its single server', async () => {
    const server = { id: 'mcp_composio', scope: { harnesses: 'all', agents: { ag_1: 'include', ag_2: 'include' } } } as Schema['McpServer'];
    const { api, calls } = daemon({ 'GET /mcp-servers/mcp_composio': [{ json: server }], 'PATCH /mcp-servers/mcp_composio': [{ json: server }] });
    await setAgentAccess(api, server, 'ag_1', false);
    assert.deepEqual(calls[1].body, { scope: { harnesses: 'all', agents: { ag_2: 'include' } } });
  });
});
