import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowLeft, Check, ExternalLink } from 'lucide-react';
import { AgentMark, Button, Checklist, ContextPopover, Icon, QueuedMessage, Segmented, Select, Status } from 'virtual:legos-design-system';
import { AgentIcon, characterFor } from '../agents/AgentIcon';
import { ChatComposer } from '../chat/ChatComposer';
import { MessageParts, PermissionCard } from '../chat/ChatThread';
import { encodeAttachments, type FileSelection } from '../chat/ComposerAttachments';
import { FileViews, type ViewedFile } from '../chat/FileView';
import { Markdown } from '../ui/Markdown';
import { TaskGraph } from './TaskGraph';
import { ApiError, errorText, type Client, type Schema } from '../../lib/client';
import { shortTime } from '../../lib/conversations';
import { ACCEPT_LABEL, answers, criteriaOf, unblock, ways, whose, type Goal, type Unblock } from '../../lib/goals';
import { afterSent, begun, jobUsage, keyOf, queued, steps, targetOf, threads, unready, type Entry, type Job, type Run, type Target, type Task } from '../../lib/tasks';
import type { Watch } from '../app/useLiveData';
import { useTalks } from './useTalks';
import { Ways, type GoalAction } from './GoalCard';
import './tasks.css';

type Agent = Schema['Agent'];
type Tab = 'activity' | 'progress' | 'review';
type Props = {
  api: Client; watch: Watch; task: Task; agents: Agent[]; spaceName?: string; from?: string; startJob?: string; back: string; onBack: () => void; permissions: Schema['PermissionRequest'][];
  onAction: (id: string, action: GoalAction) => Promise<void>; onStart: (task: Task) => Promise<void>; onEdit: () => void; onDecline: (task: Task) => Promise<void>;
  onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
  onSession: (id: string) => void; onDiff: (goal: Goal) => void; onGoal: (goal: Goal) => void; onError: (message: string) => void;
};

const nameOf = (agents: Agent[], id: string) => id === 'you' ? 'You' : agents.find((agent) => agent.id === id)?.name || 'Agent';
/** The jobs, and the turns of leads that they asked. */
const withAsked = (jobs: Job[]) => jobs.flatMap((job) => [job, ...job.asked]);
const listed = (names: string[]) => names.length < 2 ? names[0] || 'An agent' : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;

/** The files of a task, read from the server when they are shown. */
const viewed = (api: Client, task: Task, files?: Schema['AttachedFile'][]) => files?.map(({ name, size, index, kind }) => ({
  id: `${task.id}/${index}`, name, size, kind, load: () => api.file(`/goals/${task.id}/files/${index}`),
}));

export function TaskPage(props: Props) {
  const { api, task, agents, spaceName, from, permissions, onAnswer, onSession, onGoal, onError } = props;
  const talks = useTalks(api, task, props.watch, onError);
  const [jobId, setJobId] = useState(props.startJob);
  const [choice, setChoice] = useState('');
  const [sent, setSent] = useState(0);
  const [opened, setOpened] = useState(0);
  // Who wrote something, or reads at the end, follows what comes, also from another tab of the page.
  const follows = useRef(false);
  const readJob = (id: string) => { setJobId(id); setChoice(''); setOpened((count) => count + 1); setTab('activity'); };
  const big = task.jobs.length > 1;
  const reviewable = Boolean(task.goal && (task.goal.checks?.length || task.goal.issues?.some((issue) => issue.review_notes?.length)));
  // Chosen when the page opens, so that it does not change under the reader.
  const [tab, setTab] = useState<Tab>(() => props.startJob ? 'activity' : task.goal?.status === 'review' && reviewable ? 'review' : task.column === 'working' && big ? 'progress' : 'activity');
  const asked = permissions.filter((item) => item.state === 'pending' && withAsked(task.jobs).some(({ id }) => id === item.issue_id));
  const spot = task.goal?.candidate?.branch || task.goal?.delivery?.branch;
  const usageRows = useMemo(() => withAsked(task.jobs)
    .filter((job) => begun(job) || (talks.runs[job.id]?.length ?? 0) > 0)
    .map((job) => ({
      id: job.id,
      title: job.title,
      agent: job.agentId ? nameOf(agents, job.agentId) : job.agentName || 'Agent',
      usage: jobUsage(talks.runs[job.id] || [], job.usedTokens),
    })), [task.jobs, talks.runs, agents]);
  const contextPill = usageRows.length > 0
    ? <ContextPopover jobs={usageRows} limit={task.goal?.limits?.tokens} totalUsed={task.goal?.used?.tokens} />
    : undefined;

  return <div className="task-page">
    <div className="task-scroll"><div className="task-column">
      <button type="button" className="task-back" onClick={props.onBack}><ArrowLeft size={14} aria-hidden />{props.back}</button>
      <header className="task-head">
        <p>{spaceName}{task.sessionId && <> / <button type="button" className="task-link" onClick={() => onSession(task.sessionId!)}>{from || 'the chat it came from'}</button></>}</p>
        <div><h1>{task.title}</h1><Status state={task.state}>{task.label}</Status></div>
        <p>{listed([...new Set(task.jobs.map((item) => item.agentId ? nameOf(agents, item.agentId) : item.agentName || 'Nobody yet'))])}{spot && <> · <code>{spot}</code></>}</p>
        <FileViews small files={viewed(api, task, task.goal?.files)} />
      </header>
      {asked.map((item) => <PermissionCard key={item.id} value={item} agents={agents} onAnswer={onAnswer} />)}
      <Steps task={task} />
      <Now {...props} onReview={reviewable ? () => setTab('review') : undefined} />
      {task.goal && <DoneWhen goal={task.goal} />}
      {(big || reviewable) && <div className="task-tabs" role="tablist" aria-label="Parts of the task">
        {(['activity', ...(big ? ['progress'] : []), ...(reviewable ? ['review'] : [])] as Tab[]).map((name) =>
          <button key={name} type="button" role="tab" aria-selected={tab === name} onClick={() => setTab(name)}>{{ activity: 'Activity', progress: 'Progress', review: 'Review' }[name]}</button>)}
      </div>}
      {tab === 'progress' && big ? <TaskGraph jobs={task.jobs} agents={agents} onOpen={readJob} />
        : tab === 'review' && reviewable && task.goal ? <Review api={api} goal={task.goal} agents={agents} onGoal={onGoal} onError={onError} />
          : <Activity api={api} task={task} talks={talks} agents={agents} startJob={jobId} sent={sent} follows={follows} onGoal={onGoal} />}
    </div></div>
    {task.goal
      ? <Write api={api} goal={task.goal} task={task} startJob={jobId} opened={opened} choice={choice} onChoice={setChoice} onSent={() => { follows.current = true; setTab('activity'); setSent((count) => count + 1); }} agents={agents} contextControl={contextPill} onGoal={onGoal} onError={onError} />
      : contextPill && <div className="task-foot">{contextPill}</div>}
  </div>;
}

function Steps({ task }: { task: Task }) {
  return <ol className="task-steps" aria-label="Stages">{steps(task).map(({ label, state }, index) =>
    <li key={label} data-state={state} aria-current={state !== 'done' && state !== 'later' || (task.column === 'done' && index === 3) ? 'step' : undefined}>
      <span>{state === 'done' ? <Check size={12} aria-hidden /> : index + 1}</span>{label}
    </li>)}</ol>;
}

function DoneWhen({ goal }: { goal: Goal }) {
  const criteria = criteriaOf(goal);
  return <section className="task-done-when" aria-label="Done when">
    <h2>Done when</h2>
    {criteria.length > 0
      ? <Checklist items={criteria.map((text) => ({ text, state: goal.status === 'done' ? 'met' : 'pending' }))} />
      : <p className="text-body-sm text-[var(--muted)]">No criteria written</p>}
  </section>;
}

/** One sentence on who acts, and the only place with the decisions. */
function Now({ task, agents, onAction, onStart, onEdit, onDecline, onSession, onDiff, onReview }: Props & { onReview?: () => void }) {
  const [busy, setBusy] = useState('');
  const { goal, handoff } = task;
  const working = withAsked(task.jobs).filter(({ state }) => state === 'working');
  const asking = task.jobs.filter((job) => job.state === 'queued' && job.asked.length);
  const names = [...new Set((working.length ? working : task.jobs).map((job) => job.agentId ? nameOf(agents, job.agentId) : job.agentName || 'Agent'))];
  const finished = task.jobs.filter(({ state }) => state === 'done').length;
  const open = (goal?.issues || []).flatMap((issue) => issue.review_notes || []).filter(({ state }) => state === 'open').length;
  const delivery = goal?.delivery;
  const run = (name: string, work: () => Promise<unknown>) => { setBusy(name); void work().finally(() => setBusy('')); };
  const act = (action: Exclude<GoalAction, Unblock>, label: string, icon?: 'play' | 'pause' | 'check' | 'x' | 'refresh', variant?: 'accent' | 'quiet' | 'ghost', className?: string) =>
    <Button key={action} size="sm" variant={variant} icon={icon} className={className} busy={busy === action} disabled={Boolean(busy)} onClick={() => run(action, () => onAction(task.id, action))}>{label}</Button>;

  let title = '', body: React.ReactNode, actions: React.ReactNode;
  if (task.column === 'planned') {
    title = 'Not started yet';
    body = handoff?.agent.placement === 'new' ? `${handoff.agent.name} is created when you start.` : unready(task) ? 'Choose who does it and in which space, then it can start.' : `${listed(names)} will work on this. Nothing runs before you start it.`;
    actions = <><Button size="sm" variant="accent" icon="play" busy={busy === 'start'} disabled={Boolean(busy)} onClick={() => run('start', () => onStart(task))}>Start</Button>
      {handoff?.agent.placement !== 'new' && <Button size="sm" icon="pencil" disabled={Boolean(busy)} onClick={onEdit}>Edit</Button>}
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
    const blockers = goal?.blockers || [];
    title = blockers.length && blockers.every(({ actions }) => !actions.length) ? 'Blocked. It cannot go on' : 'Blocked. It needs you';
    body = blockers.length > 1 ? <>{blockers.map((blocker) => <span key={blocker.id} className="block">{blocker.agent_id && `${whose(goal!, blocker, agents)}: `}{blocker.text}</span>)}</> : task.need;
    actions = <>{goal && <Ways goal={goal} agents={agents} busy={Boolean(busy)} onAction={(way) => run('unblock', () => onAction(task.id, way))} />}{act('cancel', 'Stop', 'x', 'ghost', 'ml-auto')}</>;
  } else if (task.column === 'working') {
    title = task.paused ? working.length ? `Pausing. ${listed(names)} ${names.length > 1 ? 'finish' : 'finishes'} first` : 'Paused'
      : goal?.phase === 'checking' && !working.length ? 'The checks are running' : working.length ? `${listed(names)} ${names.length > 1 ? 'are' : 'is'} working` : 'Waiting for a free agent';
    body = task.paused ? 'Nothing new starts until you resume.' : asking.length ? `${listed([...new Set(asking.map((job) => nameOf(agents, job.agentId || '')))])} got stuck and asked first. You are asked only when nobody else can answer.` : task.jobs.length > 1 && `${finished} of ${task.jobs.length} jobs done.`;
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
    {goal?.phase === 'blocked' && goal.look_error && <p>{goal.look_error}</p>}
    {actions && <div className="task-actions">{actions}</div>}
  </section>;
}

const FILTERS: { value: string; label: string; has: (entry: Entry) => boolean }[] = [
  { value: 'all', label: 'All', has: () => true },
  { value: 'results', label: 'Results', has: ({ kind }) => ['Result', 'Verdict', 'Answer'].includes(kind) },
  { value: 'feedback', label: 'Feedback', has: ({ kind }) => ['Feedback', 'Question', 'Blocked'].includes(kind) },
  { value: 'you', label: 'You', has: ({ from }) => from === 'you' },
];

/** One conversation: every job from its brief to its result, one below the other. */
function Activity({ api, task, talks: { talks, messages, notes, runs }, agents, startJob, sent, follows, onGoal }: { api: Client; task: Task; talks: ReturnType<typeof useTalks>; agents: Agent[]; startJob?: string; sent: number; follows: { current: boolean }; onGoal: (goal: Goal) => void }) {
  const [filter, setFilter] = useState('all');
  const list = useRef<HTMLElement>(null);
  const all = useMemo(() => threads(task, messages, notes), [task, talks]);
  const entries = all.flatMap((thread) => thread.entries);
  const waiting = queued(task, notes);
  const has = FILTERS.find(({ value }) => value === filter)!.has;
  const loaded = Object.keys(talks).length > 0;
  useEffect(() => {
    if (startJob && loaded) list.current?.querySelector(`[data-job="${startJob}"]`)?.scrollIntoView({ block: 'start' });
  }, [startJob, loaded]);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const page = end.current?.closest('.task-scroll');
    if (!page) return;
    const look = () => { follows.current = page.scrollHeight - page.scrollTop - page.clientHeight < 80; };
    page.addEventListener('scroll', look, { passive: true });
    return () => page.removeEventListener('scroll', look);
  }, []);
  const follow = () => { if (follows.current) end.current?.scrollIntoView({ block: 'end' }); };
  useEffect(follow, [talks, sent]);

  return <section className="task-activity" aria-label="Activity" ref={list} onLoadCapture={follow}>
    {all.length > 1 && <Segmented label="Show" value={filter} onChange={setFilter} options={FILTERS.map(({ value, label, has }) => ({ value, label: `${label} ${entries.filter(has).length}` }))} />}
    {!all.length && <Brief task={task} agents={agents} />}
    {all.map(({ job, entries }) => {
      const shown = entries.filter(has);
      const look = job.look && filter === 'all';
      const card = look && job.repair && <Repair key={job.repair.id} api={api} task={task} agents={agents} repair={job.repair} onGoal={onGoal} />;
      const anchor = card && job.repair?.message_id && shown.find(({ message }) => message?.id === job.repair?.message_id);
      const visible = shown.length > 0 || (look && (job.state === 'working' || Boolean(card) || (runs[job.id]?.length ?? 0) > 0));
      return visible && <section key={job.id} className="task-thread" data-job={job.id} aria-label={job.title}>
        {shown.map((entry) => <Said key={entry.id} entry={entry} files={viewed(api, task, entry.files)} agents={agents} name={job.agentName} about={!job.look && task.jobs.length > 1 && entry === entries[0] ? job.title : undefined}>{anchor === entry && card}</Said>)}
        {look && !shown.length && job.state === 'working' && <p role="status">{nameOf(agents, job.agentId || '')} is checking what stopped the task.</p>}
        {card && !anchor && <div className="ml-10">{card}</div>}
        {look && runs[job.id]?.length > 0 && <LeadUsage job={job} runs={runs[job.id]} />}
      </section>;
    })}
    {waiting.map((entry) => <QueuedMessage key={entry.id}><Markdown text={entry.text} /><FileViews files={viewed(api, task, entry.files)} /></QueuedMessage>)}
    {filter !== 'all' && !entries.some(has) && <p className="text-body-sm text-[var(--muted)]">Nothing here.</p>}
    <div ref={end} />
  </section>;
}

function Repair({ api, task, agents, repair, onGoal }: Pick<Props, 'api' | 'task' | 'agents' | 'onGoal'> & { repair: Schema['Repair'] }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [decision, setDecision] = useState<'applied' | 'outdated'>();
  const state = repair.state === 'pending' && decision ? decision : repair.state;
  const job = task.goal?.issues?.find(({ id }) => id === repair.issue_id);
  const agent = agents.find(({ id }) => id === job?.agent_id);
  const [verb, label, icon] = ({
    retry: ['Retry', 'Try again', 'refresh'], continue: ['Continue', 'Continue', 'play'],
    answer: ['Answer', 'Send answer', 'check'], message: ['Message', 'Send and try again', 'refresh'],
  } as const)[repair.kind];
  async function approve() {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      const { data } = await api.request<Goal>(`/goals/${task.id}/repairs/${repair.id}`, 'POST');
      setDecision('applied');
      onGoal(data);
    } catch (error) {
      if (error instanceof ApiError && error.status === 409) setDecision('outdated');
      else setError(errorText(error));
    } finally { setBusy(false); }
  }
  return <section aria-label="Proposed repair" className="lx-card">
    <div className="lx-card-head">
      <Icon name={icon} size={15} className="lx-muted" />
      <span className="lx-card-title">{verb} {job?.title || task.title}</span>
      <Status state={state === 'pending' ? 'needs' : state === 'applied' ? 'done' : 'queued'}>{{ pending: 'Needs you', applied: 'Applied', outdated: 'Outdated' }[state]}</Status>
    </div>
    <div className="lx-card-body text-[var(--ink-2)]">
      {state === 'outdated' ? 'This blocker changed or was already resolved.' : <>
        {agent && <AgentMark name={agent.name} character={characterFor(agent)} size="sm" />}
        {repair.text ? <p className="whitespace-pre-wrap">{repair.text}</p> : state === 'pending' && (repair.kind === 'retry' ? 'Run this job again from the last saved state.' : 'Continue the task with its current limits.')}
      </>}
      {error && <p role="alert" className="form-error">{error}</p>}
    </div>
    {state === 'pending' && <div className="lx-card-foot"><Button variant="accent" icon={icon} size="sm" busy={busy} onClick={() => void approve()}>{label}</Button></div>}
  </section>;
}

function LeadUsage({ job, runs }: { job: Job; runs: Run[] }) {
  const usage = jobUsage(runs, job.usedTokens);
  const elapsed = runs.flatMap(({ elapsed_ms }) => elapsed_ms ?? []);
  return <div className="flex items-center justify-end gap-2 text-label text-[var(--muted)]">
    <span>Outside task limits · {usage.tokens} tokens{elapsed.length > 0 && ` · ${(elapsed.reduce((a, b) => a + b, 0) / 1000).toFixed(1)}s`}</span>
    <ContextPopover usage={usage} />
  </div>;
}

function Brief({ task, agents }: { task: Task; agents: Agent[] }) {
  const [first] = task.jobs;
  return <section className="task-brief-text" aria-label="Brief">
    {task.jobs.length > 1 ? <ol>{task.jobs.map((job) => <li key={job.id}><strong>{job.title}</strong> · {job.agentId ? nameOf(agents, job.agentId) : job.agentName}<Markdown text={job.brief} /></li>)}</ol>
      : <Markdown text={first?.brief || task.title} />}
  </section>;
}

const MARK = { Result: 'done', Verdict: 'done', Answer: 'done', Question: 'needs', Blocked: 'needs', Feedback: 'needs' } as const;

/** One message, as in a chat: what an agent is asked stands in a bubble, what it says stands free. */
function Said({ entry, files, agents, name, about, children }: { children?: React.ReactNode; entry: Entry; files?: ViewedFile[]; agents: Agent[]; name?: string; about?: string }) {
  const { kind, message, from } = entry;
  if (kind === 'Retry') return <p className="text-body-sm text-[var(--muted)] break-words">{entry.text}</p>;
  const face = agents.find(({ id }) => id === from);
  const who = (id: string) => id ? nameOf(agents, id) : name || 'Agent';
  const mark = kind in MARK ? MARK[kind as keyof typeof MARK] : undefined;
  const live = message?.state === 'streaming';
  if (message && !message.parts.length && !live && !children) return null;
  return <article className="message task-said" data-kind={kind} data-you={from === 'you' || undefined}>
    {from !== 'you' && face && <AgentIcon agent={face} size="md" />}
    <div className="message-body">
      <header><strong>{who(from)}</strong>{kind !== 'Said' && <span>to {who(entry.to)}{about && ` · ${about}`}</span>}{mark && <Status state={mark}>{kind}</Status>}
        <time dateTime={entry.at}>{shortTime(entry.at)}</time></header>
      {message ? <MessageParts message={message} /> : <Markdown text={entry.text} />}
      <FileViews files={files} />
      {children}
      {live && <span role="status" className="working"><span className="working-ring" aria-hidden /> Responding</span>}
    </div>
  </article>;
}

function Review({ api, goal, agents, onGoal, onError }: { api: Client; goal: Goal; agents: Agent[]; onGoal: (goal: Goal) => void; onError: (message: string) => void }) {
  const [busy, setBusy] = useState('');
  const editable = goal.status === 'review' && goal.delivery?.state !== 'pending';
  const rerunnable = editable || ways(goal).some(({ action }) => action.kind === 'continue');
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
          {rerunnable && <Button size="sm" variant="quiet" icon="refresh" busy={busy === check.id} disabled={Boolean(busy)} onClick={() => void run(check.id!, `/checks/${check.id}/rerun`)}>Run again</Button>}</div>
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

/** What the owner can say depends on where the task is; it says what happens with it. */
function Write({ api, goal, task, startJob, opened, choice, onChoice, onSent, agents, contextControl, onGoal, onError }: { api: Client; goal: Goal; task: Task; startJob?: string; opened: number; choice: string; onChoice: (id: string) => void; onSent: () => void; agents: Agent[]; contextControl?: React.ReactNode; onGoal: (goal: Goal) => void; onError: (message: string) => void }) {
  const [text, setText] = useState('');
  const [files, setFiles] = useState<FileSelection[]>([]);
  const [fileError, setFileError] = useState('');
  const [busy, setBusy] = useState(false);
  // Whom the draft is for, fixed with its first character: what happens meanwhile does not move it elsewhere.
  const [held, setHeld] = useState<{ target: Target; refused?: boolean }>();
  const sending = useRef(false);
  const keyed = useRef<ReturnType<typeof keyOf> | null>(null);

  const review = goal.status === 'review' && goal.delivery?.state !== 'pending';
  const blocked: Target[] = answers(goal).map((blocker) => ({ mode: 'answer', id: blocker.id, job: blocker.issue_id || undefined, agentId: blocker.agent_id || undefined, who: whose(goal, blocker, agents), title: blocker.text, state: 'needs', blocker }));
  const open: Target[] = review ? [{ mode: 'review', id: 'review', title: '', state: 'needs' }] : blocked.length ? blocked
    : task.column === 'working' ? task.jobs.filter(({ state }) => state === 'queued' || state === 'working').map((job) => ({ mode: 'message', id: job.id, job: job.id, agentId: job.agentId, title: job.title, state: job.state })) : [];
  const look = !goal.paused && goal.phase === 'blocked' && goal.current_look_id && task.looks.find(({ id }) => id === goal.current_look_id);
  if (look) open.push({ mode: 'look', id: look.id, agentId: look.agentId, title: 'Ask about the blocker', state: look.state });
  const target = targetOf(open, { held: held?.target, refused: held?.refused, choice, startJob });
  const drafted = Boolean(text.trim() || files.length);
  // Who picks one in For, or opens a job, means the draft to go there.
  useEffect(() => setHeld(undefined), [choice, startJob, opened]);
  useEffect(() => {
    if (!drafted) setHeld(undefined);
    else if (target && (!held || held.refused)) setHeld({ target });
  }, [drafted, target?.id, held === undefined]);
  if (!target) return contextControl ? <div className="task-foot">{contextControl}</div> : null;
  const whoOf = (item: Target) => item.who || (item.agentId ? nameOf(agents, item.agentId) : undefined);
  const name = whoOf(target) || 'the agent';
  const works = target.mode === 'message' && open.some(({ id, state }) => id === target.id && state === 'working');

  async function send(interrupt = false) {
    const words = text.trim();
    if (sending.current || !target || (!words && !files.length)) return;
    const sentText = text, sentFiles = files, steer = interrupt && works;
    sending.current = true;
    setBusy(true);
    try {
      const attachments = files.length ? await encodeAttachments(files) : undefined;
      if (target.mode === 'review') onGoal((await api.request<Goal>(`/goals/${goal.id}/reopen`, 'POST', { text: words || undefined, attachments })).data);
      else if (target.mode === 'answer') onGoal(await unblock(api, goal.id!, { blocker: target.blocker!, action: { kind: 'answer' } }, words, attachments));
      else {
        keyed.current = keyOf(keyed.current, [target.id, words, steer], sentFiles);
        await api.request(`/issues/${target.id}/comments`, 'POST', { body: words || undefined, attachments, interrupt: steer }, { 'Idempotency-Key': keyed.current.key });
        keyed.current = null;
        // The files are files of the task from now on, which its head shows.
        if (attachments) void api.request<Goal>(`/goals/${goal.id}`).then(({ data }) => onGoal(data)).catch(() => undefined);
      }
      setText((now) => afterSent(now, sentText));
      setFiles((now) => now === sentFiles ? [] : now);
      setHeld(undefined);
      onSent();
    } catch (error) {
      if (error instanceof ApiError && error.status === 409) setHeld({ target, refused: true });
      onError(errorText(error));
    } finally { sending.current = false; setBusy(false); }
  }
  const label = target.mode === 'review' ? 'Request changes' : target.mode === 'answer' ? `Answer ${name}` : `Message ${name}`;
  const choices = open.length > 1 ? open : [];
  const hint = target.mode === 'look' ? 'Ask about the blocker. Only approving a repair runs it.' : target.mode === 'review' ? 'The work goes on with this, and the checks run again.' : target.mode === 'answer' ? 'The job runs again with your answer.' : works ? `Enter: ${name} finishes first, then reads it. ⌘↵: ${name} stops and reads it now.` : `${name} reads it when this job starts.`;
  return <div className="task-write">
    <ChatComposer
      value={text}
      onChange={setText}
      label={label}
      placeholder={`${label}…`}
      files={files}
      onFiles={setFiles}
      fileError={fileError}
      onFileError={setFileError}
      disabled={busy}
      canSend={!busy && drafted}
      sendLabel={works ? 'Queue message' : 'Send message'}
      sendTitle={works ? 'Queue message (Enter), steer (⌘↵)' : 'Send message (Enter)'}
      onSubmit={() => void send()}
      onEnter={(modified) => void send(modified)}
      metaClassName="composer-meta-chat task-write-meta"
      metaLeft={<>
        {choices.length > 0 && <Select label="For" align="left" value={target.id} onChange={onChoice} options={choices.map((item) => ({ id: item.id, label: item.title, note: whoOf(item) }))} />}
        <p className="task-write-hint">{hint}</p>
      </>}
      metaRight={contextControl}
    />
  </div>;
}
