import assert from 'node:assert/strict';
import { it } from 'node:test';
import { connectionHealth, scopeGrantsAgent } from './client.ts';

it('distinguishes enabled servers from successful, empty and failed probes', () => {
  const server = { enabled: true, status: 'connected' as const, latency_ms: null, tools: [] };
  assert.equal(connectionHealth(server), 'Untested');
  assert.equal(connectionHealth({ ...server, latency_ms: 0 }), 'Connected · 0 ms');
  assert.equal(connectionHealth({ ...server, status: 'error' }), 'Test failed');
  assert.equal(connectionHealth({ ...server, sign_in: 'sign_in_again' }), 'Sign in again');
  assert.equal(connectionHealth({ ...server, enabled: false }), 'Paused');
  assert.equal(connectionHealth({ ...server, transport: 'stdio', confirmed: false }), 'Unconfirmed');
});

it('uses explicit exceptions before default harness access', () => {
  const agent = { id: 'rhea', engine_id: 'codex' };
  assert.equal(scopeGrantsAgent(undefined, agent), true);
  assert.equal(scopeGrantsAgent({ harnesses: [], agents: {} }, agent), false);
  assert.equal(scopeGrantsAgent({ harnesses: ['claude'], agents: { rhea: 'include' } }, agent), true);
  assert.equal(scopeGrantsAgent({ harnesses: 'all', agents: { rhea: 'exclude' } }, agent), false);
});
