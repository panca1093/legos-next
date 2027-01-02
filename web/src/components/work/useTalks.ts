import { useCallback, useEffect, useRef, useState } from 'react';
import { errorText, type Client, type Page } from '../../lib/client';
import type { Message } from '../../lib/conversations';
import type { StreamEvent } from '../../lib/stream';
import { applyMessage, applyNote, applyRun, heard, loaded, unread, type Live } from '../../lib/talk';
import type { Note, Run, Task } from '../../lib/tasks';
import type { Watch } from '../app/useLiveData';

type Talk = { messages: Live<Message>; notes: Live<Note>; runs: Live<Run> };
const SILENT: Talk = { messages: unread(), notes: unread(), runs: unread() };
/** Leaves room among the 128 topics of the stream for those of the workspace. */
const MOST = 100;

/** The conversations of the jobs of a task: loaded, then followed on the stream while the page is open. */
export function useTalks(api: Client, task: Task, watch: Watch, onError: (message: string) => void) {
  const [talks, setTalks] = useState<Record<string, Talk>>({});
  const jobs = [...task.looks.slice().reverse(), ...task.jobs.flatMap((job) => [job, ...job.asked])];
  const session = task.handoff?.session_id;
  // The current lead conversation can take another message after a completed turn.
  const open = jobs.filter(({ state, id }) => state !== 'done' || id === task.goal?.current_look_id).slice(0, MOST);
  const topics = task.goal ? open.map(({ id }) => `issue:${id}`) : session ? [`session:${session}`] : [];
  const key = `${task.id}:${session}:${jobs.map(({ id, state }) => id + state).join()}`;
  const latest = useRef({ jobs, goal: Boolean(task.goal), session, onError });
  latest.current = { jobs, goal: Boolean(task.goal), session, onError };
  /** Jobs that were loaded after they were over. */
  const over = useRef(new Set<string>());

  const change = useCallback((id: string, next: (talk: Talk) => Talk) => setTalks((all) => ({ ...all, [id]: next(all[id] || SILENT) })), []);
  const items = useCallback(<T,>(path: string) => api.request<Page<T>>(path).then(({ data, seq }) => ({ items: data.items || [], seq })), [api]);
  const fail = useCallback((error: unknown) => latest.current.onError(errorText(error)), []);
  const loadNotes = useCallback((id: string) => items<Note>(`/issues/${id}/comments`)
    .then(({ items, seq }) => change(id, (talk) => ({ ...talk, notes: loaded(talk.notes, items, seq, applyNote) }))), [items, change]);
  const loadRuns = useCallback((id: string, path: string) => items<Run>(path)
    .then(({ items, seq }) => change(id, (talk) => ({ ...talk, runs: loaded(talk.runs, items, seq, applyRun) }))), [items, change]);
  const load = useCallback(() => {
    const { jobs, goal, session } = latest.current;
    for (const { id, state, look } of jobs) {
      if (over.current.has(id)) continue;
      const path = goal ? `/issues/${id}/messages` : session && `/sessions/${session}/messages?limit=200&latest=true`;
      const runsPath = goal ? `/issues/${id}/runs` : session && `/runs?session_id=${encodeURIComponent(session)}&chat_kind=session&limit=100`;
      void Promise.all([
        path && items<Message>(path).then(({ items, seq }) => change(id, (talk) => ({ ...talk, messages: loaded(talk.messages, items, seq, applyMessage) }))),
        goal && loadNotes(id),
        runsPath && loadRuns(id, runsPath),
      ]).then(() => { if (state === 'done' && !look) over.current.add(id); }).catch(fail);
    }
  }, [items, change, loadNotes, loadRuns, fail]);

  // Listens before it loads, so that nothing falls between the two.
  const listening = topics.join();
  useEffect(() => {
    if (!listening) return;
    return watch({
      topics: listening.split(','),
      reload: load,
      event: (frame: StreamEvent) => {
        const { goal, session } = latest.current;
        const id = goal ? frame.topic.slice('issue:'.length) : latest.current.jobs[0]?.id;
        if (!id) return;
        change(id, (talk) => ({ messages: heard(talk.messages, frame, applyMessage), notes: heard(talk.notes, frame, applyNote), runs: talk.runs }));
        // A turn that begins has read what waited.
        if (frame.type === 'issue.state_changed') void loadNotes(id).catch(fail);
        if (frame.type === 'run.state_changed' || (!goal && frame.type === 'message.completed')) {
          const runsPath = goal ? `/issues/${id}/runs` : session && `/runs?session_id=${encodeURIComponent(session)}&chat_kind=session&limit=100`;
          if (runsPath) void loadRuns(id, runsPath).catch(fail);
        }
      },
    });
  }, [listening, watch, load, loadNotes, loadRuns, change, fail]);
  useEffect(load, [key, load]);

  const of = <K extends keyof Talk>(name: K) => Object.fromEntries(Object.entries(talks).map(([id, talk]) => [id, talk[name].items || []])) as Record<string, NonNullable<Talk[K]['items']>>;
  return { talks, messages: of('messages'), notes: of('notes'), runs: of('runs') };
}
