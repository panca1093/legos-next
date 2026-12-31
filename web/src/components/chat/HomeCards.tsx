import { useEffect, useRef, useState } from 'react';
import { ArrowUpRight, Check, Compass, FolderGit2, ListChecks, ShieldCheck, Sparkles, Unplug, Wrench } from 'lucide-react';
import { Button, Checklist, Field, Status } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Schema, morphed } from '../../lib/client';
import { column, needsText, type Goal } from '../../lib/goals';
import type { Message } from '../../lib/conversations';
import { GoalCard, type GoalAction } from '../work/GoalCard';

export type Draft = Schema['Draft'];
export type DraftAction = 'accept' | 'decline' | 'revise' | 'continue';
export type HomeContext = {
  api: Client;
  home: Schema['Home'];
  drafts: Draft[];
  showWork: boolean;
  onName: (name: string) => Promise<void>;
  onEntry: (entry: 'plan' | 'task' | 'brainstorm') => Promise<void>;
  onTour: () => void;
  onApps?: (trigger: HTMLButtonElement) => void;
  onWork: () => void;
  onDraft: (draft: Draft, action: DraftAction, value?: string) => Promise<void>;
  chooseFolder?: () => Promise<string | null>;
  onRemote: (path: string) => Promise<{ ok: boolean; message: string } | undefined>;
  onStudio: (target: { goal?: Goal; sessionId?: string | null; spaceId?: string | null }) => void;
};

const text = (value: unknown) => typeof value === 'string' ? value : '';
const lines = (value: unknown) => (Array.isArray(value) ? value : typeof value === 'string' ? value.split('\n') : [])
  .filter((item): item is string => typeof item === 'string' && Boolean(item.trim()));
const KIND = { goal: 'Goal', plan: 'Plan', agent: 'Agent' } as const;

function useAction() {
  const lock = useRef(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  async function run(action: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setPending(true);
    setError('');
    try { await action(); } catch (reason) { setError(errorText(reason)); } finally { lock.current = false; setPending(false); }
  }
  return { pending, error, run };
}

export function HomeNameCard({ home, onName }: { home: Schema['Home']; onName: HomeContext['onName'] }) {
  const [name, setName] = useState(home.preferred_name || home.suggested_name || '');
  const { pending, error, run } = useAction();
  const saved = Boolean(home.preferred_name);
  return <form className="lx-card" aria-label="Your name" onSubmit={(event) => { event.preventDefault(); if (name.trim()) void run(() => onName(name.trim())); }}>
    <div className="lx-card-body">
      <Field label="What should I call you?" value={name} maxLength={40} onChange={(event) => setName(event.target.value)}
        hint={saved ? 'Saved on this node. Change it any time.' : 'Prefilled from your sign-in when available.'} error={error || undefined} />
    </div>
    <div className="lx-card-foot">
      <Button variant="accent" size="sm" icon="check" type="submit" disabled={pending || !name.trim() || name.trim() === home.preferred_name}>{saved ? 'Update' : 'Save'}</Button>
    </div>
  </form>;
}

const choice = 'group flex flex-col items-start gap-3 rounded-ds-lg border border-[var(--line)] bg-[var(--surface)] p-4 text-left transition-colors hover:border-[var(--accent)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)] disabled:opacity-50';

export function HomeSetupCard({ api, agentId, onApps }: { api: Client; agentId: string; onApps?: (trigger: HTMLButtonElement) => void }) {
  const [setup, setSetup] = useState<{ engine: string; model: string; apps: number } | null>(null);
  useEffect(() => {
    let alive = true;
    const get = <T,>(path: string) => api.request<T>(path).then((res) => res.data).catch(() => undefined);
    // The daemon answers 409 while another chat call holds the reservation; the model name is optional.
    const getModels = async () => {
      for (let tries = 0; tries < 3 && alive; tries++) {
        try { return (await api.request<Schema['ChatModels']>(`/agents/${agentId}/chat/model`)).data; }
        catch (reason) { if (!(reason instanceof ApiError && reason.status === 409)) return undefined; await new Promise((done) => setTimeout(done, 800)); }
      }
    };
    void (async () => {
      const agent = await get<Schema['Agent']>(`/agents/${agentId}`);
      const [engine, models, caps] = await Promise.all([
        agent?.engine_id ? get<Schema['Engine']>(`/engines/${agent.engine_id}`) : undefined,
        getModels(),
        get<Schema['AgentCapabilities']>(`/agents/${agentId}/capabilities?chat_kind=home`),
      ]);
      if (alive && engine) setSetup({
        engine: engine.name || 'Your engine',
        model: models?.items?.find((item) => item.id === models.current_model_id)?.name || '',
        apps: caps?.items.filter((item) => item.origin !== 'native' && (item.kind === 'connector' || item.kind === 'server')).length ?? 0,
      });
    })();
    return () => { alive = false; };
  }, [api, agentId]);
  if (!setup) return null;
  const line = 'flex items-center gap-2 text-body-sm text-[var(--ink-secondary)]';
  return <div className="grid gap-3" aria-label="Your setup" role="group">
    <span className="inline-flex w-fit items-center gap-2 rounded-ds-pill border border-[var(--line)] px-3 py-1 text-label text-[var(--ok)]"><Check className="h-4 w-4" aria-hidden /> Setup complete</span>
    <h3 className="text-heading">Your setup</h3>
    <ul className="grid gap-2">
      <li className={line}><Sparkles className="h-4 w-4 shrink-0 text-[var(--accent)]" aria-hidden /><span><b className="font-semibold text-[var(--ink)]">{setup.engine}</b> is ready{setup.model ? ` with ${setup.model}` : ''}.</span></li>
      <li className={line}><Unplug className="h-4 w-4 shrink-0 text-[var(--accent)]" aria-hidden /><span>{setup.apps ? `${setup.apps} ${setup.apps === 1 ? 'app' : 'apps'} connected.` : <>No apps connected yet.{onApps && <> <button type="button" className="font-medium text-[var(--accent)] underline-offset-2 hover:underline" onClick={(event) => onApps(event.currentTarget)}>Connect an app</button></>}</>}</span></li>
      <li className={line}><ShieldCheck className="h-4 w-4 shrink-0 text-[var(--accent)]" aria-hidden /><span>I'll ask before using an app. Drafts stay here for your review.</span></li>
    </ul>
  </div>;
}

export function HomeEntriesCard({ onEntry, onTour }: Pick<HomeContext, 'onEntry' | 'onTour'>) {
  const { pending, error, run } = useAction();
  const options = [
    { icon: ListChecks, label: 'Plan with me', body: 'What do you want to orchestrate? I will ask a few questions, then break it into goals.', go: () => run(() => onEntry('plan')) },
    { icon: Wrench, label: 'Got a task in mind?', body: 'Tell me, or just brainstorm with me first. Nothing starts until you accept.', go: () => run(() => onEntry('task')) },
    { icon: Compass, label: 'Show me around', body: 'A short tour of the rail, the sidebar, Needs you and the composer.', go: onTour },
  ];
  return <div className="grid gap-3 md:grid-cols-3" role="group" aria-label="Where to start">
    {options.map((option) => <button key={option.label} type="button" className={choice} disabled={pending} onClick={() => void option.go()}>
      <span className="flex w-full items-center justify-between"><option.icon className="h-5 w-5 text-[var(--accent)]" aria-hidden /><ArrowUpRight className="h-4 w-4 text-[var(--muted)]" aria-hidden /></span>
      <span><span className="block text-heading">{option.label}</span><span className="mt-1 block text-body-sm text-[var(--muted)]">{option.body}</span></span>
    </button>)}
    {error && <p role="alert" className="form-error">{error}</p>}
  </div>;
}

function Criteria({ items }: { items: string[] }) {
  return items.length ? <Checklist items={items.map((item) => ({ text: item, state: 'pending' as const }))} /> : null;
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return <div className="grid gap-1"><span className="text-overline uppercase text-[var(--muted)]">{title}</span>{children}</div>;
}

function GoalBody({ value }: { value: Record<string, unknown> }) {
  const scope = lines(value.scope);
  return <>
    {text(value.outcome) && <Section title="Outcome"><p>{text(value.outcome)}</p></Section>}
    {scope.length > 0 && <Section title="Scope"><ul className="grid gap-1">{scope.map((item) => <li key={item}>{item}</li>)}</ul></Section>}
    <Section title="Done when"><Criteria items={lines(value.done_criteria)} /></Section>
  </>;
}

function AgentBody({ value }: { value: Record<string, unknown> }) {
  const rows = [['Purpose', text(value.purpose)], ['Engine', text(value.engine_id)], ['Why', text(value.why)]];
  return <dl className="grid gap-2">
    {rows.filter(([, body]) => body).map(([label, body]) => <div key={label}>
      <dt className="text-overline uppercase text-[var(--muted)]">{label}</dt><dd>{body}</dd>
    </div>)}
  </dl>;
}

function RepoSection({ plan, repo, onRepo, ctx, open }: { plan: boolean; repo: string; onRepo?: (path: string) => void; ctx: HomeContext; open: boolean }) {
  const [path, setPath] = useState('');
  const [remote, setRemote] = useState<{ ok: boolean; message: string }>();
  const [checking, setChecking] = useState(false);
  const { pending, error, run } = useAction();
  useEffect(() => {
    setRemote(undefined);
    if (!repo || !open) return;
    let cancelled = false;
    setChecking(true);
    ctx.onRemote(repo).then((check) => { if (!cancelled) setRemote(check); }).catch(() => undefined).finally(() => { if (!cancelled) setChecking(false); });
    return () => { cancelled = true; };
  }, [repo, open]);
  const noun = plan ? 'This plan' : 'This goal';
  return <Section title="Repo">
    {repo ? <div className="grid gap-1">
      <div className="flex items-center gap-2">
        <FolderGit2 className="h-4 w-4 text-[var(--muted)]" aria-hidden />
        <span className="text-mono">{repo}</span>
        {open && onRepo && <Button variant="ghost" size="sm" onClick={() => onRepo('')}>Change</Button>}
      </div>
      {checking && <p className="lx-muted text-label">Checking remote…</p>}
      {remote && <p className={remote.ok ? 'lx-muted text-label' : 'form-error'}>{remote.message}</p>}
    </div> : ctx.chooseFolder ? <div className="flex flex-wrap items-center gap-3">
      <p>{noun} changes code. Which folder is the repo?</p>
      <Button variant="quiet" size="sm" icon="folder" disabled={pending} onClick={() => void run(async () => { const folder = await ctx.chooseFolder?.(); if (folder) onRepo?.(folder); })}>Choose folder</Button>
      {error && <p role="alert" className="form-error">{error}</p>}
    </div> : <form className="grid gap-2" onSubmit={(event) => { event.preventDefault(); if (path.trim()) onRepo?.(path.trim()); }}>
      <p>{noun} changes code. Where is the repo?</p>
      <div className="flex items-end gap-2">
        <Field className="min-w-0 flex-1" label="Repo path" value={path} placeholder="~/code/billing-service" maxLength={4096}
          hint="A folder on the machine the daemon runs on." onChange={(event) => setPath(event.target.value)} />
        <Button variant="quiet" size="sm" type="submit" disabled={!path.trim()}>Use path</Button>
      </div>
    </form>}
  </Section>;
}

const statusOf = (draft: Draft) => draft.state === 'proposed' ? <Status state="needs">Proposed</Status>
  : draft.state === 'accepted' ? <Status state="done">Accepted</Status>
  : draft.state === 'declined' ? <Status state="failed">Declined</Status> : <Status state="queued">Superseded</Status>;

const acceptLabel = (draft: Draft) => draft.kind === 'plan' ? 'Accept plan and start first goal'
  : draft.kind === 'agent' ? `Add ${text(draft.payload.name) || 'agent'}` : 'Accept and start';

export function planProgress(draft: Draft, goals: Goal[]) {
  const ids = draft.result?.goal_ids || [];
  const started = draft.result?.started_goal_ids || [];
  const startedDone = started.every((id) => goals.find((goal) => goal.id === id)?.status === 'done');
  return { total: ids.length, started: started.length, canContinue: draft.kind === 'plan' && started.length > 0 && started.length < ids.length && startedDone };
}

export function DraftCard({ draft, goals, agents, ctx, approvals, onGoal, onDiff }: {
  draft?: Draft; goals: Goal[]; agents: Schema['Agent'][]; ctx: HomeContext; approvals: (issueIds: string[]) => React.ReactNode;
  onGoal: (id: string, action: GoalAction) => Promise<void>; onDiff: (goal: Goal) => void;
}) {
  const [revising, setRevising] = useState(false);
  const [reason, setReason] = useState('');
  const [repo, setRepo] = useState('');
  const [repoRequired, setRepoRequired] = useState(false);
  const { pending, error, run } = useAction();
  const [deciding, setDeciding] = useState<'accept' | 'decline'>();
  const decide = (action: 'accept' | 'decline', request: () => Promise<void>) => void run(async () => {
    setDeciding(action);
    try { await morphed(); await request(); } finally { setDeciding(undefined); }
  });
  if (!draft) return <div className="lx-card"><div className="lx-card-body"><p className="lx-muted">Loading proposal…</p></div></div>;
  const proposed = draft.state === 'proposed' || Boolean(deciding);
  const askRepo = Boolean(draft.needs_repo) || repoRequired;
  const ids = draft.result?.goal_ids || [];
  const plan = planProgress(draft, goals);
  const steps = Array.isArray(draft.payload.goals) ? draft.payload.goals.filter((item): item is Record<string, unknown> => Boolean(item) && typeof item === 'object') : [];
  return <div className="grid gap-3" data-testid="draft-card" data-state={draft.state}>
    <div className="lx-card">
      <div className="lx-card-head">
        {proposed ? <Status state="needs">Proposed</Status> : statusOf(draft)}
        <span className="lx-card-title">{draft.title}</span>
        <span className="lx-muted text-label">{KIND[draft.kind]} · revision {draft.revision}</span>
      </div>
      {draft.state !== 'superseded' && <div className="lx-card-body">
        {draft.kind === 'goal' && <GoalBody value={draft.payload} />}
        {draft.kind === 'agent' && <AgentBody value={draft.payload} />}
        {draft.kind === 'plan' && <>
          {text(draft.payload.outcome) && <p>{text(draft.payload.outcome)}</p>}
          <ol className="grid gap-3">{steps.map((step, index) => <li key={index} className="grid gap-2">
            <strong className="text-heading">{index + 1}. {text(step.title)}</strong><GoalBody value={step} />
          </li>)}</ol>
        </>}
        {proposed && askRepo && <RepoSection plan={draft.kind === 'plan'} repo={repo} onRepo={setRepo} ctx={ctx} open />}
        {draft.state === 'accepted' && draft.result?.repo_path && <RepoSection plan={draft.kind === 'plan'} repo={draft.result.repo_path} ctx={ctx} open={false} />}
        {draft.revise_reason && <p className="lx-muted">Revised: {draft.revise_reason}</p>}
        {error && <p role="alert" className="form-error">{error}</p>}
      </div>}
      {proposed && <div className="lx-card-foot">
        {revising ? <form className="flex w-full flex-wrap items-end gap-2" onSubmit={(event) => {
          event.preventDefault();
          if (reason.trim()) void run(() => ctx.onDraft(draft, 'revise', reason.trim()));
        }}>
          <Field className="min-w-0 flex-1" label="What should change?" value={reason} maxLength={2000} autoFocus onChange={(event) => setReason(event.target.value)} />
          <Button variant="accent" size="sm" type="submit" disabled={pending || !reason.trim()}>Send revision</Button>
          <Button variant="ghost" size="sm" disabled={pending} onClick={() => setRevising(false)}>Cancel</Button>
        </form> : <>
          <Button variant="accent" size="sm" icon="check" busy={deciding === 'accept'} disabled={(pending && deciding !== 'accept') || (askRepo && !repo)} aria-describedby={askRepo && !repo ? `repo-hint-${draft.id}` : undefined}
            onClick={() => decide('accept', async () => {
              try { await ctx.onDraft(draft, 'accept', repo); } catch (reason) {
                if (reason instanceof ApiError && reason.problem.code === 'repo_required') setRepoRequired(true);
                throw reason;
              }
            })}>{acceptLabel(draft)}</Button>
          {askRepo && !repo && <span id={`repo-hint-${draft.id}`} className="lx-muted text-label">Choose the repo to accept.</span>}
          <Button variant="quiet" size="sm" icon="refresh" disabled={pending} onClick={() => setRevising(true)}>Revise</Button>
          <Button className="ml-auto" size="sm" icon="x" busy={deciding === 'decline'} disabled={pending && deciding !== 'decline'} onClick={() => decide('decline', () => ctx.onDraft(draft, 'decline'))}>Decline</Button>
        </>}
      </div>}
    </div>
    {draft.state === 'accepted' && draft.kind !== 'agent' && <>
      {ids.map((id, index) => {
        const goal = goals.find((item) => item.id === id);
        return goal && goal.status && goal.status !== 'proposed' && goal.status !== 'discarded'
          ? <GoalCard key={id} goal={goal} agents={agents} criteria={lines(steps.length ? steps[index]?.done_criteria : draft.payload.done_criteria)} onAction={onGoal} onDiff={onDiff} />
          : <p key={id} className="lx-muted">{goal?.status === 'discarded' ? 'Discarded' : 'Waiting'} · goal {index + 1} of {ids.length}{goal?.title ? ` · ${goal.title}` : ''}</p>;
      })}
      {approvals(goals.filter((goal) => goal.id && ids.includes(goal.id)).flatMap((goal) => (goal.issues || []).map((issue) => issue.id || '')))}
      <div className="flex flex-wrap items-center gap-2">
        {plan.canContinue && <Button variant="accent" size="sm" disabled={pending} onClick={() => void run(() => ctx.onDraft(draft, 'continue'))}>Continue plan</Button>}
        <Button variant="quiet" size="sm" onClick={() => ctx.onStudio({ goal: goals.find(({ id }) => id === draft.result?.started_goal_ids?.[0]), sessionId: draft.result?.session_id, spaceId: draft.result?.space_id })}>Go to studio</Button>
      </div>
    </>}
  </div>;
}

export function HomeWorkCard({ ctx, goals, agents }: { ctx: HomeContext; goals: Goal[]; agents: Schema['Agent'][] }) {
  const { pending, error, run } = useAction();
  const open = goals.filter((goal) => column(goal) && column(goal) !== 'done' && column(goal) !== 'planned');
  const needs = open.filter((goal) => column(goal) === 'needs');
  const running = open.filter((goal) => column(goal) === 'working');
  const plans = ctx.drafts.filter((draft) => draft.kind === 'plan' && draft.state === 'accepted');
  const row = (goal: Goal) => <li key={goal.id} className="flex flex-wrap items-center gap-2">
    <span className="min-w-0 flex-1"><strong className="block truncate">{goal.title}</strong>
      <span className="lx-muted text-body-sm">{needsText(goal) || (goal.paused && 'Paused') || agents.find((agent) => agent.id === goal.proposed_by)?.name || 'Working'}</span></span>
    <Button variant="quiet" size="sm" onClick={() => ctx.onStudio({ goal })}>Go to studio</Button>
  </li>;
  return <div className="lx-card" data-testid="home-work" aria-label="Your work" role="region">
    <div className="lx-card-head"><span className="lx-card-title">Your work</span></div>
    <div className="lx-card-body">
      {needs.length > 0 && <Section title="Needs you"><ul className="grid gap-2">{needs.map(row)}</ul></Section>}
      {plans.length > 0 && <Section title="Plans"><ul className="grid gap-2">{plans.map((draft) => {
        const progress = planProgress(draft, goals);
        return <li key={draft.id} className="flex flex-wrap items-center gap-2">
          <span className="min-w-0 flex-1"><strong className="block truncate">{draft.title}</strong>
            <span className="lx-muted text-body-sm">{progress.started} of {progress.total} goals started</span></span>
          {progress.canContinue && <Button variant="accent" size="sm" disabled={pending} onClick={() => void run(() => ctx.onDraft(draft, 'continue'))}>Continue plan</Button>}
        </li>;
      })}</ul></Section>}
      {running.length > 0 && <Section title="Running"><ul className="grid gap-2">{running.map(row)}</ul></Section>}
      {!open.length && !plans.length && <p className="lx-muted">Nothing is running. Start a task or plan something new.</p>}
      {error && <p role="alert" className="form-error">{error}</p>}
    </div>
    <div className="lx-card-foot">
      <Button variant="accent" size="sm" disabled={pending} onClick={() => void run(() => ctx.onEntry('task'))}>New task</Button>
      <Button variant="quiet" size="sm" disabled={pending} onClick={() => void run(() => ctx.onEntry('plan'))}>Plan something new</Button>
      <span className="flex-1" />
      <Button variant="ghost" size="sm" onClick={ctx.onTour}>Show me around</Button>
    </div>
  </div>;
}

const ONCE = ['What did this cost?', 'What happens next?', 'Why is this needed?', 'What else do you need to know?'];
const ENTRY_LABELS = ['Plan with me', 'Got a task in mind?', "Let's brainstorm"];

/** Typing shortcuts only: none of these accepts, approves or starts work. */
export function homeReplies(ctx: HomeContext, goals: Goal[], messages: Message[], say: (text: string) => void) {
  const { home, drafts } = ctx;
  if (home.state === 'intro' || (home.state === 'entries' && home.mode === 'none' && !drafts.length)) return [];
  const asked = new Set(messages.filter((message) => message.author.kind === 'user').flatMap((message) => message.parts.flatMap((part) => part.type === 'text' ? [part.text] : [])));
  const entered = messages.map((message) => message.author.kind === 'user' && message.parts.some((part) => part.type === 'text' && ENTRY_LABELS.includes(part.text || ''))).lastIndexOf(true);
  const talked = entered >= 0 && messages.slice(entered + 1).some((message) => message.author.kind === 'user');
  const justEntered = entered >= 0 && !talked;
  const settled = entered >= 0 && messages.slice(entered + 1).some((message) => message.parts.some((part) => /^Accepted/.test(part.text || '')));
  const accepted = drafts.filter((draft) => draft.state === 'accepted' && draft.kind !== 'agent');
  const ids = new Set(accepted.flatMap((draft) => draft.result?.goal_ids || []));
  const mine = goals.filter((goal) => goal.id && ids.has(goal.id));
  const latest = [...mine].reverse().find((goal) => goal.status && goal.status !== 'proposed');
  const studio = { label: '', onClick: () => ctx.onStudio({ goal: latest }) };
  const type = (label: string) => ({ label, onClick: () => say(label) });
  const tour = { icon: Compass, label: 'Show me around', onClick: ctx.onTour };
  const another = { label: 'Plan another goal', onClick: ctx.onWork };
  const entry = home.mode === 'task' && justEntered ? [{ label: 'Brainstorm first', onClick: () => void ctx.onEntry('brainstorm') }, tour]
    : home.mode === 'brainstorm' && !settled ? [type('Propose a goal from this'), tour]
      : home.mode === 'plan' && talked && !settled ? [type('Propose the plan'), type('What else do you need to know?')] : [];
  const progress = mine.length && mine.every((goal) => goal.status === 'done') ? [type('What did this cost?'), another, { ...studio, label: 'Go to the studio' }]
    : mine.length ? [{ ...studio, label: 'Watch it in the studio' }, type('What happens next?'), another]
      : home.state === 'work' ? [another, tour] : [];
  const options = drafts.some((draft) => draft.state === 'proposed') && !justEntered ? [type('Why is this needed?'), type('What happens next?')] : [...entry, ...progress];
  const fresh = options.filter((option) => !(ONCE.includes(option.label) && asked.has(option.label)));
  if (options.length) for (const option of [tour, another]) if (fresh.length < 2 && !fresh.some((item) => item.label === option.label)) fresh.push(option);
  return fresh.slice(0, 4);
}
