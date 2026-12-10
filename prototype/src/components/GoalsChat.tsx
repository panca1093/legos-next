import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { ChevronRight, FileText, FolderGit2, Loader2, Sparkles } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { Composer, ComposerChip } from './Composer';
import { ChatSettingsButton, chatSurfaceStyle } from './ChatSettings';
import type { ChatPrefs } from './ChatSettings';
import { EventRow, ToolStepList } from './ChatThread';
import { GoalTypeIcon } from './GoalTypeIcon';
import { DELIVERABLE_LABEL, GOAL_TYPES, TYPE_NAME, goalSuggestions, workSteps } from '../hooks/useGoalChats';
import type { AgentProfile, GoalChat, GoalType, SpaceGoal, WorkspaceSpace } from '../types/studio';

interface GoalsChatProps {
  space: WorkspaceSpace;
  chat: GoalChat;
  agents: AgentProfile[];
  prefs: ChatPrefs;
  onChangePrefs: (prefs: ChatPrefs) => void;
  onSend: (text: string) => void;
  onStart: (goalId: string) => void;
  onDiscard: (goalId: string) => void;
  onChangePlan: (goalId: string) => void;
  onChangeType: (goalId: string, type: GoalType) => void;
  onOpenDeliverable: (goalId: string) => void;
  onAnswer: (entryId: string, optionId: string) => void;
  onOpenSession: (id: string) => void;
}

/** 1 Plan, 2 Work, 3 Review, 4 Accepted; 0 when discarded. */
function stageOf(goal: SpaceGoal): number {
  return { proposed: 1, running: 2, review: 3, done: 4, discarded: 0 }[goal.status];
}

const PRIMARY_BTN =
  'rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] transition-colors hover:bg-[var(--accent-bright)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]';
const SECONDARY_BTN =
  'rounded-ds-md border border-[var(--border-subtle)] px-4 py-2 text-label font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] disabled:opacity-40';

export function GoalsChat({
  space,
  chat,
  agents,
  prefs,
  onChangePrefs,
  onSend,
  onStart,
  onDiscard,
  onChangePlan,
  onChangeType,
  onOpenDeliverable,
  onAnswer,
  onOpenSession,
}: GoalsChatProps) {
  const [draft, setDraft] = useState('');
  const endRef = useRef<HTMLDivElement>(null);
  const agentById = (id: string) => agents.find((a) => a.id === id) ?? agents[0];

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' });
  }, [chat.entries.length, chat.typing]);

  const goals = Object.values(chat.goals);
  const running = goals.filter((g) => g.status === 'running').length;
  const needsYou = chat.entries.some((e) => e.kind === 'question' && !e.answeredId);
  const workers = Array.from(new Set(goals.filter((g) => g.status !== 'discarded').map((g) => g.agentId)));
  const waitingProposal = goals.some((g) => g.status === 'proposed');

  const submit = () => {
    if (!draft.trim()) return;
    onSend(draft);
    setDraft('');
  };

  const statusText = needsYou
    ? { text: 'Waiting on you', cls: 'text-[var(--warn)]' }
    : running > 0
      ? { text: `${running} ${running === 1 ? 'goal' : 'goals'} running`, cls: 'text-[var(--accent)]' }
      : { text: goals.length ? 'Nothing running' : 'No goals yet', cls: 'text-[var(--ink-muted)]' };

  const bubble = (key: string, agentId: string, time: string | undefined, children: ReactNode) => (
    <div key={key} id={`goal-q-${key}`} className="animate-msg-rise flex items-start gap-3">
      <AgentIcon agent={agentById(agentId)} size="md" className="mt-1" />
      <div className="min-w-0 flex-1 space-y-2">
        <div className="flex items-center justify-between text-label">
          <span className="font-semibold text-[var(--ink)]">{agentById(agentId).name}</span>
          {time ? <span className="font-mono tabular-nums text-[var(--ink-muted)]">{time}</span> : null}
        </div>
        {children}
      </div>
    </div>
  );

  const renderProposal = (goal: SpaceGoal) => {
    const reached = goal.status === 'review' || goal.status === 'done';
    const checkDone = (i: number) => (i === 0 ? reached : goal.status === 'done');
    return (
      <div className="space-y-4 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2 text-label text-[var(--ink-muted)]">
          <span className="flex items-center gap-2">
            <span className="text-[var(--accent)]">
              <GoalTypeIcon type={goal.type} />
            </span>
            <span className="font-medium text-[var(--accent)]">{goal.status === 'proposed' ? 'Proposed goal' : 'Goal'}</span>
            <span>· {TYPE_NAME[goal.type]}</span>
          </span>
          <span className="flex items-center gap-2">
            {goal.status === 'proposed' ? (
              <span role="group" aria-label="Goal type" className="flex items-center gap-1">
                {GOAL_TYPES.filter((t) => t !== 'code' || space.repos.length > 0).map((t) => (
                  <button
                    key={t}
                    type="button"
                    onClick={() => onChangeType(goal.id, t)}
                    aria-pressed={goal.type === t}
                    aria-label={TYPE_NAME[t]}
                    title={TYPE_NAME[t]}
                    className={`flex h-6 w-6 items-center justify-center rounded-ds-sm transition-colors ${
                      goal.type === t
                        ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                        : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                    }`}
                  >
                    <GoalTypeIcon type={t} />
                  </button>
                ))}
              </span>
            ) : null}
            <span className="tabular-nums">{goal.repoName ?? space.name} · {goal.est}</span>
          </span>
        </div>
        <div className="font-display text-title font-semibold text-[var(--ink)]">{goal.title}</div>
        <div
          className="flex gap-1"
          role="img"
          aria-label={`Progress: ${['Discarded', 'Plan', 'Work', 'Review', 'Accepted'][stageOf(goal)]}`}
          title={['Discarded', 'Plan', 'Work', 'Review', 'Accepted'][stageOf(goal)]}
        >
          {[1, 2, 3, 4].map((n) => (
            <span key={n} className={`h-1 flex-1 rounded-full ${n <= stageOf(goal) ? 'bg-[var(--accent-bright)]' : 'bg-[var(--surface-hover)]'}`} />
          ))}
        </div>

        <div className="space-y-2">
          <div className="text-label font-medium text-[var(--ink-muted)]">Done when</div>
          {goal.checks.map((c, i) => (
            <div key={c} className="flex items-center gap-3 text-body">
              <span
                className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-label font-semibold ${
                  checkDone(i) ? 'bg-[var(--ok-soft)] text-[var(--ok)]' : 'bg-[var(--surface-subtle)] text-[var(--ink-muted)]'
                }`}
                aria-label={checkDone(i) ? 'Met' : 'Not yet'}
              >
                {checkDone(i) ? '✓' : '·'}
              </span>
              <span className="text-[var(--ink-secondary)]">{c}</span>
            </div>
          ))}
        </div>

        <div className="space-y-2 border-t border-[var(--border-subtle)] pt-3">
          <div className="text-label font-medium text-[var(--ink-muted)]">Jobs</div>
          <div className="divide-y divide-[var(--border-subtle)] text-body">
            {goal.jobs.map((j) => (
              <div key={j.agentId} className="flex items-center justify-between py-2">
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-[var(--ink)]">{agentById(j.agentId).name}</span>
                  <span className="text-[var(--ink-secondary)]">{j.label}</span>
                </div>
                <span className="font-mono text-label text-[var(--ink-muted)]">{j.where}</span>
              </div>
            ))}
          </div>
        </div>

        {goal.status === 'proposed' ? (
          <div className="flex flex-wrap items-center gap-3 pt-1">
            <button type="button" onClick={() => onStart(goal.id)} className={PRIMARY_BTN}>
              Start goal
            </button>
            <button type="button" onClick={() => onChangePlan(goal.id)} disabled={goal.planChanged} className={SECONDARY_BTN}>
              Change the plan
            </button>
            <button type="button" onClick={() => onDiscard(goal.id)} className="rounded-ds-md px-3 py-2 text-label font-medium text-[var(--ink-muted)] transition-colors hover:text-[var(--err)]">
              Discard
            </button>
            <span className="text-label text-[var(--ink-muted)]">or reply “go”</span>
          </div>
        ) : (
          <div
            className={`flex items-center gap-2 text-label ${
              goal.status === 'done' ? 'font-medium text-[var(--ok)]' : goal.status === 'review' ? 'font-medium text-[var(--warn)]' : 'text-[var(--ink-muted)]'
            }`}
          >
            {goal.status === 'running' ? <Loader2 className="h-3 w-3 animate-spin text-[var(--accent)]" /> : null}
            {goal.status === 'running' && `Started by Panca · ${goal.startedAt} · working in ${goal.branch ?? space.name}`}
            {goal.status === 'review' && 'Waiting on you'}
            {goal.status === 'done' && (goal.prNumber ? `Done · PR #${goal.prNumber} opened` : 'Done')}
            {goal.status === 'discarded' && 'Discarded'}
            {goal.status !== 'discarded' ? (
              <button
                type="button"
                onClick={() => onOpenDeliverable(goal.id)}
                className="ml-auto inline-flex items-center gap-1 font-medium text-[var(--accent)] hover:underline"
              >
                Open {DELIVERABLE_LABEL[goal.type]}
                <ChevronRight className="h-3 w-3" />
              </button>
            ) : null}
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-6 py-3">
        <div className="flex min-w-0 items-center gap-3">
          <h2 className="font-display truncate text-body font-semibold text-[var(--ink)]">{space.name} · goals</h2>
          <span className="text-[var(--border-strong)]" aria-hidden="true">/</span>
          <span className={`whitespace-nowrap text-label font-medium ${statusText.cls}`}>{statusText.text}</span>
        </div>
        <div className="flex items-center gap-2">
          <div className="flex items-center gap-1" aria-label="Active participants">
            {['rhea', ...workers].map((id) => (
              <AgentIcon key={id} agent={agentById(id)} size="sm" />
            ))}
          </div>
          <ChatSettingsButton prefs={prefs} onChange={onChangePrefs} />
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto space-y-6" style={chatSurfaceStyle(prefs)}>
          {chat.entries.map((e) => {
            if (e.kind === 'user') {
              return (
                <div key={e.id} className="animate-msg-rise flex justify-end">
                  <div className="max-w-[78%] rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-4 py-2 text-body leading-6 text-[var(--ink)]">
                    {e.text}
                  </div>
                </div>
              );
            }
            if (e.kind === 'rhea') {
              return bubble(e.id, 'rhea', e.time, <p className="text-body leading-6 text-[var(--ink-secondary)]">{e.text}</p>);
            }
            if (e.kind === 'proposal') {
              const goal = chat.goals[e.goalId];
              return goal ? (
                <div key={e.id} className="animate-msg-rise pl-8">
                  {renderProposal(goal)}
                </div>
              ) : null;
            }
            if (e.kind === 'event') {
              return (
                <EventRow key={e.id}>
                  {e.text}
                  {e.sessionId && e.linkLabel ? (
                    <>
                      {' '}
                      <button
                        type="button"
                        onClick={() => onOpenSession(e.sessionId!)}
                        className="inline-flex items-center gap-1 font-medium text-[var(--ink)] hover:text-[var(--accent)] hover:underline"
                      >
                        {e.linkLabel}
                        <ChevronRight className="h-3 w-3" />
                      </button>
                    </>
                  ) : e.linkLabel ? (
                    <span className="font-medium text-[var(--ink)]"> {e.linkLabel}</span>
                  ) : null}
                  {e.suffix ? <> {e.suffix}</> : null}
                </EventRow>
              );
            }
            if (e.kind === 'work') {
              const goal = chat.goals[e.goalId];
              return goal ? (
                <div key={e.id} className="pl-8">
                  <ToolStepList steps={workSteps(goal)} onOpenFile={() => {}} />
                </div>
              ) : null;
            }
            if (e.kind === 'update') {
              const goal = chat.goals[e.goalId];
              return (
                <div key={e.id} className="animate-msg-rise pl-8">
                  <div className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-4">
                    <div className="flex items-center justify-between text-label text-[var(--ink-muted)]">
                      <span className="flex items-center gap-2">
                        <AgentIcon agent={agentById(e.agentId)} size="xs" showTooltip={false} />
                        Update from <span className="font-semibold text-[var(--ink)]">{agentById(e.agentId).name}</span>
                      </span>
                      <span className="font-mono tabular-nums">{e.time}</span>
                    </div>
                    <p className="text-body leading-6 text-[var(--ink-secondary)]">{e.text}</p>
                    {goal ? (
                      <div className="flex flex-wrap gap-x-4 gap-y-1">
                        <button
                          type="button"
                          onClick={() => onOpenDeliverable(goal.id)}
                          className="inline-flex items-center gap-1 text-label font-medium text-[var(--accent)] hover:underline"
                        >
                          Open the {DELIVERABLE_LABEL[goal.type]}
                          <ChevronRight className="h-3 w-3" />
                        </button>
                        {goal.sessionId ? (
                          <button
                            type="button"
                            onClick={() => onOpenSession(goal.sessionId!)}
                            className="inline-flex items-center gap-1 text-label font-medium text-[var(--ink-muted)] hover:text-[var(--ink)] hover:underline"
                          >
                            {agentById(e.agentId).name}’s session
                            <ChevronRight className="h-3 w-3" />
                          </button>
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                </div>
              );
            }
            return bubble(
              e.id,
              'rhea',
              e.time,
              <>
                <p className="text-body leading-6 text-[var(--ink-secondary)]">{e.text}</p>
                {!e.answeredId ? (
                  <div className="flex flex-wrap gap-2" aria-label="Suggested replies">
                    {e.options.map((o) => (
                      <button
                        key={o.id}
                        type="button"
                        onClick={() => onAnswer(e.id, o.id)}
                        className={
                          o.recommended
                            ? 'rounded-ds-md border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-3 py-2 text-label font-medium text-[var(--accent)] transition-colors hover:bg-[var(--surface-hover)]'
                            : 'rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                        }
                      >
                        {o.label}
                        {o.recommended ? <span className="ml-2 font-normal opacity-70">Recommended</span> : null}
                      </button>
                    ))}
                  </div>
                ) : null}
              </>
            );
          })}

          {chat.typing ? (
            <div className="flex items-center gap-3 text-label text-[var(--ink-muted)]">
              <AgentIcon agent={agentById('rhea')} size="md" />
              <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" />
              <span className="font-mono text-body-sm">Working…</span>
            </div>
          ) : null}
          <div ref={endRef} />
        </div>
      </div>

      <div className="border-t border-[var(--border-subtle)] bg-[var(--surface)] px-6 py-4">
        <div className="relative mx-auto space-y-3" style={chatSurfaceStyle(prefs)}>
          {!needsYou && !waitingProposal && !chat.typing ? (
            <div className="flex flex-wrap gap-2">
              {goalSuggestions(space).map((sg) => (
                <button
                  key={sg}
                  type="button"
                  onClick={() => onSend(sg)}
                  className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label font-medium text-[var(--ink-secondary)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--ink)]"
                >
                  {sg}
                </button>
              ))}
            </div>
          ) : null}

          <Composer
            value={draft}
            onChange={setDraft}
            onSend={submit}
            label={`Describe a goal for ${space.name}`}
            placeholder="Describe a goal. Code, a document, research, anything."
            context={
              space.repos.length > 0 ? (
                space.repos.map((r) => <ComposerChip key={r.id} icon={FolderGit2} label={r.name} chevron={false} />)
              ) : (
                <ComposerChip icon={FileText} label={`${space.docCount} docs · ${space.linkCount} links`} chevron={false} />
              )
            }
            model={<ComposerChip icon={Sparkles} label="Rhea" detail="plans the goal" chevron={false} />}
          />
        </div>
      </div>
    </div>
  );
}
