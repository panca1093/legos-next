import { AlertCircle, CheckCircle2, Clock, Loader2 } from 'lucide-react';
import type { Client, Schema } from './client';

export type Goal = Schema['Goal'];
export type GoalType = Schema['GoalType'];
export type Unblock = { blocker: Schema['Blocker']; action: Schema['BlockerAction'] };
export type Column = 'planned' | 'working' | 'needs' | 'done';

export const COLUMNS: Column[] = ['planned', 'working', 'needs', 'done'];
export const COLUMN_LABEL: Record<Column, string> = { planned: 'Planned', working: 'Working', needs: 'Needs you', done: 'Done' };
export const COLUMN_ICON = { planned: Clock, working: Loader2, needs: AlertCircle, done: CheckCircle2 } as const;
export const TYPE_NAME: Record<GoalType, string> = {
  code: 'Code', doc: 'Document', research: 'Research', decision: 'Decision', ops: 'Operation', data: 'Data',
};
export const ACCEPT_LABEL: Record<GoalType, string> = {
  code: 'Accept and open PR', doc: 'Accept document', research: 'Accept findings', decision: 'Accept', ops: 'Accept', data: 'Accept result',
};

export function column(goal: Goal): Column | null {
  if (goal.status === 'discarded') return null;
  if (goal.status === 'proposed') return 'planned';
  if (goal.status === 'done') return 'done';
  return goal.status === 'review' || goal.phase === 'blocked' ? 'needs' : 'working';
}

/** 1 plan, 2 work, 3 review, 4 accepted */
export function stage(goal: Goal) {
  return { proposed: 1, running: 2, review: 3, done: 4, discarded: 0 }[goal.status || 'discarded'];
}

export function detail(goal: Goal) {
  const delivery = goal.delivery;
  if (delivery?.pr_number) return `PR #${delivery.pr_number}`;
  return delivery?.branch;
}

export function needsText(goal: Goal) {
  if (goal.status === 'review') return goal.delivery?.state === 'failed' ? `Delivery failed: ${goal.delivery.error}` : 'Checks passed and waiting for your accept';
  return goal.phase === 'blocked' ? goal.blockers?.map(({ text }) => text).join(' · ') || goal.reason || 'Blocked' : undefined;
}

/** What the owner answers in words; every other action is a button. */
export const answers = (goal: Goal) => (goal.blockers || []).filter(({ actions }) => actions.some(({ kind }) => kind === 'answer'));

/** The buttons that let a blocked goal go on, as the server lists them. */
export const ways = (goal: Goal): Unblock[] => (goal.blockers || []).flatMap((blocker) => blocker.actions.filter(({ kind }) => kind !== 'answer').map((action) => ({ blocker, action })));

export function wayLabel(goal: Goal, { blocker, action }: Unblock) {
  const more = (total: number | undefined, had: number | null | undefined, unit: string) => total ? `+${(total - (had || 0)).toLocaleString()} ${unit}` : '';
  if (action.kind === 'retry') return 'Try again';
  if (action.kind === 'raise_job_tokens') return `Continue (${more(action.tokens, goal.issues?.find(({ id }) => id === blocker.issue_id)?.token_budget, 'tokens')})`;
  const added = action.kind === 'raise_limits' ? [more(action.tokens, goal.limits?.tokens, 'tokens'), more(action.minutes, goal.limits?.minutes, 'minutes')].filter(Boolean) : [];
  return added.length ? `Continue (${added.join(', ')})` : 'Continue';
}

/** Whose reason it is: the agent, or the job when the agent has several. */
export function whose(goal: Goal, blocker: Schema['Blocker'], agents: Schema['Agent'][]) {
  const same = goal.blockers?.filter(({ agent_id }) => agent_id && agent_id === blocker.agent_id) || [];
  const job = same.length > 1 && goal.issues?.find(({ id }) => id === blocker.issue_id)?.title;
  return job || agents.find(({ id }) => id === blocker.agent_id)?.name;
}

/** Every action goes through one door, which knows the amounts. */
export const unblock = async (api: Client, goalId: string, { blocker, action }: Unblock, answer?: string, attachments?: Schema['Attachments']) =>
  (await api.request<Goal>(`/goals/${goalId}/unblock`, 'POST', { blocker: blocker.id, action: action.kind, answer: answer || undefined, attachments })).data;

export function upsert(goals: Goal[], goal: Goal) {
  return goals.some((item) => item.id === goal.id) ? goals.map((item) => item.id === goal.id ? goal : item) : [...goals, goal];
}

export type DoneItem = { text: string; state: 'pending' | 'running' | 'met' | 'failed'; by: string };

/** Acceptance criteria of a task, falling back to draft criteria for older goals. */
export function criteriaOf(goal: Goal, fallback?: string[]): string[] {
  return goal.done_criteria?.length ? goal.done_criteria : fallback?.length ? fallback : [];
}

/** Items shown under "Done when" on a card: criteria (or "No criteria written") above its checks. */
export function doneWhenItems(goal: Goal, fallback?: string[]): DoneItem[] {
  const criteria = criteriaOf(goal, fallback);
  const done: DoneItem[] = criteria.length
    ? criteria.map((text) => ({ text, state: goal.status === 'done' ? 'met' : 'pending', by: '' }))
    : [{ text: 'No criteria written', state: 'pending', by: '' }];
  const checks: DoneItem[] = (goal.checks || []).map((check) => ({
    text: check.title || (check.spec?.run as string) || (check.spec?.url as string) || `${check.kind} check`,
    state: check.state === 'passed' ? 'met' : check.state === 'failed' ? 'failed' : check.state === 'running' ? 'running' : 'pending',
    by: check.kind || '',
  }));
  return [...done, ...checks];
}
