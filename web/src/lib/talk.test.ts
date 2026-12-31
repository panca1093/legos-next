import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { Message } from './conversations.ts';
import type { StreamEvent } from './stream.ts';
import { quotesOf } from './conversations.ts';
import { applyMessage, applyNote, heard, loaded, unread, type Live } from './talk.ts';

const frame = (seq: number, type: string, data: unknown): StreamEvent => ({ op: 'event', seq, topic: 'issue:iss_1', type, data });
const answer = (text: string) => ({ id: 'msg_1', seq: 1, parts: [{ type: 'text', text }], state: 'streaming' }) as unknown as Message;
const piece = (seq: number, append: string) => frame(seq, 'message.delta', { message_id: 'msg_1', part_index: 0, append });
const words = (live: Live<Message>) => live.items?.map((message) => message.parts[0].text);
const hear = (live: Live<Message>, event: StreamEvent) => heard(live, event, applyMessage);
const load = (live: Live<Message>, items: Message[], seq: number) => loaded(live, items, seq, applyMessage);

it('M-C29: a list that arrives after a newer event keeps the event, and adds nothing twice', () => {
  // The list was read at 10; the pieces 10 and 11 came before it arrived.
  let live = hear(hear(unread<Message>(), piece(10, 'a')), piece(11, 'b'));
  assert.equal(live.items, undefined);
  live = load(live, [answer('a')], 10);
  assert.deepEqual(words(live), ['ab']);
  live = hear(hear(live, piece(11, 'b')), piece(9, 'x'));
  assert.deepEqual(words(live), ['ab']);
});

it('M-C29: an older list never replaces what is shown', () => {
  let live = load(unread<Message>(), [answer('ab')], 11);
  live = load(live, [answer('a')], 10);
  assert.deepEqual(words(live), ['ab']);
});

it('M-C14: pieces appear once and in order, also across a second load', () => {
  let live = hear(load(unread<Message>(), [answer('a')], 10), piece(12, 'b'));
  // Loaded again after a reconnect, with a list from before that piece, then from after it.
  assert.deepEqual(words(load(live, [answer('a')], 11)), ['ab']);
  live = load(live, [answer('abc')], 14);
  assert.deepEqual(words(hear(live, piece(13, 'c'))), ['abc']);
  assert.deepEqual(words(hear(live, piece(15, 'd'))), ['abcd']);
});

it('takes messages and notes of the stream by their id', () => {
  const created = applyMessage([], frame(1, 'message.created', answer('a')));
  assert.equal(applyMessage(created, frame(2, 'message.completed', answer('done'))).length, 1);
  const note = (id: string, seq: number, read_at: string | null) => ({ id, seq, read_at });
  const added = applyNote([note('b', 2, null)] as never, frame(3, 'issue.comment_added', note('a', 1, null)));
  assert.deepEqual(added.map(({ id }) => id), ['a', 'b']);
  assert.equal(applyNote(added, frame(4, 'issue.comment_read', note('a', 1, 'now')))[0].read_at, 'now');
  assert.equal(applyNote(added, frame(5, 'issue.state_changed', { issue_id: 'x' })), added);
});

it('M16: takes the quotes of a stored message back, for Edit', () => {
  const parts = [{ type: 'quote', text: 'one', message_id: 'msg_1' }, { type: 'quote', text: 'two' }, { type: 'text', text: 'words' }];
  assert.deepEqual(quotesOf({ parts } as Message), [{ text: 'one', message_id: 'msg_1' }, { text: 'two' }]);
});
