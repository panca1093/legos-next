import assert from 'node:assert/strict';
import { it } from 'node:test';
import { lastEffort, sessionEffort } from './effort.ts';

const lead = { id: 'agt_1', engine_id: 'eng_codex' };
const by = { agent_id: 'agt_1', engine_id: 'eng_codex' };

it('reads the level a session was given, alone or with a model', () => {
  assert.equal(sessionEffort({ effort: { id: 'medium', ...by } }, lead), 'medium');
  assert.equal(sessionEffort({ model: { id: 'large', effort_id: 'high', ...by } }, lead), 'high');
  assert.equal(sessionEffort({ effort: { id: 'low', ...by }, model: { id: 'large', effort_id: 'high', ...by } }, lead), 'low');
  assert.equal(sessionEffort({}, lead), undefined);
  assert.equal(sessionEffort(undefined, lead), undefined);
});

it('ignores a level that belongs to another agent or engine', () => {
  assert.equal(sessionEffort({ effort: { id: 'medium', ...by, agent_id: 'agt_2' } }, lead), undefined);
  assert.equal(sessionEffort({ effort: { id: 'medium', ...by, engine_id: 'eng_claude' } }, lead), undefined);
  assert.equal(sessionEffort({ effort: { id: 'medium', ...by } }, undefined), undefined);
});

it('starts a new session with the level of the newest session that has one', () => {
  const sessions = [
    { updated_at: '2026-12-24T10:00:00.000Z', effort: { id: 'low', ...by } },
    { id: 'ses_2', updated_at: '2026-12-26T10:00:00.000Z', effort: { id: 'medium', ...by } },
    { updated_at: '2026-12-26T12:00:00.000Z' },
    { updated_at: '2026-12-26T11:00:00.000Z', effort: { id: 'max', ...by, agent_id: 'agt_2' } },
  ];
  assert.deepEqual(lastEffort(sessions, lead), { level: 'medium', choice: 'ses_2:medium' });
  assert.equal(lastEffort([], lead), undefined);
});

it('does not offer a choice again that the engine refused, until there is a new one', () => {
  const refused = 'ses_1:high';
  const first = { id: 'ses_1', updated_at: '2026-12-26T10:00:00.000Z', effort: { id: 'high', ...by } };
  const without = { id: 'ses_2', updated_at: '2026-12-26T11:00:00.000Z' };
  assert.equal(lastEffort([first, without], lead, refused), undefined);
  assert.equal(lastEffort([{ ...first, effort: { id: 'low', ...by } }, without], lead, refused)?.level, 'low');
  assert.equal(lastEffort([first, { ...without, effort: { id: 'high', ...by } }], lead, refused)?.level, 'high');
});
