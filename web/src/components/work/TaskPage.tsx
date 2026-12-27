import { useEffect, useMemo, useState } from 'react';
import { ArrowLeft, Check, ExternalLink } from 'lucide-react';
import { Button, Composer, Segmented, Select, Status, Tag } from 'virtual:legos-design-system';
import { AgentIcon } from '../agents/AgentIcon';
import { PermissionCard, ToolGroup } from '../chat/ChatThread';
import { Markdown } from '../ui/Markdown';
import { TaskGraph } from './TaskGraph';
import { errorText, type Client, type Page, type Schema } from '../../lib/client';
import { shortTime, type Message } from '../../lib/conversations';
import { ACCEPT_LABEL, continueLimit, type Goal } from '../../lib/goals';
import { activity, steps, type Entry, type Job, type Task } from '../../lib/tasks';
import type { GoalAction } from './GoalCard';
import './tasks.css';

type Agent = Schema['Agent'];
type Tab = 'activity' | 'progress' | 'review';
type Props = {
  api: Client; task: Task; agents: Agent[]; spaceName?: string; from?: string; startJob?: string; permissions: Schema['PermissionRequest'][];
  onAction: (id: string, action: GoalAction) => Promise<void>; onStart: (task: Task) => Promise<void>; onDecline: (task: Task) => Promise<void>;
  onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
  onSession: (id: string) => void; onDiff: (goal: Goal) => void; onGoal: (goal: Goal) => void; onError: (message: string) => void;
};

/** `read` runs now, when `key` changes, and every few seconds while an agent works: jobs have no topic of their own yet. */
function usePolled<T>(read: () => Promise<T>, empty: T, key: string, live: boolean) {
  const [value, setValue] = useState(empty);
  useEffect(() => {
    let alive = true;
    const load = () => void read().then((next) => { if (alive) setValue(next); }).catch(() => undefined);
    load();
    const timer = live ? setInterval(load, 2500) : undefined;
    return () => { alive = false; clearInterval(timer); };
  }, [key, live]);
  return value;
}

const nameOf = (agents: Agent[], id: string) => id === 'you' ? 'You' : agents.find((agent) => agent.id === id)?.name || 'Agent';
const listed = (names: string[]) => names.length < 2 ? names[0] || 'An agent' : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;

export function TaskPage(props: Props) {
  const { api, task, agents, spaceName, from, permissions, onAnswer, onSession, onGoal, onError } = props;
  const [jobId, setJobId] = useState(props.startJob);
  const big = task.jobs.length > 1;
  const reviewable = Boolean(task.goal && (task.goal.checks?.length || task.goal.issues?.some((issue) => issue.review_notes?.length)));
  // Chosen when the page opens, so that it does not change under the reader.
  const [tab, setTab] = useState<Tab>(() => task.goal?.status === 'review' && reviewable ? 'review' : task.column === 'working' && big ? 'progress' : 'activity');
  const job = task.goal && task.jobs.find(({ id }) => id === jobId);
  const asked = permissions.filter((item) => item.state === 'pending' && task.jobs.some(({ id }) => id === item.issue_id));
  const spot = task.goal?.candidate?.branch || task.goal?.delivery?.branch;

  return <div className="task-page">
    <div className="task-scroll"><div className="task-column">
      <header className="task-head">
        <p>{spaceName}{task.sessionId && <> / <button type="button" className="task-link" onClick={() => onSession(task.sessionId!)}>{from || 'the chat it came from'}</button></>}
          {job && <> / <button type="button" className="task-link" onClick={() => setJobId(undefined)}>{task.title}</button></>}</p>
        <div><h1>{job ? job.title : task.title}</h1><Status state={job ? job.state : task.state}>{job ? job.label : task.label}</Status></div>
        <p>{listed([...new Set((job ? [job] : task.jobs).map((item) => item.agentId ? nameOf(agents, item.agentId) : item.agentName || 'Agent'))])}{spot && <> · <code>{spot}</code></>}</p>
      </header>
      {asked.map((item) => <PermissionCard key={item.id} value={item} agents={agents} onAnswer={onAnswer} />)}
      {job ? <JobView key={job.id} api={api} job={job} agents={agents} onBack={() => setJobId(undefined)} /> : <>
        <Steps task={task} />
        <Now {...props} onReview={reviewable ? () => setTab('review') : undefined} />
        {(big || reviewable) && <div className="task-tabs" role="tablist" aria-label="Parts of the task">
          {(['activity', ...(big ? ['progress'] : []), ...(reviewable ? ['review'] : [])] as Tab[]).map((name) =>
            <button key={name} type="button" role="tab" aria-selected={tab === name} onClick={() => setTab(name)}>{{ activity: 'Activity', progress: 'Progress', review: 'Review' }[name]}</button>)}
        </div>}
        {tab === 'progress' && big ? <TaskGraph jobs={task.jobs} agents={agents} onOpen={(id) => task.goal && setJobId(id)} />
          : tab === 'review' && reviewable && task.goal ? <Review api={api} goal={task.goal} agents={agents} onGoal={onGoal} onError={onError} />
            : <Activity api={api} task={task} agents={agents} onJob={(id) => task.goal && setJobId(id)} />}
      </>}
    </div></div>
    {task.goal && <Write api={api} goal={task.goal} task={task} job={job} agents={agents} onGoal={onGoal} onError={onError} />}
  </div>;
}

function Steps({ task }: { task: Task }) {
  return <ol className="task-steps" aria-label="Stages">{steps(task).map(({ label, state }, index) =>
    <li key={label} data-state={state} aria-current={state !== 'done' && state !== 'later' || (task.column === 'done' && index === 3) ? 'step' : undefined}>
      <span>{state === 'done' ? <Check size={12} aria-hidden /> : index + 1}</span>{label}
    </li>)}</ol>;
}

/** One sentence on who acts, and the only place with the decisions. */
function Now({ task, agents, onAction, onStart, onDecline, onSession, onDiff, onReview }: Props & { onReview?: () => void }) {
  const [busy, setBusy] = useState('');
  const { goal, handoff } = task;
  const working = task.jobs.filter(({ state }) => state === 'working');
  const names = [...new Set((working.length ? working : task.jobs).map((job) => job.agentId ? nameOf(agents, job.agentId) : job.agentName || 'Agent'))];
  const finished = task.jobs.filter(({ state }) => state === 'done').length;
  const open = (goal?.issues || []).flatMap((issue) => issue.review_notes || []).filter(({ state }) => state === 'open').length;
  const delivery = goal?.delivery;
  const more = goal && continueLimit(goal);
  const run = (name: string, work: () => Promise<unknown>) => { setBusy(name); void work().finally(() => setBusy('')); };
  const act = (action: GoalAction, label: string, icon?: 'play' | 'pause' | 'check' | 'x' | 'refresh', variant?: 'accent' | 'quiet' | 'ghost', className?: string) =>
    <Button key={action} size="sm" variant={variant} icon={icon} className={className} busy={busy === action} disabled={Boolean(busy)} onClick={() => run(action, () => onAction(task.id, action))}>{label}</Button>;

  let title = '', body: React.ReactNode, actions: React.ReactNode;
  if (task.column === 'planned') {
    title = 'Not started yet';
    body = handoff?.agent.placement === 'new' ? `${handoff.agent.name} is created when you start.` : `${listed(names)} will work on this. Nothing runs before you start it.`;
    actions = <><Button size="sm" variant="accent" icon="play" busy={busy === 'start'} disabled={Boolean(busy)} onClick={() => run('start', () => onStart(task))}>Start</Button>
      <Button size="sm" variant="ghost" className="ml-auto" busy={busy === 'decline'} disabled={Boolean(busy)} onClick={() => run('decline', () => onDecline(task))}>Remove</Button></>;
  } else if (handoff) {
    title = task.column === 'done' ? 'Done' : task.column === 'needs' ? `${handoff.agent.name} stopped` : `${handoff.agent.name} is working`;
    body = task.need;
    actions = handoff.session_id && <Button size="sm" variant="accent" icon="chat" onClick={() => onSession(handoff.session_id!)}>Open conversation</Button>;
  } else if (goal?.status === 'review') {
    title = delivery?.state === 'failed' ? 'The pull request could not be opened' : 'Ready. The decision is yours';
    body = delivery?.state === 'failed' ? delivery.error : <>{goal.checks?.length ? 'Every check passed. ' : ''}{open > 0 && <>The reviewer left {open === 1 ? 'one note' : `${open} notes`}. {onReview && <button type="button" className="task-link" onClick={onReview}>Read {open === 1 ? 'it' : 'them'} first</button>}</>}</>;
    actions = <>{delivery?.state === 'failed' ? act('publish', 'Try again', 'refresh', 'accent') : act('accept', ACCEPT_LABEL[goal.type || 'code'], 'check', 'accent')}
      {goal.candidate?.worktree_id && goal.candidate.sha && <Button size="sm" variant="quiet" icon="eye" onClick={() => onDiff(goal)}>See the changes</Button>}
      {act('cancel', 'Discard', undefined, 'ghost', 'ml-auto')}</>;
  } else if (task.column === 'needs') {
    title = 'Blocked. It needs you';
    body = task.need;
    actions = <>{more && act('limits', `Continue (${more.label})`, 'play', 'accent')}{act('cancel', 'Stop', 'x', 'ghost', 'ml-auto')}</>;
  } else if (task.column === 'working') {
    title = task.paused ? working.length ? `Pausing. ${listed(names)} ${names.length > 1 ? 'finish' : 'finishes'} first` : 'Paused'
      : goal?.phase === 'checking' && !working.length ? 'The checks are running' : working.length ? `${listed(names)} ${names.length > 1 ? 'are' : 'is'} working` : 'Waiting for a free agent';
    body = task.paused ? 'Nothing new starts until you resume.' : task.jobs.length > 1 && `${finished} of ${task.jobs.length} jobs done.`;
    actions = <>{task.paused ? act('resume', 'Resume', 'play', 'accent') : act('pause', 'Pause', 'pause')}{act('cancel', 'Stop', 'x', 'ghost', 'ml-auto')}</>;
  } else {
    title = goal?.status === 'discarded' ? 'Stopped' : delivery?.state === 'pr_open' ? `Pull request #${delivery.pr_number} is open` : 'Done';
    body = delivery?.state === 'pr_open' ? 'Review and merge it on GitHub.' : delivery?.state === 'branch_ready' ? `The branch ${delivery.branch} is ready. The repository has no remote.` : undefined;
    actions = delivery?.pr_url && <a className="task-link" href={delivery.pr_url} target="_blank" rel="noreferrer">Open the pull request <ExternalLink size={12} aria-hidden /></a>;
  }
  const face = working.length === 1 && agents.find(({ id }) => id === working[0].agentId);
  return <section className="task-now" data-state={task.state} aria-label="Now">
    <div role="status">{face && <AgentIcon agent={face} size="md" working />}<h2>{title}</h2></div>
    {body && <p>{body}</p>}
    {actions && <div className="task-actions">{actions}</div>}
  </section>;
}

const FILTERS: { value: string; label: string; has: (entry: Entry) => boolean }[] = [
  { value: 'all', label: 'All', has: () => true },
  { value: 'results', label: 'Results', has: ({ kind }) => ['Result', 'Verdict'].includes(kind) },
  { value: 'feedback', label: 'Feedback', has: ({ kind }) => ['Feedback', 'Blocked'].includes(kind) },
  { value: 'you', label: 'You', has: ({ from }) => from === 'you' },
];

function Activity({ api, task, agents, onJob }: { api: Client; task: Task; agents: Agent[]; onJob: (id: string) => void }) {
  const [filter, setFilter] = useState('all');
  const started = task.goal ? task.jobs.filter(({ state }) => state !== 'queued') : [];
  const key = `${task.id}:${task.jobs.map(({ id, state }) => id + state).join()}`;
  const { runs, notes } = usePolled(async () => {
    const all = await Promise.all(started.map(async ({ id }) => [id,
      (await api.request<Page<Schema['Run']>>(`/issues/${id}/runs`)).data.items || [],
      (await api.request<Page<Schema['IssueComment']>>(`/issues/${id}/comments`)).data.items || []] as const));
    return { runs: Object.fromEntries(all.map(([id, value]) => [id, value])), notes: Object.fromEntries(all.map(([id, , value]) => [id, value])) };
  }, { runs: {}, notes: {} } as { runs: Record<string, Schema['Run'][]>; notes: Record<string, Schema['IssueComment'][]> }, key, task.column === 'working');
  const entries = useMemo(() => activity(task, runs, notes), [task, runs, notes]);
  const [first] = task.jobs;
  const shown = entries.filter(FILTERS.find(({ value }) => value === filter)!.has);

  return <section className="task-activity" aria-label="Activity">
    {entries.length > 2 && <Segmented label="Show" value={filter} onChange={setFilter} options={FILTERS.map(({ value, label, has }) => ({ value, label: `${label} ${entries.filter(has).length}` }))} />}
    {filter === 'all' && first?.brief && <details className="task-brief-text" open={!entries.length}><summary>Brief</summary>
      {task.jobs.length > 1 ? <ol>{task.jobs.map((job) => <li key={job.id}><strong>{job.title}</strong> · {job.agentId ? nameOf(agents, job.agentId) : job.agentName}<Markdown text={job.brief} /></li>)}</ol> : <Markdown text={first.brief} />}
    </details>}
    {shown.map((entry) => {
      const face = agents.find(({ id }) => id === entry.from);
      return <article key={entry.id} data-kind={entry.kind}>
        {face ? <AgentIcon agent={face} size="md" /> : <span className="task-you" aria-hidden>You</span>}
        <div><p><strong>{nameOf(agents, entry.from)}</strong><span>to {nameOf(agents, entry.to)}</span><Tag>{entry.kind}</Tag><time dateTime={entry.at}>{shortTime(entry.at)}</time></p>
          <Markdown text={entry.text} />
          {entry.kind !== 'Note' && <button type="button" className="task-link" onClick={() => onJob(entry.jobId)}>See the conversation</button>}</div>
      </article>;
    })}
    {task.handoff && first.summary && <article data-kind="Result"><div><p><strong>{first.agentName}</strong><Tag>Result</Tag></p><Markdown text={first.summary} /></div></article>}
    {!shown.length && filter !== 'all' && <p className="text-body-sm text-[var(--muted)]">Nothing here.</p>}
  </section>;
}

function Review({ api, goal, agents, onGoal, onError }: { api: Client; goal: Goal; agents: Agent[]; onGoal: (goal: Goal) => void; onError: (message: string) => void }) {
  const [busy, setBusy] = useState('');
  const editable = goal.status === 'review' && goal.delivery?.state !== 'pending';
  const editor = goal.issues?.slice().reverse().find(({ kind, status }) => kind === 'edit' && status === 'done')?.agent_id;
  const notes = (goal.issues || []).flatMap((issue) => (issue.review_notes || []).map((note) => ({ ...note, by: issue.agent_id || '' })));
  const run = async (key: string, path: string, body?: unknown) => {
    setBusy(key);
    try {
      await api.request(path, 'POST', body);
      onGoal((await api.request<Goal>(`/goals/${goal.id}`)).data);
    } catch (error) { onError(errorText(error)); } finally { setBusy(''); }
  };
  const STATE = { pending: ['queued', 'Not run yet'], running: ['working', 'Running'], passed: ['done', 'Passed'], failed: ['failed', 'Failed'], cancelled: ['failed', 'Stopped'] } as const;
  return <section className="task-review" aria-label="Review">
    <h3>Checks</h3>
    {!goal.checks?.length && <p className="text-body-sm text-[var(--muted)]">This task has no checks.</p>}
    {goal.checks?.map((check) => {
      const [state, label] = STATE[check.state || 'pending'];
      const name = check.title || String(check.spec?.run || check.spec?.url || 'Review by an agent');
      return <details key={check.id} open={check.state === 'failed'}>
        <summary><code>{name}</code><Status state={state}>{label}</Status></summary>
        {check.evidence && <pre>{check.evidence}</pre>}
        <div className="task-actions">{check.candidate_sha && <span>Commit <code>{check.candidate_sha.slice(0, 8)}</code></span>}
          {editable && <Button size="sm" variant="quiet" icon="refresh" busy={busy === check.id} disabled={Boolean(busy)} onClick={() => void run(check.id!, `/checks/${check.id}/rerun`)}>Run again</Button>}</div>
      </details>;
    })}
    {notes.length > 0 && <h3>Notes of the reviewer</h3>}
    {notes.map((note) => <article key={note.id}>
      <p><strong>{nameOf(agents, note.by)}</strong><code>{note.file}{note.line ? `:${note.line}` : ''}</code>
        <Status state={note.state === 'open' ? 'needs' : 'done'}>{{ open: 'Open', fix: 'Sent back', accepted: 'Not a problem' }[note.state || 'open']}</Status></p>
      <Markdown text={note.text || ''} />
      {note.state === 'open' && editable && <div className="task-actions">
        <Button size="sm" icon="hammer" busy={busy === `fix${note.id}`} disabled={Boolean(busy)} onClick={() => void run(`fix${note.id}`, `/goals/${goal.id}/review-notes/${note.id}/resolve`, { action: 'fix', agent_id: editor })}>Fix it</Button>
        <Button size="sm" variant="ghost" busy={busy === `ok${note.id}`} disabled={Boolean(busy)} onClick={() => void run(`ok${note.id}`, `/goals/${goal.id}/review-notes/${note.id}/resolve`, { action: 'accept' })}>Not a problem</Button>
      </div>}
    </article>)}
  </section>;
}

const isWork = (type?: string) => type === 'tool' || type === 'thought';

function JobView({ api, job, agents, onBack }: { api: Client; job: Job; agents: Agent[]; onBack: () => void }) {
  const messages = usePolled(async () => (await api.request<Page<Message>>(`/issues/${job.id}/messages`)).data.items || [], undefined as Message[] | undefined, job.id + job.state, job.state === 'working');
  const agent = agents.find(({ id }) => id === job.agentId);
  return <section className="task-activity" aria-label={`Conversation of ${job.title}`}>
    <Button size="sm" variant="ghost" icon="arrowLeft" className="self-start" onClick={onBack}>Back to the task</Button>
    {job.brief && <details className="task-brief-text" open={!messages?.length}><summary>Brief</summary><Markdown text={job.brief} /></details>}
    {job.reason && <p className="goal-need">{job.reason}</p>}
    {messages?.map((message) => <article key={message.id}>
      {agent && <AgentIcon agent={agent} size="md" working={message.state === 'streaming'} />}
      <div><p><strong>{agent?.name || 'Agent'}</strong><time dateTime={message.created_at}>{shortTime(message.created_at)}</time></p>
        {message.parts.map((part, index) => {
          if (!isWork(part.type)) return part.text ? <Markdown key={index} text={part.text} /> : null;
          if (isWork(message.parts[index - 1]?.type)) return null;
          const end = message.parts.findIndex((next, at) => at > index && !isWork(next.type));
          return <ToolGroup key={index} parts={message.parts.slice(index, end < 0 ? undefined : end)} live={message.state === 'streaming' && end < 0} />;
        })}
        {message.error && <p className="goal-need">{message.error}</p>}</div>
    </article>)}
    {job.summary && <article data-kind="Result">{agent && <AgentIcon agent={agent} size="md" />}<div><p><strong>{agent?.name || 'Agent'}</strong><Tag>{job.kind === 'review' ? 'Verdict' : 'Result'}</Tag></p><Markdown text={job.summary} /></div></article>}
    {messages && !messages.length && <p className="text-body-sm text-[var(--muted)]">{agent?.name || 'The agent'} has not started this job.</p>}
  </section>;
}

/** What the owner can say depends on where the task is; it says what happens with it. */
function Write({ api, goal, task, job, agents, onGoal, onError }: { api: Client; goal: Goal; task: Task; job?: Job; agents: Agent[]; onGoal: (goal: Goal) => void; onError: (message: string) => void }) {
  const [text, setText] = useState('');
  const [choice, setChoice] = useState('');
  const [busy, setBusy] = useState(false);
  const review = goal.status === 'review' && goal.delivery?.state !== 'pending';
  const blocked = task.column === 'needs' && !review ? task.jobs.filter(({ state }) => state === 'needs') : [];
  const open = blocked.length ? blocked : task.column === 'working' ? task.jobs.filter(({ state }) => state === 'queued' || state === 'working') : [];
  const target = open.find(({ id }) => id === (job?.id || choice)) || (job ? undefined : open.find(({ state }) => state === 'working') || open[0]);
  if (!review && !target) return null;
  const name = target?.agentId ? nameOf(agents, target.agentId) : 'the agent';

  async function send(words: string) {
    if (busy) return;
    setBusy(true);
    try {
      if (review) onGoal((await api.request<Goal>(`/goals/${goal.id}/reopen`, 'POST', { text: words, agent_id: job?.kind === 'edit' ? job.agentId : undefined })).data);
      else if (blocked.length) await api.request(`/issues/${target!.id}/retry`, 'POST', { answer: words });
      else await api.request(`/issues/${target!.id}/comments`, 'POST', { body: words });
      if (!review) onGoal((await api.request<Goal>(`/goals/${goal.id}`)).data);
      setText('');
    } catch (error) { onError(errorText(error)); } finally { setBusy(false); }
  }
  return <div className="task-write">
    <Composer studio value={text} onChange={setText} onSend={(words: string) => void send(words)} disabled={busy} onAttach={null}
      ariaLabel={review ? 'Request changes' : blocked.length ? `Answer ${name}` : `Note for ${name}`}
      placeholder={review ? 'Request changes…' : blocked.length ? `Answer ${name}…` : `Leave a note for ${name}…`} />
    <div>{!job && !review && open.length > 1 && <Select label="For" align="left" value={target!.id} onChange={setChoice} options={open.map((item) => ({ id: item.id, label: item.title, note: item.agentId && nameOf(agents, item.agentId) }))} />}
      <p>{review ? 'The work goes on with this, and the checks run again.' : blocked.length ? 'The job runs again with your answer.' : `${name} reads it when the next turn of this job starts.`}</p></div>
  </div>;
}
