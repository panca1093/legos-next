import type { Schema } from './client';
import { COLUMNS, COLUMN_LABEL, column, needsText, type Column, type Goal } from './goals.ts';

export type RunState = 'working' | 'needs' | 'done' | 'failed' | 'queued';
export type Issue = Schema['Issue'];
export type Job = {
  id: string; key: string; title: string; brief: string; agentId?: string; agentName?: string; kind: 'edit' | 'review' | 'read';
  state: RunState; label: string; after: string[]; reason?: string; summary?: string;
};
/** Work given to one agent or to several. Today it is stored as a goal or as a handoff. */
export type Task = {
  id: string; title: string; column: Column; state: RunState; label: string; spaceId?: string; sessionId?: string; leadId?: string;
  jobs: Job[]; need?: string; paused: boolean; goal?: Goal; handoff?: Schema['Handoff'];
};

const JOB: Record<NonNullable<Issue['status']>, [RunState, string]> = {
  todo: ['queued', 'Waiting'], in_progress: ['working', 'Working'], in_review: ['working', 'Reviewing'],
  done: ['done', 'Done'], blocked: ['needs', 'Blocked'], cancelled: ['failed', 'Stopped'],
};
/** The server names the issues that it adds itself. */
const added = (key: string) => /^(fix|review|followup)-/.test(key);

function jobs(issues: Issue[]): Job[] {
  const all: Job[] = [];
  for (const issue of issues) {
    const key = issue.key || issue.id || '';
    const [state, label] = JOB[issue.status || 'todo'];
    const waited = new Set(all.flatMap(({ after }) => after));
    all.push({
      id: issue.id || key, key, title: issue.title || key, brief: issue.brief || '', agentId: issue.agent_id, kind: issue.kind || 'edit', state, label,
      after: added(key) ? all.filter((job) => !waited.has(job.key)).map((job) => job.key) : issue.blocked_by || [],
      reason: issue.reason || undefined, summary: (issue.report?.summary as string | undefined) || undefined,
    });
  }
  return all;
}

function ofGoal(goal: Goal): Task {
  const at = column(goal) || 'done';
  const [state, label]: [RunState, string] = goal.status === 'discarded' ? ['failed', 'Stopped']
    : at === 'planned' ? ['queued', COLUMN_LABEL.planned]
      : at === 'done' ? ['done', COLUMN_LABEL.done]
        : at === 'needs' ? ['needs', goal.status === 'review' ? 'Ready for you' : 'Blocked']
          : goal.paused ? ['queued', 'Paused'] : ['working', goal.phase === 'checking' ? 'Checking' : COLUMN_LABEL.working];
  return {
    id: goal.id || '', title: goal.title || 'Task', column: at, state, label, spaceId: goal.space_id, sessionId: goal.session_id || undefined, leadId: goal.proposed_by,
    jobs: jobs(goal.issues || []), need: needsText(goal), paused: Boolean(goal.paused) && goal.status === 'running', goal,
  };
}

function ofHandoff(handoff: Schema['Handoff']): Task {
  const [at, state, label]: [Column, RunState, string] = handoff.state === 'pending' ? ['planned', 'queued', COLUMN_LABEL.planned]
    : handoff.status === 'done' ? ['done', 'done', COLUMN_LABEL.done]
      : handoff.status === 'failed' ? ['needs', 'needs', 'Failed'] : ['working', 'working', COLUMN_LABEL.working];
  const { agent } = handoff;
  return {
    id: handoff.id, title: handoff.title, column: at, state, label, spaceId: handoff.space_id || undefined, paused: false, handoff,
    sessionId: handoff.chat_kind === 'session' ? handoff.chat_external_id : undefined, leadId: agent.id || undefined,
    need: handoff.status === 'failed' ? handoff.error || 'Stopped' : undefined,
    jobs: [{ id: handoff.id, key: handoff.id, title: handoff.title, brief: handoff.brief, agentId: agent.id || undefined, agentName: agent.name, kind: 'edit', state, label, after: [], summary: handoff.result || undefined }],
  };
}

export const taskOf = (record: Goal | Schema['Handoff']): Task => 'chat_external_id' in record ? ofHandoff(record) : ofGoal(record);

export function tasksOf(goals: Goal[], handoffs: Schema['Handoff'][]): Task[] {
  return [...goals.filter((goal) => goal.outcome !== 'declined'), ...handoffs.filter((handoff) => handoff.state !== 'declined')].map(taskOf);
}

export function steps(task: Task): { label: string; state: 'done' | 'later' | RunState }[] {
  const at = COLUMNS.indexOf(task.column);
  return COLUMNS.map((name, index) => ({ label: COLUMN_LABEL[name], state: index < at ? 'done' : index > at ? 'later' : task.state }));
}

export type Node = { job: Job; column: number; row: number };

/** Every job right of all that it waits for. Edges are pairs of keys. */
export function graph(all: Job[]): { nodes: Node[]; edges: [string, string][] } {
  const byKey = new Map(all.map((job) => [job.key, job]));
  const depths = new Map<string, number>();
  const depth = (job: Job, seen: string[]): number => {
    const known = depths.get(job.key);
    if (known !== undefined) return known;
    const before = job.after.flatMap((key) => byKey.get(key) || []).filter(({ key }) => !seen.includes(key));
    const value = before.length ? 1 + Math.max(...before.map((item) => depth(item, [...seen, job.key]))) : 0;
    depths.set(job.key, value);
    return value;
  };
  const rows: number[] = [];
  const nodes = all.map((job) => {
    const at = depth(job, [job.key]);
    rows[at] = (rows[at] ?? -1) + 1;
    return { job, column: at, row: rows[at] };
  });
  return { nodes, edges: all.flatMap((job) => job.after.filter((key) => byKey.has(key)).map((key): [string, string] => [key, job.key])) };
}

export type Entry = { id: string; at: string; from: string; to: string; kind: string; text: string; jobId: string };
type Run = Pick<Schema['Run'], 'id' | 'agent_id' | 'created_at' | 'elapsed_ms'>;

/** The conversation between the agents of a task. `you` is the owner. */
export function activity(task: Task, runs: Record<string, Run[]>, notes: Record<string, Schema['IssueComment'][]>): Entry[] {
  const lead = task.leadId || '';
  const entries = task.jobs.flatMap((job, index) => {
    const agent = job.agentId || '';
    const own = runs[job.id] || [];
    const first = own[0]?.created_at;
    const said = (notes[job.id] || []).map((note): Entry => ({
      id: note.id, at: note.created_at, from: note.author === 'user' ? 'you' : note.agent_id || agent, to: agent, kind: 'Note', text: note.body, jobId: job.id,
    }));
    if (!first) return said;
    const last = own[own.length - 1];
    const end = new Date(Date.parse(last.created_at || first) + (last.elapsed_ms || 0)).toISOString();
    const entry = (part: string, more: Pick<Entry, 'at' | 'from' | 'to' | 'kind' | 'text'>): Entry => ({ id: `${job.id}:${part}`, jobId: job.id, ...more });
    const answer = job.state === 'needs' ? { kind: 'Blocked', text: job.reason || 'Blocked' } : job.summary && { kind: job.kind === 'review' ? 'Verdict' : 'Result', text: job.summary };
    return [
      entry('given', { at: first, from: lead, to: agent, kind: /^(fix|followup)-/.test(job.key) ? 'Feedback' : `Job ${index + 1}`, text: job.brief || job.title }),
      ...said,
      ...(answer ? [entry('said', { at: end, from: agent, to: lead, ...answer })] : []),
    ];
  });
  return entries.map((entry, index) => ({ entry, index })).sort((a, b) => Date.parse(a.entry.at) - Date.parse(b.entry.at) || a.index - b.index).map(({ entry }) => entry);
}

const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
export const REPEATS = [{ id: 'day', label: 'Every day' }, { id: 'weekday', label: 'Every weekday' }, ...[1, 2, 3, 4, 5, 6, 0].map((day) => ({ id: String(day), label: `Every ${DAYS[day]}` }))];

export function cronOf(repeat: string, time: string) {
  const [hour, minute] = time.split(':').map(Number);
  return `${minute} ${hour} * * ${{ day: '*', weekday: '1-5' }[repeat] ?? repeat}`;
}

export function whenOf(cron: string) {
  const match = cron.match(/^(\d{1,2}) (\d{1,2}) \* \* (\*|1-5|[0-6])$/);
  if (!match) return cron;
  const [, minute, hour, days] = match;
  const name = days === '*' ? 'Every day' : days === '1-5' ? 'Every weekday' : `Every ${DAYS[Number(days)]}`;
  return `${name} at ${hour.padStart(2, '0')}:${minute.padStart(2, '0')}`;
}
