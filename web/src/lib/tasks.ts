import type { Schema } from './client';
import type { Message } from './conversations.ts';
import { COLUMNS, COLUMN_LABEL, column, needsText, type Column, type Goal } from './goals.ts';

export type RunState = 'working' | 'needs' | 'done' | 'failed' | 'queued';
export type Issue = Schema['Issue'];
export type Job = {
  id: string; key: string; title: string; brief: string; agentId?: string; agentName?: string; kind: 'edit' | 'review' | 'read';
  state: RunState; label: string; after: string[]; reason?: string; summary?: string; usedTokens?: number | null;
  /** What it asked higher up when it was stuck, oldest first: each is the turn of a lead. */
  asked: Job[]; question?: string; feedback?: boolean;
  look?: boolean; repair?: Schema['Repair'];
  /** The owner's own words: what they wrote with Request changes. */
  yours?: boolean; files?: Schema['AttachedFile'][];
};
/** Work given to one agent or to several. Today it is stored as a goal or as a handoff. */
export type Task = {
  id: string; title: string; column: Column; state: RunState; label: string; spaceId?: string; sessionId?: string; leadId?: string;
  jobs: Job[]; looks: Job[]; need?: string; paused: boolean; goal?: Goal; handoff?: Schema['Handoff'];
};

const JOB: Record<NonNullable<Issue['status']>, [RunState, string]> = {
  todo: ['queued', 'Waiting'], in_progress: ['working', 'Working'], in_review: ['working', 'Reviewing'],
  done: ['done', 'Done'], blocked: ['needs', 'Blocked'], cancelled: ['failed', 'Stopped'],
};
/** The server appends the first eight characters of a ULID to its own issue keys. */
const added = (key: string) => /^(fix|review|followup)-[0-7][0-9A-HJKMNP-TV-Z]{7}$/.test(key);

function jobs(issues: Issue[]): Job[] {
  const all: Job[] = [];
  const open = new Set(issues.filter(({ status }) => status === 'todo' || status === 'in_progress').map(({ id }) => id));
  for (const issue of issues) {
    const key = issue.key || issue.id || '';
    const [state, label] = JOB[issue.status || 'todo'];
    const generated = !issue.blocked_by?.length && added(key);
    const waited = generated && new Set(all.flatMap(({ after }) => after));
    const asker = issue.escalates && all.find(({ id }) => id === issue.escalates);
    const job: Job = {
      id: issue.id || key, key, title: issue.title || key, brief: issue.brief || '', agentId: issue.agent_id || undefined, kind: issue.kind || 'edit', state, label,
      look: issue.look, repair: issue.repair,
      feedback: generated && !key.startsWith('review-'), yours: generated && key.startsWith('followup-'), files: issue.files,
      after: waited ? all.filter((job) => !waited.has(job.key)).map((job) => job.key) : issue.blocked_by || [],
      reason: issue.reason || undefined, summary: (issue.report?.summary as string | undefined) || undefined, usedTokens: issue.used_tokens ?? null, question: issue.question, asked: [],
    };
    if (!asker) { all.push(job); continue; }
    asker.asked.push(job);
    if (asker.state === 'needs' && open.has(issue.id)) Object.assign(asker, { state: 'queued', label: 'Waiting for an answer' });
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
    id: goal.id || '', title: goal.title || 'Task', column: at, state, label, spaceId: goal.space_id || undefined, sessionId: goal.session_id || undefined, leadId: goal.origin?.by === 'user' ? 'you' : goal.proposed_by,
    jobs: jobs(goal.issues || []), looks: jobs(goal.looks || []), need: needsText(goal), paused: Boolean(goal.paused) && goal.status === 'running', goal,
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
    looks: [], jobs: [{ id: handoff.id, key: handoff.id, title: handoff.title, brief: handoff.brief, agentId: agent.id || undefined, agentName: agent.name, kind: 'edit', state, label, after: [], asked: [], summary: handoff.result || undefined }],
  };
}

/** Whether a task still misses who does it or where, so that it cannot start. */
export const unready = (task: Task) => task.column === 'planned' && Boolean(task.goal) && (!task.spaceId || task.jobs.some(({ agentId }) => !agentId));

const REPAIR_KIND = {
  retry: { verb: 'Retry', label: 'Try again', icon: 'refresh' },
  continue: { verb: 'Continue', label: 'Continue', icon: 'play' },
  answer: { verb: 'Answer', label: 'Send answer', icon: 'check' },
  message: { verb: 'Message', label: 'Send and try again', icon: 'refresh' },
} as const;
const REPAIR_STATE = {
  pending: { badgeState: 'needs', badgeLabel: 'Needs you' },
  applied: { badgeState: 'done', badgeLabel: 'Applied' },
  outdated: { badgeState: 'queued', badgeLabel: 'Outdated' },
} as const;

/** Display metadata for a repair offer, or null for unknown kinds or states from a newer server. */
export function repairMeta(kind?: string, state?: string) {
  if (!kind || !state || !(kind in REPAIR_KIND) || !(state in REPAIR_STATE)) return null;
  return { ...REPAIR_KIND[kind as keyof typeof REPAIR_KIND], ...REPAIR_STATE[state as keyof typeof REPAIR_STATE] };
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

export type Entry = { id: string; at: string; from: string; to: string; kind: 'Task' | 'Feedback' | 'Note' | 'Retry' | 'Said' | 'Question' | 'Answer' | 'Blocked' | 'Result' | 'Verdict'; text: string; message?: Message; files?: Schema['AttachedFile'][] };
/** A message to a job, unread until a turn has begun with it. */
export type Note = Schema['IssueComment'];
export type Thread = { job: Job; n: number; entries: Entry[] };

/** A note waits only while its job can still read it; else it is an ordinary message. */
const waits = (task: Task, job: Job, { author, read_at }: Note) => author === 'user' && !read_at && task.goal?.status === 'running' && (job.look ? job.id === task.goal.current_look_id : job.state !== 'done' && job.state !== 'failed');

/** A message that a turn has read stands where that turn's answer begins, however close the two times are. */
function placeOf(note: Note, own: Message[]) {
  if (!note.read_at) return note.created_at;
  const read = Date.parse(note.read_at);
  const answer = own.find(({ author, state, completed_at, created_at }) => author.kind === 'agent' && (state === 'streaming' || Date.parse(completed_at || created_at || '') > read));
  return answer?.created_at && Date.parse(answer.created_at) < read ? answer.created_at : note.read_at;
}

/** The messages that no turn has read yet, oldest first. */
export function queued(task: Task, notes: Record<string, Note[]>) {
  return [...task.jobs, ...task.looks].flatMap((job) => [job, ...job.asked]).flatMap((job) => (notes[job.id] || []).filter((note) => waits(task, job, note)).map((note) => ({ id: `${job.id}:${note.id}`, at: note.created_at, from: 'you', text: note.body, files: note.files })))
    .sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
}

const wordsOf = (message: Message) => message.parts.flatMap((part) => part.type === 'text' && part.text || []).join('\n').trim();

/** Whether a job has begun, also when it waits for an answer now. */
export const begun = (job: Job) => job.state !== 'queued' || job.asked.length > 0;

/** What was said in every job that started, oldest job first. `you` is the owner. */
export function threads(task: Task, messages: Record<string, Message[]>, notes: Record<string, Note[]>): Thread[] {
  const said = (job: Job, to: string) => {
    const agent = job.agentId || '';
    const entry = (id: string, more: Omit<Entry, 'id'>): Entry => ({ id: `${job.id}:${id}`, ...more });
    const own = messages[job.id] || [];
    const last = own.at(-1);
    const start = own[0]?.created_at || task.goal?.started_at || task.handoff?.created_at || '';
    const end = last?.completed_at || last?.created_at || start;
    // Notes first: at the same time as an answer, the note stands before it.
    const entries = [
      ...(notes[job.id] || []).filter((note) => !waits(task, job, note)).map((note) => entry(note.id, { at: placeOf(note, own), from: note.author === 'user' ? 'you' : note.agent_id || agent, to: agent, kind: 'Note', text: note.body, files: note.files })),
      ...own.flatMap((message): Entry[] => {
        const by = message.author.kind;
        const text = wordsOf(message);
        // A handed-off session begins with the brief, which stands above already.
        if (by === 'system') return task.goal && text.startsWith('Retrying ') ? [entry(message.id, { at: message.created_at, from: '', to: '', kind: 'Retry', text })] : [];
        if (text === job.brief.trim()) return [];
        if (by === 'user') return [entry(message.id, { at: message.created_at, from: 'you', to: agent, kind: 'Note', text })];
        return [entry(message.id, { at: message.created_at, from: message.author.agent_id || agent, to, kind: 'Said', text, message })];
      }),
    ];
    return { agent, entry, entries, start, end, repeats: (text: string) => Boolean(last) && wordsOf(last!) === text };
  };
  const byTime = (entries: Entry[]) => entries.sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  // A job that never started is shown only for what was written to it and will not be read.
  const left = (job: Job) => (notes[job.id] || []).some((note) => !waits(task, job, note));
  const work = task.jobs.filter((job) => begun(job) || left(job)).map((job): Thread => {
    const lead = task.leadId || '';
    const { agent, entry, entries, start, end, repeats } = said(job, lead);
    if (!begun(job)) return { job, n: task.jobs.indexOf(job) + 1, entries: byTime(entries) };
    let asker = agent;
    const hops = job.asked.filter(begun).flatMap((ask) => {
      const hop = said(ask, asker);
      const from = asker;
      asker = hop.agent;
      return [hop.entry('asked', { at: hop.start, from, to: hop.agent, kind: 'Question', text: ask.question || ask.brief }), ...hop.entries,
        ...(ask.state === 'done' && ask.summary && !hop.repeats(ask.summary) ? [hop.entry('end', { at: hop.end, from: hop.agent, to: from, kind: 'Answer', text: ask.summary })] : [])];
    });
    // The answer of a lead was added to the brief for the agent; here it stands where it was given.
    const brief = job.asked.length ? job.brief.replace(/\n\nLead: [\s\S]*?(?=\n\n(?:Lead|Answer): |$)/g, '') : job.brief;
    const summary = job.summary?.trim();
    const stuck = job.asked.at(-1);
    const answer = job.state === 'needs' ? [entry('end', { at: end, from: stuck?.state === 'needs' ? stuck.agentId || '' : agent, to: 'you', kind: 'Blocked', text: stuck?.state === 'needs' ? stuck.reason || 'Blocked' : job.reason || task.need || 'Blocked' })]
      : job.state !== 'queued' && summary && !repeats(summary) ? [entry('end', { at: end, from: agent, to: lead, kind: job.kind === 'review' ? 'Verdict' : 'Result', text: summary })] : [];
    return { job, n: task.jobs.indexOf(job) + 1, entries: [
      entry('given', { at: start, from: job.yours ? 'you' : lead, to: agent, kind: job.yours ? 'Note' : job.feedback ? 'Feedback' : 'Task', text: brief || job.title, files: job.files }), ...byTime([...entries, ...hops]), ...answer] };
  }).sort((a, b) => Date.parse(a.entries[0].at) - Date.parse(b.entries[0].at) || a.n - b.n);
  return work.concat(task.looks.map((job, index) => ({
    job, n: work.length + index + 1, entries: byTime(said(job, 'you').entries),
  })));
}

/** Whom the box of a task page writes to: a job, a blocker of the task, or the review. */
export type Target = { mode: 'message' | 'answer' | 'review' | 'look'; id: string; job?: string; title: string; agentId?: string; who?: string; state: string; blocker?: Schema['Blocker'] };

/** A draft stays with whom it was written for, also when that has ended, until the server refuses it and there is another. */
export function targetOf(targets: Target[], { held, refused, choice, startJob }: { held?: Target; refused?: boolean; choice?: string; startJob?: string }): Target | undefined {
  if (held && !(refused && targets.length)) return targets.find(({ mode, id }) => mode === held.mode && id === held.id) || held;
  return targets.find(({ id }) => id === choice) || targets.find(({ job }) => job && job === startJob) || targets.find(({ mode, state }) => mode === 'message' && state === 'working') || targets[0];
}

/** What stays in the editor after `sent` went out: only what was typed since. */
export const afterSent = (now: string, sent: string) => !sent ? now : now.startsWith(sent) ? now.slice(sent.length).trimStart() : now;

type Keyed = { signature: string; files: unknown; key: string };
/** One key per message: the same words and files to the same target keep it, so that a retry is stored once. */
export function keyOf(last: Keyed | null, parts: unknown[], files: unknown): Keyed {
  const signature = JSON.stringify(parts);
  return last?.signature === signature && last.files === files ? last : { signature, files, key: crypto.randomUUID() };
}

/** A title from the first words of a brief, without the marks of markdown. */
export function titleOf(brief: string) {
  const line = brief.split('\n').map((text) => text.replace(/^\s*(?:#+|[-*+]|\d+[.)]|>)\s+/, '').replace(/(\*\*|\*|`)(\S(?:.*?\S)?)\1/g, '$2').trim()).find(Boolean) || '';
  return line.length <= 72 ? line.replace(/[.:;,]$/, '') : `${line.slice(0, 72).replace(/\s+\S*$/, '')}…`;
}

const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
/** From Monday, with the numbers that cron uses. */
export const WEEK = [1, 2, 3, 4, 5, 6, 0].map((day) => ({ id: String(day), label: DAYS[day].slice(0, 3), title: DAYS[day] }));

export function cronOf(repeat: string, time: string) {
  const [hour, minute] = time.split(':').map(Number);
  return `${minute} ${hour} * * ${{ day: '*', weekday: '1-5' }[repeat] ?? repeat}`;
}

/** The choices of the form that make this schedule; a schedule it cannot make has none. */
export function repeatOf(cron: string) {
  const match = cron.match(/^(\d{1,2}) (\d{1,2}) \* \* (\*|1-5|[0-6])$/);
  if (!match) return undefined;
  const [, minute, hour, days] = match;
  return { when: days === '*' ? 'day' : days === '1-5' ? 'weekday' : 'week', day: /^[0-6]$/.test(days) ? days : '1', time: `${hour.padStart(2, '0')}:${minute.padStart(2, '0')}` };
}

export function whenOf(cron: string) {
  const match = cron.match(/^(\d{1,2}) (\d{1,2}) \* \* (\*|1-5|[0-6])$/);
  if (!match) return cron;
  const [, minute, hour, days] = match;
  const name = days === '*' ? 'Every day' : days === '1-5' ? 'Every weekday' : `Every ${DAYS[Number(days)]}`;
  return `${name} at ${hour.padStart(2, '0')}:${minute.padStart(2, '0')}`;
}

export type Run = Schema['Run'];
export type JobUsage = {
  context: string;
  contextShort: string;
  contextUsed: number | null;
  contextSize: number | null;
  contextPercent: number | null;
  freeContext: number | null;
  freeContextPercent: number | null;
  contextDetail?: string;
  cache: string;
  cachePercent: number | null;
  cacheDetail?: string;
  cachedTokens: number | null;
  uncachedTokens: number | null;
  outputTokens: number | null;
  totalTokens: number | null;
  tokens: string;
  counted: number | null;
  turns: number;
  contextKnown: boolean;
  cacheKnown: boolean;
  tokensKnown: boolean;
};

export function shortCount(n: number) {
  if (n < 1000) return String(n);
  if (n < 100_000) return `${(n / 1000).toFixed(1).replace(/\.0$/, '')}k`;
  if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
}

function countedOf(usage: NonNullable<Run['usage']>) {
  const { total_tokens: total, input_tokens: input, output_tokens: output, cached_tokens: cached } = usage;
  if (total == null && input == null && output == null) return null;
  const c = cached ?? 0;
  if (total != null && total > 0) return Math.max(0, total - c + Math.trunc(c / 10));
  return (input ?? 0) + (output ?? 0) + Math.trunc(c / 10);
}

/** Context of the last settled turn, cache share over turns that sent one, and tokens counted (U4, U5). */
export function jobUsage(runs: Run[], fallbackUsed?: number | null): JobUsage {
  const ordered = [...runs].sort((a, b) => Date.parse(a.created_at || '') - Date.parse(b.created_at || '') || a.id.localeCompare(b.id));
  const settled = ordered.filter(({ state }) => !['queued', 'starting', 'running', 'cancelling'].includes(state || ''));
  const last = settled.at(-1);
  const used = last?.context_used ?? null;
  const size = last?.context_size ?? null;
  const contextKnown = used != null || size != null;
  const pct = used != null && size != null && size > 0 ? Math.min(100, Math.round((used / size) * 100)) : null;
  const freeContext = used != null && size != null && size > 0 ? Math.max(0, size - used) : null;
  const freeContextPercent = freeContext != null && size != null && size > 0 ? Math.round((freeContext / size) * 100) : null;
  const context = used != null && size != null ? `${shortCount(used)} / ${shortCount(size)}${pct != null ? ` (${pct}%)` : ''}`
    : used != null ? `${shortCount(used)} / unknown`
      : size != null ? `unknown / ${shortCount(size)}` : 'unknown';
  const contextShort = used != null && size != null ? `${shortCount(used)} / ${shortCount(size)}` : context;
  const contextDetail = used != null && size != null ? `${used.toLocaleString()} / ${size.toLocaleString()} tokens`
    : used != null ? `${used.toLocaleString()} tokens used, window size unknown`
      : size != null ? `Used unknown, window size ${size.toLocaleString()} tokens` : undefined;

  let cachedSum = 0;
  let cacheTotal = 0;
  let cacheTurns = 0;
  let uncachedSum = 0;
  let hasUncached = false;
  let outputSum = 0;
  let hasOutput = false;
  let totalSum = 0;
  let hasTotal = false;
  let countedSum = 0;
  let hasCounted = false;
  for (const item of ordered) {
    const u = item.usage;
    if (!u) continue;
    if (u.cached_tokens != null && u.total_tokens != null && u.total_tokens > 0) {
      cachedSum += u.cached_tokens;
      cacheTotal += u.total_tokens;
      cacheTurns += 1;
    }
    if (u.output_tokens != null) {
      outputSum += u.output_tokens;
      hasOutput = true;
    }
    if (u.total_tokens != null) {
      totalSum += u.total_tokens;
      hasTotal = true;
    }
    if (u.input_tokens != null || (u.total_tokens != null && u.cached_tokens != null)) {
      const unc = u.total_tokens != null && u.cached_tokens != null
        ? Math.max(0, u.total_tokens - u.cached_tokens - (u.output_tokens ?? 0))
        : (u.input_tokens ?? 0);
      uncachedSum += unc;
      hasUncached = true;
    }
    const c = countedOf(u);
    if (c != null) {
      countedSum += c;
      hasCounted = true;
    }
  }
  const cacheKnown = cacheTurns > 0 && cacheTotal > 0;
  const cachePercent = cacheKnown ? Math.round((Math.min(cachedSum, cacheTotal) / cacheTotal) * 100) : null;
  const cache = cachePercent != null ? `${cachePercent}%` : 'unknown';
  const cacheDetail = cacheKnown ? `${cachedSum.toLocaleString()} / ${cacheTotal.toLocaleString()} tokens from cache (${cacheTurns} ${cacheTurns === 1 ? 'turn' : 'turns'})` : undefined;
  const counted = hasCounted ? countedSum : fallbackUsed != null && fallbackUsed > 0 ? fallbackUsed : null;
  const tokensKnown = counted != null;
  const tokens = tokensKnown ? counted.toLocaleString() : 'unknown';
  return {
    context, contextShort, contextUsed: used, contextSize: size, contextPercent: pct, freeContext, freeContextPercent, contextDetail,
    cache, cachePercent, cacheDetail,
    cachedTokens: cacheKnown ? cachedSum : null,
    uncachedTokens: hasUncached ? uncachedSum : null,
    outputTokens: hasOutput ? outputSum : null,
    totalTokens: hasTotal ? totalSum : null,
    tokens, counted, turns: settled.length, contextKnown, cacheKnown, tokensKnown,
  };
}
