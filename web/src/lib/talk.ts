import { applyDelta, mergeMessage, type Message } from './conversations.ts';
import type { Schema } from './client.ts';
import type { StreamEvent } from './stream.ts';

type Apply<T> = (items: T[], frame: StreamEvent) => T[];
/** A list that is loaded and then follows the stream. `at` is the event up to which the last load knew it, `since` what was heard after. */
export type Live<T> = { items?: T[]; at: number; since: StreamEvent[] };

export const unread = <T>(): Live<T> => ({ at: 0, since: [] });

export function heard<T>(live: Live<T>, frame: StreamEvent, apply: Apply<T>): Live<T> {
  if (frame.seq <= (live.since.at(-1)?.seq ?? live.at)) return live;
  return { ...live, items: live.items && apply(live.items, frame), since: [...live.since, frame] };
}

/** What was heard after the list was read stays; a list older than the one shown is dropped. */
export function loaded<T>(live: Live<T>, items: T[], seq: number, apply: Apply<T>): Live<T> {
  if (live.items && seq < live.at) return live;
  const since = live.since.filter((frame) => frame.seq > seq);
  return { items: since.reduce(apply, items), at: seq, since };
}

export const applyMessage: Apply<Message> = (items, { type, data }) => type === 'message.delta' ? applyDelta(items, data as Parameters<typeof applyDelta>[1])
  : type === 'message.created' || type === 'message.completed' ? mergeMessage(items, data as Message) : items;

export const applyNote: Apply<Schema['IssueComment']> = (items, { type, data }) => {
  if (!type.startsWith('issue.comment')) return items;
  const note = data as Schema['IssueComment'];
  return [...items.filter(({ id }) => id !== note.id), note].sort((a, b) => a.seq - b.seq);
};

export const applyRun: Apply<Schema['Run']> = (items) => items;
