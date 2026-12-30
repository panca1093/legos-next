import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { Schema } from './client.ts';
import { looseQuestions, wayOn, type Goal } from './goals.ts';

const goal = (more: Partial<Goal> = {}, ...states: Schema['Issue']['status'][]): Goal => ({
  id: 'gol_1', status: 'running', phase: 'blocked', reason: 'auto-fix rounds used up', limits: { tokens: 80_000, minutes: 30, max_parallel: 1 }, used: { tokens: 10, minutes: 1 },
  issues: states.map((status) => ({ id: `iss_${status}`, agent_id: 'agt_kai', status })), ...more });

it('offers a blocked goal only what the server accepts', () => {
  const cases: [string, Goal, string | undefined, object?][] = [
    ['its check failed', goal({}, 'done'), 'Continue'],
    ['stopped before the first job', goal({}, 'todo'), 'Continue'],
    ['a job asks', goal({}, 'done', 'blocked'), undefined],
    ['a job still runs', goal({}, 'in_progress'), undefined],
    ['time used up, with another reason', goal({ used: { tokens: 10, minutes: 30.4 } }, 'done'), 'Continue (+30 minutes)', { minutes: 61 }],
    ['time used up, and a job asks', goal({ used: { tokens: 10, minutes: 30 } }, 'blocked'), 'Continue (+30 minutes)', { minutes: 60 }],
    ['tokens used up', goal({ used: { tokens: 80_000, minutes: 1 } }, 'done'), `Continue (+${(80_000).toLocaleString()} tokens)`, { tokens: 160_000 }],
    ['both used up', goal({ used: { tokens: 81_000, minutes: 30 } }, 'done'), `Continue (+${(80_000).toLocaleString()} tokens, +30 minutes)`, { tokens: 170_000, minutes: 60 }],
    ['no more time to give', goal({ limits: { tokens: 80_000, minutes: 1440, max_parallel: 1 }, used: { tokens: 10, minutes: 1440 } }, 'done'), undefined],
    ['a limit in the words only', goal({ reason: 'Time limit reached (30 of 30 minutes)' }, 'done'), 'Continue'],
    ['working', goal({ phase: 'working' }, 'todo'), undefined],
    ['ready', goal({ status: 'review', phase: null }, 'done'), undefined],
  ];
  for (const [name, value, label, body] of cases) assert.deepEqual([wayOn(value)?.label, wayOn(value)?.body], [label, body], name);
});

it('keeps a question apart unless its blocked goal answers it', () => {
  const question = (agent_id: string) => ({ id: 'pkt_1', goal_id: 'gol_1', from: { kind: 'agent', agent_id } }) as Schema['PacketQuestion'];
  const left = (value: Goal, by = 'agt_kai') => looseQuestions([question(by)], [value]).length;
  assert.equal(left(goal({}, 'blocked')), 0);
  assert.equal(left(goal({}, 'blocked'), 'agt_iris'), 1, 'another agent asks');
  assert.equal(left(goal({}, 'in_progress')), 1, 'its job still runs, so the task has no answer box');
  assert.equal(left(goal({ phase: 'working' }, 'blocked')), 1, 'the task is not under Needs you');
  assert.equal(left(goal({ id: 'gol_2' }, 'blocked')), 1, 'the question of another task');
});
