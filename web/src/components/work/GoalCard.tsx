import { useState, type ComponentProps } from 'react';
import { Button, GoalCard as DSGoalCard } from 'virtual:legos-design-system';
import { ExternalLink } from 'lucide-react';
import { morphed, type Schema } from '../../lib/client';
import { ACCEPT_LABEL, TYPE_NAME, needsText, stage, wayLabel, ways, type Goal, type Unblock } from '../../lib/goals';

export type GoalAction = 'start' | 'decline' | 'cancel' | 'accept' | 'publish' | 'pause' | 'resume' | Unblock;
const STAGES = ['Discarded', 'Plan', 'Work', 'Review', 'Accepted'];
type DsGoalCardProps = ComponentProps<typeof DSGoalCard>;
type DsRole = NonNullable<NonNullable<DsGoalCardProps['jobs']>[number]['role']>;
type DsRunState = NonNullable<DsGoalCardProps['state']>;
const ROLES: ReadonlySet<string> = new Set<DsRole>(['planner', 'builder', 'reviewer', 'writer', 'researcher']);

export function StageBar({ goal }: { goal: Goal }) {
  const label = STAGES[stage(goal)];
  return <div className="goal-stage" role="img" aria-label={`Progress: ${label}`} title={label}>
    {[1, 2, 3, 4].map((n) => <span key={n} data-on={n <= stage(goal)} />)}
  </div>;
}

/** The buttons that the server lists for a blocked goal. With several, each says whose job it is for. */
export function Ways({ goal, agents, busy, onAction }: { goal: Goal; agents: Schema['Agent'][]; busy: boolean; onAction: (action: Unblock) => void }) {
  const all = ways(goal);
  return all.map((way, index) => {
    const name = all.length > 1 && agents.find(({ id }) => id === way.blocker.agent_id)?.name;
    return <Button key={index} variant="accent" size="sm" icon={way.action.kind === 'retry' ? 'refresh' : 'play'} disabled={busy} onClick={() => onAction(way)}>{wayLabel(goal, way)}{name && ` · ${name}`}</Button>;
  });
}

/** Renders a goal_proposal or goal_result card using the design system's GoalCard. */
export function GoalCard({ goal, agents, result, criteria, onAction, onDiff, onOpen, onRevise }: {
  goal?: Goal; agents: Schema['Agent'][]; result?: boolean; criteria?: string[]; onAction: (id: string, action: GoalAction) => Promise<void>;
  onDiff: (goal: Goal) => void;
  onOpen?: (id: string) => void;
  onRevise?: (goal: Goal) => void;
}) {
  const [pending, setPending] = useState<GoalAction>();
  if (!goal?.id || !goal.status || (result && !['review', 'done'].includes(goal.status))) return null;
  const id = goal.id;
  const type = goal.type || 'code';
  const act = (action: GoalAction) => { setPending(action); void morphed().then(() => onAction(id, action)).finally(() => setPending(undefined)); };
  const findAgent = (agentId?: string) => agents.find((item) => item.id === agentId);
  const toRole = (role?: string): DsRole | undefined => {
    const lower = role?.toLowerCase();
    return lower && ROLES.has(lower) ? (lower as DsRole) : undefined;
  };
  const delivery = goal.delivery;
  const need = needsText(goal);
  const needs = goal.status === 'proposed' || (goal.status === 'review' && Boolean(result)) || goal.phase === 'blocked';

  const statusMeta = (): { state: DsRunState; label: string } => {
    if (goal.status === 'proposed') return { state: 'needs', label: 'Proposed task' };
    if (goal.status === 'running') {
      if (goal.phase === 'blocked') return { state: 'needs', label: 'Blocked' };
      if (goal.paused) return { state: 'queued', label: 'Paused' };
      return { state: 'working', label: goal.phase === 'checking' ? 'Checking' : 'Working' };
    }
    if (goal.status === 'review') return { state: 'needs', label: result ? 'Result · Needs you' : 'Waiting on you' };
    if (goal.status === 'done') return { state: 'done', label: 'Done' };
    return { state: 'failed', label: goal.outcome === 'declined' ? 'Discarded' : 'Stopped' };
  };
  const { state, label: stateLabel } = statusMeta();

  const checks = !result ? (goal.checks || []).map((check) => ({
    text: check.title || (check.spec?.run as string) || (check.spec?.url as string) || `${check.kind} check`,
    state: (check.state === 'passed' ? 'met' : check.state === 'failed' ? 'failed' : check.state === 'running' ? 'running' : 'pending') as 'pending' | 'running' | 'met' | 'failed',
    by: check.kind,
  })) : undefined;

  const ordered = Boolean(goal.issues?.some((issue) => issue.blocked_by?.length));
  const stepIndex = new Map<string, number>();
  (goal.issues || []).forEach((issue, index) => {
    if (issue.key) stepIndex.set(issue.key, index + 1);
  });
  const jobs = !result && goal.issues?.length ? goal.issues.map((issue, index) => {
    const member = findAgent(issue.agent_id);
    const title = issue.title || issue.key || '';
    const deps = (issue.blocked_by || []).map((key) => {
      const n = stepIndex.get(key);
      return n ? `#${n}` : key;
    });
    const prefix = ordered ? `${index + 1}. ` : '';
    const statusTag = goal.status !== 'proposed' && issue.status ? ` · ${issue.status.replaceAll('_', ' ')}` : '';
    const depTag = deps.length ? ` (after ${deps.join(', ')})` : '';
    return {
      agent: member?.name || 'Agent',
      role: toRole(member?.role),
      task: `${prefix}${title}${depTag}${statusTag}`,
      branch: delivery?.branch || '',
    };
  }) : undefined;

  const done = criteria?.map((item) => ({ text: item, state: (goal.status === 'done' ? 'met' : 'pending') as 'met' | 'pending', by: '' }));
  const doneWhen = checks?.length ? checks : done;

  const showNeed = Boolean(need && (result || goal.status !== 'review'));
  const summary = showNeed
    ? `${TYPE_NAME[type]} · ${need}`
    : `${result ? 'Result' : 'Task'} · ${TYPE_NAME[type]}`;

  let actions: React.ReactNode = null;
  if (goal.status === 'proposed') {
    actions = <>
      <Button variant="accent" size="sm" icon="play" busy={pending === 'start'} disabled={Boolean(pending) && pending !== 'start'} onClick={() => act('start')}>Start task</Button>
      {onRevise && <Button variant="quiet" size="sm" icon="refresh" disabled={Boolean(pending)} onClick={() => onRevise(goal)}>Revise</Button>}
      <span className="lx-muted text-body-sm">or reply “go”</span>
      <Button className="ml-auto" size="sm" icon="x" busy={pending === 'decline'} disabled={Boolean(pending) && pending !== 'decline'} onClick={() => act('decline')}>Discard</Button>
    </>;
  } else if (goal.status === 'running') {
    actions = <>
      {goal.phase === 'blocked' && <Ways goal={goal} agents={agents} busy={Boolean(pending)} onAction={act} />}
      <Button className="ml-auto" size="sm" icon="x" busy={pending === 'cancel'} disabled={Boolean(pending) && pending !== 'cancel'} onClick={() => act('cancel')}>Stop</Button>
    </>;
  } else if (goal.status === 'review' && result) {
    actions = <>
      <Button variant="accent" size="sm" icon="check" busy={pending === (delivery?.state === 'failed' ? 'publish' : 'accept')} disabled={Boolean(pending) && pending !== (delivery?.state === 'failed' ? 'publish' : 'accept')} onClick={() => act(delivery?.state === 'failed' ? 'publish' : 'accept')}>
        {delivery?.state === 'failed' ? 'Retry publish' : ACCEPT_LABEL[type]}
      </Button>
      {type === 'code' && delivery?.state !== 'pr_open' && goal.candidate?.worktree_id && goal.candidate?.sha &&
        <Button variant="quiet" size="sm" icon="eye" onClick={() => onDiff(goal)}>Preview diff</Button>}
      <Button className="ml-auto" size="sm" icon="x" busy={pending === 'cancel'} disabled={Boolean(pending) && pending !== 'cancel'} onClick={() => act('cancel')}>Discard</Button>
    </>;
  } else if (goal.status === 'done') {
    actions = <span className="goal-note" data-tone="ok">
      {delivery?.state === 'pr_open' ? <>Done · PR #{delivery.pr_number} opened{delivery.pr_url &&
        <a href={delivery.pr_url} target="_blank" rel="noreferrer" aria-label={`Open PR #${delivery.pr_number}`}><ExternalLink size={12} aria-hidden /></a>}</>
        : delivery?.state === 'branch_ready' ? `Branch ready, no remote · ${delivery.branch}` : 'Accepted'}
    </span>;
  }

  return <section aria-label={goal.title} data-status={goal.status}>
    {showNeed && <p className="sr-only" role="status">{need}</p>}
    <DSGoalCard
      title={goal.title || 'Task'}
      needs={needs}
      state={state}
      stateLabel={stateLabel}
      summary={summary}
      checks={doneWhen}
      jobs={jobs}
      actions={onOpen && goal.status !== 'proposed' ? <>{actions}<Button variant="ghost" size="sm" trailing="arrowRight" onClick={() => onOpen(id)}>Open task</Button></> : actions}
    />
  </section>;
}
