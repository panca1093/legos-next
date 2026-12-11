import { deliverableTabId } from '../hooks/useGoalChats';
import type { GoalChat, GoalEntry, GoalType, HealthzWorkflowState, WorkspaceSpace } from '../types/studio';

type QuestionEntry = Extract<GoalEntry, { kind: 'question' }>;

export type OverviewStatus = 'planned' | 'working' | 'needs' | 'done';

export interface OverviewNeed {
  kind: 'approval' | 'question';
  text: string;
  /** The goals-chat question this answers, when it comes from one. */
  entryId?: string;
  options: { id: string; label: string; recommended?: boolean }[];
}

/** One goal as every surface sees it: sidebar, tabs, inspector, board. */
export interface OverviewItem {
  key: string;
  title: string;
  spaceId: string;
  spaceName: string;
  type: GoalType;
  agentId: string;
  status: OverviewStatus;
  /** 1 plan, 2 work, 3 review, 4 accepted */
  stage: number;
  /** The tab to open first: the goal's session or deliverable, or the /healthz session. */
  tab: string;
  goalId?: string;
  sessionId?: string;
  detail?: string;
  needs?: OverviewNeed;
}

export const STATUS_LABEL: Record<OverviewStatus, string> = {
  planned: 'Planned',
  working: 'Working',
  needs: 'Needs you',
  done: 'Done',
};

export function buildOverview(
  spaces: WorkspaceSpace[],
  chats: Record<string, GoalChat>,
  healthz: HealthzWorkflowState
): OverviewItem[] {
  const items: OverviewItem[] = [];

  for (const sp of spaces) {
    // The scripted /healthz walkthrough is a goal in Payments platform too.
    if (sp.id === 'payments' && healthz.proposal) {
      const approval = healthz.approval === 'pending';
      const note = healthz.reviewDone && healthz.noteState === 'open' && !healthz.merged;
      items.push({
        key: 'legacy-healthz',
        title: 'Ship a /healthz endpoint with tests',
        spaceId: sp.id,
        spaceName: sp.name,
        type: 'code',
        agentId: 'kai',
        status: healthz.merged ? 'done' : approval || note ? 'needs' : healthz.started ? 'working' : 'planned',
        stage: healthz.merged ? 4 : healthz.reviewDone ? 3 : healthz.started ? 2 : 1,
        tab: 'healthz',
        sessionId: 'healthz',
        detail: healthz.merged ? 'Merged into main' : 'job/kai-healthz',
        needs: approval
          ? {
              kind: 'approval',
              text: 'Allow Kai to run go test ./...',
              options: [
                { id: 'allow', label: 'Allow once', recommended: true },
                { id: 'reject', label: 'Reject' },
              ],
            }
          : note
            ? { kind: 'question', text: 'Iris left a note on handlers/health.go:9', options: [] }
            : undefined,
      });
    }

    const chat = chats[sp.id];
    if (!chat) continue;
    for (const goal of Object.values(chat.goals)) {
      if (goal.status === 'discarded') continue;
      const q = chat.entries.find((e): e is QuestionEntry => e.kind === 'question' && e.goalId === goal.id && !e.answeredId);
      items.push({
        key: goal.id,
        title: goal.title,
        spaceId: sp.id,
        spaceName: sp.name,
        type: goal.type,
        agentId: goal.agentId,
        status: q ? 'needs' : goal.status === 'proposed' ? 'planned' : goal.status === 'done' ? 'done' : 'working',
        stage: { proposed: 1, running: 2, review: 3, done: 4, discarded: 0 }[goal.status],
        tab: !q && goal.sessionId ? goal.sessionId : deliverableTabId(sp.id, goal.id),
        goalId: goal.id,
        sessionId: goal.sessionId,
        detail: goal.prNumber ? `PR #${goal.prNumber}` : goal.branch,
        needs: q
          ? { kind: 'question', text: q.text, entryId: q.id, options: q.options.map(({ id, label, recommended }) => ({ id, label, recommended })) }
          : undefined,
      });
    }
  }
  return items;
}
