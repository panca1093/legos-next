import { useEffect, useState } from 'react';
import { ChevronLeft, CircleAlert, CircleCheck, MessagesSquare } from 'lucide-react';
import { Icon } from 'virtual:legos-design-system';
import { PermissionCard } from '../chat/ChatThread';
import { usd, type BudgetTarget } from '../settings/BudgetEditor';
import type { HomeContext } from '../chat/HomeCards';
import { agentTab, sessionTab } from './WorkspaceSidebar';
import { Client, type Page, type Schema } from '../../lib/client';
import { needsText, type Goal } from '../../lib/goals';
import { useLiveData } from './useLiveData';
import { type StudioTab } from './tabs';
import type { ReactNode } from 'react';
const FINISHED_LABELS: Record<string, string> = { 'goal.accepted': 'Accepted', 'goal.pr_opened': 'PR opened', 'goal.branch_ready': 'Branch ready' };

export function useActivityFeed(api: Client, activity: boolean, goals: Goal[]) {
  const [feed, setFeed] = useState<{ items: Schema['ActivityRow'][]; error: boolean }>();
  const [feedTick, setFeedTick] = useState(0);
  useEffect(() => {
    if (!activity) return;
    let alive = true;
    api.request<Page<Schema['ActivityRow']>>('/activity?latest=true&limit=50')
      .then(({ data }) => { if (alive) setFeed({ items: data.items || [], error: false }); })
      .catch(() => { if (alive) setFeed({ items: [], error: true }); });
    return () => { alive = false; };
  }, [activity, api, feedTick, goals]);
  return { feed, retry: () => setFeedTick((value) => value + 1) };
}

type PendingProps = Pick<ReturnType<typeof useLiveData>, 'budgetCards' | 'packetQuestions' | 'answer'> & {
  agents: Schema['Agent'][];
  sessions: Schema['SessionSummary'][];
  needs: Schema['PermissionRequest'][];
  goalNeeds: Goal[];
  pendingHandoffs: Schema['Handoff'][];
  needsTotal: number;
  openGoal: (goal: Goal) => void;
  open: (next: StudioTab | null) => void;
  setFocusPacketId: (id: string | undefined) => void;
  setView: (view: 'agents') => void;
  setBudgetEditor: (target: BudgetTarget) => void;
};

export function PendingWork({ agents, sessions, needs, goalNeeds, budgetCards, packetQuestions, pendingHandoffs, needsTotal, openGoal, open, setFocusPacketId, setView, setBudgetEditor, answer }: PendingProps) {
  return <>
    <div className="inspector-section-heading"><h3>Needs you</h3><span>{needsTotal}</span></div>
    {!needsTotal && <p>Nothing needs you right now.</p>}
    {goalNeeds.map((goal) => <button type="button" className="inspector-approval" key={goal.id} onClick={() => openGoal(goal)}>
      <CircleAlert size={14} aria-hidden />
      <span><strong>{goal.title}</strong><small>{needsText(goal)}</small></span>
    </button>)}
    {packetQuestions.map((pkt) => <button type="button" className="inspector-approval" key={pkt.id} onClick={() => { setFocusPacketId(pkt.packet_id); setView('agents'); }}>
      <CircleAlert size={14} aria-hidden />
      <span><strong>{pkt.packet_type}</strong><small>{pkt.summary}</small></span>
    </button>)}
    {budgetCards.map((card) => <button type="button" className="inspector-approval" key={card.id} onClick={() => setBudgetEditor(card)}>
      <Icon name="alert" size={14} />
      <span><strong>{card.name} budget exhausted</strong>
        <small>{card.unit === 'usd' ? `${usd(card.spent)} / ${usd(card.limit)}` : `${card.spent.toLocaleString()} / ${card.limit.toLocaleString()} tokens`} · Edit budget</small></span>
    </button>)}
    {pendingHandoffs.map((item) => <button type="button" className="inspector-approval" key={item.id} onClick={() => {
      if (item.chat_kind === 'agent') {
        const target = agents.find((a) => a.id === item.chat_external_id);
        if (target) open(agentTab(target));
      } else {
        const target = sessions.find((s) => s.id === item.chat_external_id);
        if (target) open(sessionTab(target));
      }
    }}>
      <CircleAlert size={14} aria-hidden />
      <span><strong>Handoff: {item.title}</strong><small>To {item.agent.name}{item.model_id ? ` · ${item.model_id}` : ''}</small></span>
    </button>)}
    {needs.map((item) => {
      const session = sessions.find((session) => session.id === item.session_id);
      const command = item.tool_call?.title;
      return <details className="inspector-approval" key={item.id}>
        <summary>
          <CircleAlert size={14} aria-hidden />
          <span>
            <strong>{session?.title || 'Permission requested'}</strong>
            {typeof command === 'string' && <small>{command}</small>}
          </span>
        </summary>
        <PermissionCard value={item} agents={agents} onAnswer={answer} />
      </details>;
    })}
  </>;
}

type ActivityProps = ReturnType<typeof useActivityFeed> & {
  width: number | undefined;
  sessions: Schema['SessionSummary'][];
  goals: Goal[];
  spaces: Schema['Space'][];
  openGoal: (goal: Goal) => void;
  openStudio: HomeContext['onStudio'];
  onClose: () => void;
  children: ReactNode;
};

export function ActivityPanel({ width, sessions, goals, spaces, feed, retry, openGoal, openStudio, onClose, children }: ActivityProps) {
  const recent = sessions.filter(item => !item.in_history && item.id)
    .sort((a, b) => (b.updated_at || '').localeCompare(a.updated_at || '')).slice(0, 10);
  const finishedWork = (feed?.items || []).filter((row) => FINISHED_LABELS[row.action || ''])
    .reverse().slice(0, 10);
  return <aside className="workspace-sidebar activity-library" style={{ width }} aria-label="Activity">
    <button type="button" className="tree-row activity-back" onClick={onClose}><ChevronLeft size={15} aria-hidden />Workspace</button>
    {children}
    <div className="inspector-section-heading"><h3>Activity</h3></div>
    {feed?.error && <p role="alert">Activity unavailable. <button type="button" className="account-action" onClick={retry}>Retry</button></p>}
    {finishedWork.map((row) => {
      const goal = goals.find((item) => item.id === row.entity_id);
      return <button key={row.id} type="button" className="inspector-approval" data-tone="done" disabled={!goal} onClick={() => goal && openGoal(goal)}>
        <CircleCheck size={14} aria-hidden /><span><strong>{goal?.title || 'Goal'}</strong>
        <small>{[FINISHED_LABELS[row.action || ''], spaces.find(space => space.id === row.space_id)?.name, new Date(row.at || '').toLocaleString()].filter(Boolean).join(' · ')}</small></span>
      </button>;
    })}
    {feed && !feed.error && !finishedWork.length && <p>No completed work yet.</p>}
    <div className="inspector-section-heading"><h3>Recent sessions</h3></div>
    {recent.map(item => <button key={item.id} type="button" className="inspector-approval" onClick={() => openStudio({ sessionId: item.id })}>
      <MessagesSquare size={14}/><span><strong>{item.title}</strong>
      <small>{spaces.find(space => space.id === item.space_id)?.name} · {item.busy ? 'Working' : item.snippet || 'New session'}</small></span>
    </button>)}
    {!recent.length && <p>No recent sessions.</p>}
  </aside>;
}
