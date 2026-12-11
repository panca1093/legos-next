import { useState } from 'react';
import { Button } from 'virtual:legos-design-system';
import { CircleAlert, ExternalLink, Loader2 } from 'lucide-react';
import { GoalTypeIcon } from './GoalTypeIcon';
import type { Schema } from '../lib/client';
import { ACCEPT_LABEL, TYPE_NAME, needsText, stage, type Goal } from '../lib/goals';

export type GoalAction = 'start' | 'decline' | 'cancel' | 'accept' | 'publish';
const STAGES = ['Discarded', 'Plan', 'Work', 'Review', 'Accepted'];
const MARK = { passed: '✓', failed: '✕', running: '…', cancelled: '–', pending: '·' } as const;

export function StageBar({ goal }: { goal: Goal }) {
  const label = STAGES[stage(goal)];
  return <div className="goal-stage" role="img" aria-label={`Progress: ${label}`} title={label}>
    {[1, 2, 3, 4].map((n) => <span key={n} data-on={n <= stage(goal)} />)}
  </div>;
}

/** Renders a goal_proposal or goal_result card from the goal's current state; the card stores only a reference. */
export function GoalCard({ goal, agents, result, onAction, onDiff, onRevise }: {
  goal?: Goal; agents: Schema['Agent'][]; result?: boolean; onAction: (id: string, action: GoalAction) => Promise<void>;
  onDiff: (goal: Goal) => void;
  onRevise?: (goal: Goal) => void;
}) {
  const [pending, setPending] = useState<GoalAction>();
  if (!goal?.id || !goal.status || (result && !['review', 'done'].includes(goal.status))) return null;
  const id = goal.id;
  const type = goal.type || 'code';
  const act = (action: GoalAction) => { setPending(action); void onAction(id, action).finally(() => setPending(undefined)); };
  const agent = (agentId?: string) => agents.find((item) => item.id === agentId)?.name || 'Agent';
  const delivery = goal.delivery;
  const need = needsText(goal);
  const button = (action: GoalAction, label: string, primary = false) =>
    <button type="button" className={primary ? 'primary-button' : 'secondary-button'} disabled={Boolean(pending)} onClick={() => act(action)}>
      {pending === action && <Loader2 size={13} className="animate-spin" aria-hidden />}{label}
    </button>;
  return <section className="goal-card" aria-label={goal.title} data-status={goal.status}>
    <header>
      <span className="goal-kind"><GoalTypeIcon type={type} />
        <strong>{result ? 'Result' : goal.status === 'proposed' ? 'Proposed goal' : 'Goal'}</strong><span>· {TYPE_NAME[type]}</span></span>
    </header>
    <h3>{goal.title}</h3>
    <StageBar goal={goal} />
    {!result && !!goal.checks?.length && <div className="goal-section">
      <h4>Done when</h4>
      {goal.checks.map((check) => <p className="goal-check" key={check.id || check.spec?.run as string}>
        <span data-state={check.state} aria-label={check.state}>{MARK[check.state || 'pending']}</span>
        {check.title || (check.spec?.run as string) || (check.spec?.url as string) || `${check.kind} check`}
      </p>)}
    </div>}
    {!result && !!goal.issues?.length && <div className="goal-section">
      <h4>Issues</h4>
      {goal.issues.map((issue) => <p className="goal-issue" key={issue.id}>
        <strong>{agent(issue.agent_id)}</strong><span>{issue.title}</span>
        <small data-status={issue.status}>{issue.status?.replaceAll('_', ' ')}</small>
      </p>)}
    </div>}
    <footer>
      {goal.status === 'proposed' && <>
        {button('start', 'Start goal', true)}
        {onRevise && <button type="button" className="secondary-button" disabled={Boolean(pending)} onClick={() => onRevise(goal)}>Revise</button>}
        {button('decline', 'Discard')}<small>or reply “go”</small></>}
      {goal.status === 'running' && <>
        <span className="goal-note"><Loader2 size={13} className="animate-spin" aria-hidden />
          {goal.phase === 'checking' ? 'Checking' : goal.phase === 'blocked' ? 'Blocked' : 'Working'}</span>
        {button('cancel', 'Stop')}</>}
      {goal.status === 'review' && !result && <span className="goal-note">Waiting on you</span>}
      {goal.status === 'review' && result && <>
        {button(delivery?.state === 'failed' ? 'publish' : 'accept', delivery?.state === 'failed' ? 'Retry publish' : ACCEPT_LABEL[type], true)}
        {button('cancel', 'Discard')}</>}
      {goal.status === 'done' && <span className="goal-note" data-tone="ok">
        {delivery?.state === 'pr_open' ? <>Done · PR #{delivery.pr_number} opened{delivery.pr_url &&
          <a href={delivery.pr_url} target="_blank" rel="noreferrer" aria-label={`Open PR #${delivery.pr_number}`}><ExternalLink size={12} aria-hidden /></a>}</>
          : delivery?.state === 'branch_ready' ? `Branch ready, no remote · ${delivery.branch}` : 'Accepted'}</span>}
      {result && type === 'code' && delivery?.state !== 'pr_open' && goal.candidate?.worktree_id && goal.candidate?.sha &&
        <Button variant="quiet" size="sm" onClick={() => onDiff(goal)}>Preview diff</Button>}
      {goal.status === 'discarded' && <span className="goal-note">{goal.outcome === 'declined' ? 'Discarded' : 'Stopped'}</span>}
    </footer>
    {need && (result || goal.status !== 'review') && <p className="goal-need" role="status"><CircleAlert size={13} aria-hidden />{need}</p>}
  </section>;
}
