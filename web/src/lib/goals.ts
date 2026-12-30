import { AlertCircle, CheckCircle2, Clock, Loader2 } from 'lucide-react';
import type { Schema } from './client';

export type Goal = Schema['Goal'];
export type GoalType = Schema['GoalType'];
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
  return goal.phase === 'blocked' ? goal.reason || 'Blocked' : undefined;
}

const CHUNK = { tokens: 80_000, minutes: 30 };

/** How a blocked goal goes on, by the numbers and states that the server decides by: its reason is only words. */
export function wayOn(goal: Goal): { action: 'limits' | 'resume'; label: string; body?: { tokens?: number; minutes?: number } } | undefined {
  if (goal.status !== 'running' || goal.phase !== 'blocked') return undefined;
  const { tokens, minutes } = goal.limits || {};
  const used = { tokens: goal.used?.tokens || 0, minutes: goal.used?.minutes || 0 };
  const noTokens = tokens !== undefined && used.tokens >= tokens;
  const noTime = minutes !== undefined && used.minutes >= minutes;
  if (noTokens || noTime) {
    const next = {
      ...(noTokens && { tokens: Math.min(Math.ceil((used.tokens + CHUNK.tokens) / 10_000) * 10_000, 10_000_000) }),
      ...(noTime && { minutes: Math.min(Math.ceil(used.minutes + CHUNK.minutes), 24 * 60) }),
    };
    if ((next.tokens ?? Infinity) <= used.tokens || (next.minutes ?? Infinity) <= used.minutes) return undefined;
    const added = [noTokens && `+${CHUNK.tokens.toLocaleString()} tokens`, noTime && `+${CHUNK.minutes} minutes`].filter(Boolean);
    return { action: 'limits', label: `Continue (${added.join(', ')})`, body: next };
  }
  if (goal.issues?.some(({ status }) => ['blocked', 'in_progress', 'in_review'].includes(status || ''))) return undefined;
  return { action: 'resume', label: 'Continue' };
}

/** The questions to the user without those that a blocked goal shows and answers itself. */
export function looseQuestions(questions: Schema['PacketQuestion'][], goals: Goal[]) {
  return questions.filter(({ goal_id, from }) => !goals.some((goal) => goal.id === goal_id && goal.status === 'running' && goal.phase === 'blocked'
    && goal.issues?.some((issue) => issue.status === 'blocked' && issue.agent_id === from.agent_id)));
}

export function upsert(goals: Goal[], goal: Goal) {
  return goals.some((item) => item.id === goal.id) ? goals.map((item) => item.id === goal.id ? goal : item) : [...goals, goal];
}
