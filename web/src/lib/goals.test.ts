import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { Client, Schema } from './client.ts';
import { answers, criteriaOf, doneWhenItems, unblock, wayLabel, ways, whose, type Goal } from './goals.ts';

const blocker = (id: string, more: Partial<Schema['Blocker']>, ...actions: Schema['BlockerAction'][]): Schema['Blocker'] => ({ id, cause: 'question', text: 'Why', actions, ...more });
const goal = (...blockers: Schema['Blocker'][]): Goal => ({
  id: 'gol_1', status: 'running', phase: 'blocked', limits: { tokens: 80_000, minutes: 30, max_parallel: 1 },
  issues: [{ id: 'iss_1', title: 'Old prices', token_budget: 10_000 }, { id: 'iss_2', title: 'New prices' }], blockers });

it('names each button by what the server lists', () => {
  const n = (value: number) => value.toLocaleString();
  const cases: [Schema['BlockerAction'], string][] = [
    [{ kind: 'retry' }, 'Try again'],
    [{ kind: 'raise_job_tokens', tokens: 90_000 }, `Continue (+${n(80_000)} tokens)`],
    [{ kind: 'raise_limits', minutes: 61 }, 'Continue (+31 minutes)'],
    [{ kind: 'raise_limits', tokens: 170_000, minutes: 60 }, `Continue (+${n(90_000)} tokens, +30 minutes)`],
    [{ kind: 'continue' }, 'Continue'],
  ];
  for (const [action, label] of cases) {
    const value = goal(blocker('b', { issue_id: 'iss_1' }, action));
    assert.equal(wayLabel(value, ways(value)[0]), label);
  }
});

it('keeps answers apart from buttons, and offers nothing for a blocker without actions', () => {
  const value = goal(blocker('asks', {}, { kind: 'answer' }), blocker('gone', { cause: 'cancelled' }), blocker('broke', { cause: 'failed' }, { kind: 'retry' }));
  assert.deepEqual([answers(value).map(({ id }) => id), ways(value).map((way) => way.blocker.id)], [['asks'], ['broke']]);
});

it('sends which blocker and which action, and no amounts', async () => {
  const sent: unknown[] = [];
  const api = { request: async (...args: unknown[]) => { sent.push(args); return { data: goal() }; } } as unknown as Client;
  await unblock(api, 'gol_1', { blocker: blocker('limits', { cause: 'limits' }), action: { kind: 'raise_limits', minutes: 61 } });
  await unblock(api, 'gol_1', { blocker: blocker('pkt_1', {}), action: { kind: 'answer' } }, 'Blue');
  await unblock(api, 'gol_1', { blocker: blocker('pkt_1', {}), action: { kind: 'answer' } }, '', [{ name: 'a.txt', kind: 'file', files: [{ path: 'a.txt', data: 'aGk=' }] }]);
  assert.deepEqual(sent, [
    ['/goals/gol_1/unblock', 'POST', { blocker: 'limits', action: 'raise_limits', answer: undefined, attachments: undefined }],
    ['/goals/gol_1/unblock', 'POST', { blocker: 'pkt_1', action: 'answer', answer: 'Blue', attachments: undefined }],
    ['/goals/gol_1/unblock', 'POST', { blocker: 'pkt_1', action: 'answer', answer: undefined, attachments: [{ name: 'a.txt', kind: 'file', files: [{ path: 'a.txt', data: 'aGk=' }] }] }],
  ]);
});

it('names the job when one agent has several reasons', () => {
  const agents = [{ id: 'agt_kai', name: 'Kai' }, { id: 'agt_iris', name: 'Iris' }] as Schema['Agent'][];
  const value = goal(blocker('a', { agent_id: 'agt_kai', issue_id: 'iss_1' }), blocker('b', { agent_id: 'agt_kai', issue_id: 'iss_2' }), blocker('c', { agent_id: 'agt_iris' }));
  assert.deepEqual(value.blockers!.map((item) => whose(value, item, agents)), ['Old prices', 'New prices', 'Iris']);
});

it('A-C2, A-C3, A-C6: lists acceptance criteria above checks, or No criteria written when absent', () => {
  const readOnly: Goal = { id: 'gol_r', status: 'proposed', done_criteria: ['All prices listed', 'Currency noted'], checks: [] };
  assert.deepEqual(criteriaOf(readOnly), ['All prices listed', 'Currency noted']);
  assert.deepEqual(doneWhenItems(readOnly), [
    { text: 'All prices listed', state: 'pending', by: '' },
    { text: 'Currency noted', state: 'pending', by: '' },
  ]);

  const withChecks: Goal = {
    id: 'gol_c', status: 'running', done_criteria: ['hello.txt exists'],
    checks: [{ id: 'chk_1', kind: 'command', spec: { run: 'test -f hello.txt' }, state: 'passed' }, { id: 'chk_2', kind: 'review', spec: {}, state: 'pending' }],
  };
  assert.deepEqual(doneWhenItems(withChecks), [
    { text: 'hello.txt exists', state: 'pending', by: '' },
    { text: 'test -f hello.txt', state: 'met', by: 'command' },
    { text: 'review check', state: 'pending', by: 'review' },
  ]);

  const doneGoal: Goal = { id: 'gol_d', status: 'done', done_criteria: ['Done item'], checks: [] };
  assert.deepEqual(doneWhenItems(doneGoal), [{ text: 'Done item', state: 'met', by: '' }]);

  // Stored before (no done_criteria) and owner-written (empty done_criteria) both say No criteria written.
  for (const empty of [{ id: 'gol_old', status: 'proposed', checks: [] }, { id: 'gol_own', status: 'proposed', done_criteria: [], checks: [] }] as Goal[]) {
    assert.deepEqual(criteriaOf(empty), []);
    assert.deepEqual(doneWhenItems(empty), [{ text: 'No criteria written', state: 'pending', by: '' }]);
  }
  const oldWithCheck: Goal = { id: 'gol_old_chk', status: 'proposed', checks: [{ id: 'chk_1', kind: 'command', spec: { run: 'npm test' }, state: 'pending' }] };
  assert.deepEqual(doneWhenItems(oldWithCheck), [
    { text: 'No criteria written', state: 'pending', by: '' },
    { text: 'npm test', state: 'pending', by: 'command' },
  ]);
  // Fallback criteria from an older home draft still apply when goal.done_criteria is absent.
  assert.deepEqual(criteriaOf({ id: 'gol_draft', status: 'running' }, ['From draft']), ['From draft']);
});
