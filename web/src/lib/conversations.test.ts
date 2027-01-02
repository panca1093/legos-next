import assert from 'node:assert/strict';
import { it } from 'node:test';
import { hideHandoffLead, mergeMessage, messageChrome, type Message } from './conversations.ts';

const msg = (id: string, seq: number, author: Message['author'], parts: Message['parts'], more: Partial<Message> = {}): Message => ({
  id, seq, session_id: 'ses_1', author, parts, state: 'completed', created_at: '2027-01-02T00:00:00Z', completed_at: '2027-01-02T00:00:01Z', ...more,
}) as Message;

it('O-C12: never labels system messages as Legos, separating legacy cards from quiet event lines', () => {
  const legacyCard = msg('m1', 1, { kind: 'system' }, [{ type: 'card', card: 'goal_proposal', ref: 'gol_1' }]);
  const eventLine = msg('m2', 2, { kind: 'system' }, [{ type: 'text', text: 'Started: Audit billing' }]);
  const agentOffer = msg('m3', 3, { kind: 'agent', agent_id: 'agt_rhea' }, [
    { type: 'text', text: 'Here is the plan.' },
    { type: 'card', card: 'goal_proposal', ref: 'gol_2' },
  ]);

  assert.deepEqual(messageChrome(legacyCard, undefined), { kind: 'system-card', showHeader: false, label: '' });
  assert.deepEqual(messageChrome(eventLine, undefined), { kind: 'system-event', showHeader: false, label: '' });
  assert.deepEqual(messageChrome(agentOffer, 'Rhea'), { kind: 'agent', showHeader: true, label: 'Rhea' });
});

it('O-C2/O-C6: hides synthetic handoff lead text only on legacy system messages, never on agent offers', () => {
  const legacy = msg('m1', 1, { kind: 'system' }, [
    { type: 'text', text: 'Offered handoff: Check migrations' },
    { type: 'card', card: 'handoff', ref: 'hof_1' },
  ]);
  const agent = msg('m2', 2, { kind: 'agent', agent_id: 'agt_rhea' }, [
    { type: 'text', text: 'I can hand this off to Other.' },
    { type: 'card', card: 'handoff', ref: 'hof_2' },
  ]);

  assert.equal(hideHandoffLead(legacy, 0, false), true);
  assert.equal(hideHandoffLead(legacy, 0, true), false);
  assert.equal(hideHandoffLead(agent, 0, false), false);
});

it('O-C14: live mergeMessage replaces streaming reply with attached card and marks standalone card withdrawn', () => {
  const standalone = msg('m1', 1, { kind: 'system' }, [{ type: 'card', card: 'goal_result', ref: 'gol_1' }]);
  const streaming = msg('m2', 2, { kind: 'agent', agent_id: 'agt_rhea' }, [{ type: 'text', text: 'Ready.' }], { state: 'streaming' });
  let list = [standalone, streaming];
  list = mergeMessage(list, { ...standalone, withdrawn: true } as Message);
  list = mergeMessage(list, {
    ...streaming,
    state: 'completed',
    parts: [{ type: 'text', text: 'Ready.' }, { type: 'card', card: 'goal_result', ref: 'gol_1' }],
  });
  const visible = list.filter((m) => !m.withdrawn);
  assert.equal(visible.length, 1);
  assert.equal(visible[0].id, 'm2');
  assert.equal(visible[0].parts.at(-1)?.card, 'goal_result');
});
