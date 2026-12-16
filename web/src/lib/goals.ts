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

export function continueLimit(goal: Goal) {
  if (goal.phase !== 'blocked') return undefined;
  const { tokens, minutes } = goal.limits || {};
  const used = goal.used || {};
  if (goal.reason?.startsWith('Token limit') && tokens) {
    const next = Math.min(Math.ceil((Math.max(tokens, used.tokens || 0) + CHUNK.tokens) / 10_000) * 10_000, 10_000_000);
    return next > tokens ? { body: { tokens: next }, label: `+${CHUNK.tokens.toLocaleString()} tokens` } : undefined;
  }
  if (goal.reason?.startsWith('Time limit') && minutes) {
    const next = Math.min(Math.ceil(Math.max(minutes, used.minutes || 0) + CHUNK.minutes), 24 * 60);
    return next > minutes ? { body: { minutes: next }, label: `+${CHUNK.minutes} minutes` } : undefined;
  }
  return undefined;
}

export function upsert(goals: Goal[], goal: Goal) {
  return goals.some((item) => item.id === goal.id) ? goals.map((item) => item.id === goal.id ? goal : item) : [...goals, goal];
}
