import assert from 'node:assert/strict';
import { beforeEach, it } from 'node:test';
import { activateNode, forgetNode, loadNodes, removeNode, saveNodes, upsertNode, type PairedNode } from './client.ts';

const node = (id: string, token: string): PairedNode =>
  ({ id, name: id, kind: 'remote', origin: `https://${id}.test`, token, deviceId: `dev_${token}` });
const kept = new Map<string, string>();
let calls: string[] = [];

beforeEach(() => {
  kept.clear();
  calls = [];
  Object.assign(globalThis, {
    localStorage: { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => kept.set(key, value), removeItem: (key: string) => kept.delete(key) },
    fetch: async (url: string, { method, headers }: { method: string; headers: Headers }) => {
      calls.push(`${method} ${url} ${headers.get('authorization')}`);
      throw new Error('the node is away');
    },
  });
});

const revoked = (id: string, token: string) => `DELETE https://${id}.test/api/v1/devices/dev_${token} Bearer ${token}`;

it('revokes the device of a node that is paired again, and of no other', async () => {
  await saveNodes({ activeId: 'x', nodes: [node('x', 'old'), node('y', 'y1')] });
  await upsertNode(node('x', 'new'));
  assert.deepEqual(calls, [revoked('x', 'old')]);
  await upsertNode(node('x', 'new'));
  assert.equal(calls.length, 1);
});

it('forgets and revokes the pairing that is kept now, also when the node is away', async () => {
  await saveNodes({ activeId: 'x', nodes: [node('x', 'from another tab'), node('y', 'y1')] });
  assert.deepEqual((await forgetNode('x'))?.nodes.map(({ id }) => id), ['y']);
  assert.deepEqual(calls, [revoked('x', 'from another tab')]);
  assert.equal(await forgetNode('y'), null);
  assert.equal(await forgetNode('y'), null);
  assert.equal(calls.length, 2);
});

it('switches without losing a node that another tab paired, and not to one that it forgot', async () => {
  await saveNodes({ activeId: 'x', nodes: [node('x', 'x1'), node('z', 'z1'), node('y', 'paired elsewhere')] });
  assert.equal((await activateNode('z'))?.activeId, 'z');
  assert.deepEqual((await loadNodes())?.nodes.map(({ id }) => id), ['x', 'z', 'y']);
  assert.equal((await activateNode('gone'))?.activeId, 'z');
});

it('drops a refused pairing, but not the one that another tab made meanwhile', async () => {
  await saveNodes({ activeId: 'x', nodes: [node('x', 'new')] });
  assert.equal((await removeNode('x', 'refused'))?.nodes[0].token, 'new');
  assert.equal(await removeNode('x', 'new'), null);
  assert.deepEqual(calls, []);
});
