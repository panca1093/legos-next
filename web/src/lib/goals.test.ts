import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { Schema } from './client.ts';
import { answers, unblock, wayLabel, ways, type Goal } from './goals.ts';

const blocker = (more: Partial<Schema['Blocker']>, ...actions: Schema['BlockerAction'][]): Schema['Blocker'] => ({ cause: 'question', text: 'Why', actions, ...more });
const goal = (...blockers: Schema['Blocker'][]): Goal => ({
  id: 'gol_1', status: 'running', phase: 'blocked', limits: { tokens: 80_000, minutes: 30, max_parallel: 1 }, issues: [{ id: 'iss_1', token_budget: 10_000 }], blockers });

it('shows and sends each action as the server lists it', () => {
  const n = (value: number) => value.toLocaleString();
  const cases: [Schema['BlockerAction'], string, string, object?][] = [
    [{ kind: 'retry' }, 'Try again', '/issues/iss_1/retry'],
    [{ kind: 'raise_job_tokens', tokens: 90_000 }, `Continue (+${n(80_000)} tokens)`, '/issues/iss_1/retry', { token_budget: 90_000 }],
    [{ kind: 'raise_limits', minutes: 61 }, 'Continue (+31 minutes)', '/goals/gol_1/limits', { tokens: undefined, minutes: 61 }],
    [{ kind: 'raise_limits', tokens: 170_000, minutes: 60 }, `Continue (+${n(90_000)} tokens, +30 minutes)`, '/goals/gol_1/limits', { tokens: 170_000, minutes: 60 }],
    [{ kind: 'continue' }, 'Continue', '/goals/gol_1/resume'],
  ];
  for (const [action, label, path, body] of cases) {
    const value = goal(blocker({ issue_id: 'iss_1' }, action));
    const [way] = ways(value);
    assert.equal(wayLabel(value, way), label);
    assert.deepEqual(unblock('gol_1', way), body ? [path, body] : [path], label);
  }
});

it('answers a job, or the question itself when no job stands behind it', () => {
  const [job, chat] = answers(goal(blocker({ issue_id: 'iss_1', packet_id: 'pkt_1' }, { kind: 'answer' }), blocker({ packet_id: 'pkt_2' }, { kind: 'answer' }), blocker({ cause: 'cancelled' })));
  const sent = (value: Schema['Blocker']) => unblock('gol_1', { blocker: value, action: value.actions[0] }, 'Blue');
  assert.deepEqual([sent(job), sent(chat)], [['/issues/iss_1/retry', { answer: 'Blue' }], ['/packets/pkt_2/complete', { answer: 'Blue' }]]);
  assert.deepEqual(ways(goal(blocker({ cause: 'cancelled' }))), []);
});
