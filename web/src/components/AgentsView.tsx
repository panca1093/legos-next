import { useEffect, useMemo, useState } from 'react';
import {
  ArrowRight,
  CheckCircle2,
  Loader2,
  MessageSquare,
  Pencil,
  Plus,
  Send,
  ShieldAlert,
  Trash2,
  UserCheck,
  X,
} from 'lucide-react';
import { Client, errorText, type Page, type Schema } from '../lib/client';
import type { Goal } from '../lib/goals';

type Agent = Schema['Agent'];
type Engine = Schema['Engine'];
type Space = Schema['Space'];
type Packet = Schema['Packet'];
type PacketType = NonNullable<Packet['type']>;
type Skill = Schema['SkillVersion'];

type AgentStats = {
  agent_id: string;
  issues_7d: number;
  success_rate: number | null;
  ttft_p50_ms: number | null;
  ttft_p95_ms: number | null;
  elapsed_p95_ms: number | null;
  approval_waits: number;
};

interface AgentsViewProps {
  api: Client;
  agents: Agent[];
  engines: Engine[];
  spaces: Space[];
  goals: Goal[];
  packets: Packet[];
  onMessageAgent: (agent: Agent) => void;
  onReload: () => Promise<void>;
  onPacketsChanged: () => Promise<void>;
}

const PACKET_TYPES: { id: PacketType; label: string }[] = [
  { id: 'DELEGATE', label: 'Delegate task' },
  { id: 'REVIEW_REQUEST', label: 'Request review' },
  { id: 'CHANGE_REQUEST', label: 'Request changes' },
  { id: 'ESCALATE_APPROVAL', label: 'Escalate to human' },
  { id: 'MEMORY_SYNC', label: 'Sync space memory' },
];

const AVATAR_TONES = [
  'bg-[var(--accent)] text-[var(--on-accent)]',
  'bg-[var(--deep)] text-[var(--on-deep)]',
  'bg-[var(--primary)] text-[var(--on-primary)]',
  'bg-[var(--accent-soft)] text-[var(--accent)]',
];

type DraftAgent = {
  id?: string;
  name: string;
  role: string;
  title: string;
  reports_to: string;
  soul: string;
  engine_id: string;
  space_ids: string[];
  skills: string[];
  budget_monthly_usd: string;
  can_lead: boolean;
  can_delegate: boolean;
  can_receive: boolean;
};

function usdAmount(value: number | string | null | undefined): number {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string') {
    const parsed = Number.parseFloat(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  return 0;
}

function shortTime(iso?: string): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

function shortTokens(tokens?: number | null): string {
  if (!tokens) return '';
  return tokens >= 1000 ? `${Math.round(tokens / 1000)}k tokens` : `${tokens} tokens`;
}

function formatMs(ms: number | null | undefined): string {
  if (ms == null) return '—';
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${Math.round(ms)}ms`;
}

export function AgentsView({
  api,
  agents,
  engines,
  spaces,
  goals,
  packets,
  onMessageAgent,
  onReload,
  onPacketsChanged,
}: AgentsViewProps) {
  const [subView, setSubView] = useState<'org' | 'roster'>('org');
  const [selectedNodeId, setSelectedNodeId] = useState<string>('all');
  const [editing, setEditing] = useState<{ draft: DraftAgent; isNew: boolean } | null>(null);
  const [drawerError, setDrawerError] = useState('');
  const [saving, setSaving] = useState(false);

  const [skills, setSkills] = useState<Skill[]>([]);
  const [statsById, setStatsById] = useState<Record<string, AgentStats>>({});

  // A2A Dispatcher form state
  const [toId, setToId] = useState<string>('');
  const [packetType, setPacketType] = useState<PacketType>('DELEGATE');
  const [goalId, setGoalId] = useState<string>('');
  const [summary, setSummary] = useState('');
  const [dispatchError, setDispatchError] = useState('');
  const [dispatching, setDispatching] = useState(false);

  // Inline escalation answer state
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [completingId, setCompletingId] = useState<string | null>(null);

  useEffect(() => {
    if (!toId && agents[0]?.id) setToId(agents[0].id);
  }, [agents, toId]);

  useEffect(() => {
    if (!goalId && goals[0]?.id) {
      const running = goals.find((g) => g.status === 'running' || g.status === 'review');
      setGoalId(running?.id || goals[0].id);
    }
  }, [goals, goalId]);

  useEffect(() => {
    let alive = true;
    api
      .request<Page<Skill>>('/skills')
      .then(({ data }) => {
        if (alive) setSkills(data.items || []);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api]);

  useEffect(() => {
    let alive = true;
    if (subView !== 'roster') return;
    Promise.all(
      agents
        .filter((a) => a.id)
        .map(async (a) => {
          try {
            const { data } = await api.request<AgentStats>(`/agents/${a.id}/stats`);
            return [a.id!, data] as const;
          } catch {
            return null;
          }
        })
    ).then((entries) => {
      if (!alive) return;
      const next: Record<string, AgentStats> = {};
      for (const entry of entries) {
        if (entry) next[entry[0]] = entry[1];
      }
      setStatsById(next);
    });
    return () => {
      alive = false;
    };
  }, [api, agents, subView]);

  const agentById = (id?: string | null) => agents.find((a) => a.id === id);
  const engineById = (id?: string | null) => engines.find((e) => e.id === id);
  const goalById = (id?: string | null) => goals.find((g) => g.id === id);

  const entityLabel = (party?: Schema['PacketParty'] | string) => {
    if (!party) return 'Unknown';
    if (typeof party === 'string') {
      if (party === 'human') return 'You (Board)';
      return agentById(party)?.name || party;
    }
    if (party.kind === 'human') return 'You (Board)';
    return agentById(party.agent_id)?.name || party.agent_id || 'Agent';
  };

  const avatarTone = (agent: Agent) => {
    const idx = Math.max(
      0,
      agents.findIndex((a) => a.id === agent.id)
    );
    return AVATAR_TONES[idx % AVATAR_TONES.length];
  };

  const getRuntimeStatus = (ag: Agent) => {
    if (ag.status === 'working') {
      return {
        label: 'Working',
        doing: ag.doing || 'Processing turn',
        tone: 'text-[var(--accent)]',
        spin: true,
      };
    }
    if (ag.status === 'waiting') {
      return {
        label: 'Needs approval',
        doing: ag.doing || 'Waiting for approval',
        tone: 'text-[var(--warn)]',
        spin: false,
      };
    }
    if (ag.ready === false) {
      return {
        label: 'Unverified',
        doing: 'Test engine in Settings',
        tone: 'text-[var(--ink-muted)]',
        spin: false,
      };
    }
    return {
      label: 'Idle',
      doing: 'Awaiting delegation',
      tone: 'text-[var(--ink-muted)]',
      spin: false,
    };
  };

  // Build org tree rooted at 'human' (plus any orphans whose manager isn't in the list).
  const topTierAgents = useMemo(() => {
    const ids = new Set(agents.map((a) => a.id));
    return agents.filter(
      (a) => !a.reports_to || a.reports_to === 'human' || !ids.has(a.reports_to)
    );
  }, [agents]);

  const directReportsOf = (managerId: string) =>
    agents.filter((a) => a.reports_to === managerId);

  const focusedPackets = useMemo(() => {
    if (!selectedNodeId || selectedNodeId === 'all') return packets;
    return packets.filter((p) => {
      const fromKey = p.from?.kind === 'human' ? 'human' : p.from?.agent_id;
      const toKey = p.to?.kind === 'human' ? 'human' : p.to?.agent_id;
      return fromKey === selectedNodeId || toKey === selectedNodeId;
    });
  }, [packets, selectedNodeId]);

  const workingCount = agents.filter((a) => a.status === 'working').length;
  const awaitingHumanCount = packets.filter(
    (p) => p.to?.kind === 'human' && p.status === 'awaiting'
  ).length;

  const openNewDrawer = () => {
    setDrawerError('');
    const defaultEngine =
      engines.find((e) => e.status === 'ready')?.id || engines[0]?.id || 'eng_codex';
    const defaultSpaces = spaces[0]?.id ? [spaces[0].id] : [];
    const defaultManager = topTierAgents[0]?.id || 'human';
    setEditing({
      isNew: true,
      draft: {
        name: '',
        role: 'builder',
        title: 'Engineer',
        reports_to: defaultManager,
        soul: 'Ask what done looks like. Propose the smallest useful plan and concrete checks.',
        engine_id: defaultEngine,
        space_ids: defaultSpaces,
        skills: [],
        budget_monthly_usd: '100',
        can_lead: false,
        can_delegate: false,
        can_receive: true,
      },
    });
  };

  const openEditDrawer = (ag: Agent) => {
    setDrawerError('');
    setEditing({
      isNew: false,
      draft: {
        id: ag.id,
        name: ag.name || '',
        role: ag.role || 'builder',
        title: ag.title || '',
        reports_to: ag.reports_to || 'human',
        soul: ag.soul || '',
        engine_id: ag.engine_id || engines[0]?.id || 'eng_codex',
        space_ids: [...(ag.space_ids || [])],
        skills: [...(ag.skills || [])],
        budget_monthly_usd:
          ag.budget_monthly_usd != null ? String(ag.budget_monthly_usd) : '',
        can_lead: Boolean(ag.can_lead),
        can_delegate: Boolean(ag.can_delegate),
        can_receive: ag.can_receive !== false,
      },
    });
  };

  const handleSaveAgent = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editing) return;
    const { draft, isNew } = editing;
    if (!draft.name.trim()) return;
    setSaving(true);
    setDrawerError('');
    try {
      const budget = draft.budget_monthly_usd.trim()
        ? Number.parseFloat(draft.budget_monthly_usd)
        : null;
      const payload = {
        name: draft.name.trim(),
        role: draft.role.trim() || 'builder',
        title: draft.title.trim(),
        reports_to: draft.reports_to || 'human',
        soul: draft.soul.trim(),
        engine_id: draft.engine_id,
        space_ids: draft.space_ids,
        skills: draft.skills,
        budget_monthly_usd: Number.isFinite(budget as number) ? budget : null,
        can_lead: draft.can_lead,
        can_delegate: draft.can_delegate,
        can_receive: draft.can_receive,
      };
      if (isNew) {
        await api.request<Agent>('/agents', 'POST', payload);
      } else if (draft.id) {
        const { etag } = await api.request<Agent>(`/agents/${draft.id}`);
        await api.request<Agent>(
          `/agents/${draft.id}`,
          'PATCH',
          payload,
          etag ? { 'if-match': etag } : undefined
        );
      }
      await onReload();
      setEditing(null);
    } catch (err) {
      setDrawerError(errorText(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteAgent = async () => {
    if (!editing?.draft.id) return;
    setSaving(true);
    setDrawerError('');
    try {
      await api.request(`/agents/${editing.draft.id}`, 'DELETE');
      await onReload();
      setEditing(null);
    } catch (err) {
      setDrawerError(errorText(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDispatch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!summary.trim() || !toId || !goalId) return;
    setDispatching(true);
    setDispatchError('');
    try {
      await api.request<Packet>('/packets', 'POST', {
        type: packetType,
        to_agent_id: toId,
        goal_id: goalId,
        summary: summary.trim(),
        token_budget: 15000,
      });
      setSummary('');
      await onPacketsChanged();
    } catch (err) {
      setDispatchError(errorText(err));
    } finally {
      setDispatching(false);
    }
  };

  const handleCompletePacket = async (packetId: string) => {
    setCompletingId(packetId);
    setDispatchError('');
    try {
      const answer = (answers[packetId] || '').trim();
      await api.request<Packet>(
        `/packets/${packetId}/complete`,
        'POST',
        answer ? { answer } : {}
      );
      setAnswers((prev) => {
        const next = { ...prev };
        delete next[packetId];
        return next;
      });
      await onPacketsChanged();
    } catch (err) {
      setDispatchError(errorText(err));
    } finally {
      setCompletingId(null);
    }
  };

  const renderAgentSubtree = (agent: Agent, depth: number) => {
    const id = agent.id || '';
    const st = getRuntimeStatus(agent);
    const eng = engineById(agent.engine_id);
    const reports = directReportsOf(id);
    const cap = usdAmount(agent.budget_monthly_usd);
    const spent = usdAmount(agent.spend?.month?.cost);
    const spendPct = cap > 0 ? Math.min(100, Math.round((spent / cap) * 100)) : 0;
    const isSelected = selectedNodeId === id;
    const isTop = depth === 0;

    return (
      <div key={id} className="flex w-full flex-col items-center">
        <div
          onClick={() => setSelectedNodeId(isSelected ? 'all' : id)}
          role="button"
          tabIndex={0}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              setSelectedNodeId(isSelected ? 'all' : id);
            }
          }}
          className={`w-full cursor-pointer transition-colors ${
            isTop ? 'max-w-md rounded-2xl p-4' : 'rounded-xl p-3.5'
          } border ${
            isSelected
              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
              : isTop
                ? 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'
                : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)] hover:border-[var(--border-strong)]'
          }`}
        >
          <div className="flex items-start justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <span
                className={`font-display flex shrink-0 items-center justify-center font-semibold ${avatarTone(agent)} ${
                  isTop ? 'h-10 w-10 rounded-xl text-sm' : 'h-8 w-8 rounded-lg text-xs'
                }`}
              >
                {(agent.name || '?')[0]?.toUpperCase()}
              </span>
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span className="font-display truncate text-sm font-semibold text-[var(--ink)]">
                    {agent.name}
                  </span>
                  {isTop && agent.title ? (
                    <span className="truncate text-xs text-[var(--ink-muted)]">
                      {agent.title}
                    </span>
                  ) : null}
                </div>
                <div className="truncate text-xs text-[var(--ink-muted)]">
                  {!isTop && agent.title ? `${agent.title} · ` : ''}
                  {eng?.name || agent.engine_id || 'Engine'}
                </div>
              </div>
            </div>
            <span className={`flex shrink-0 items-center gap-1 text-xs font-medium ${st.tone}`}>
              {st.spin ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
              {st.label}
            </span>
          </div>

          <div className="mt-3 flex items-center justify-between text-xs text-[var(--ink-secondary)]">
            <span>Monthly cap</span>
            <span className="font-mono tabular-nums">
              {cap > 0 ? `$${spent.toFixed(0)} / $${cap}` : `$${spent.toFixed(2)} · No cap`}
            </span>
          </div>
          <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-[var(--surface-hover)]">
            <div
              className="h-full rounded-full bg-[var(--accent)]"
              style={{ width: `${spendPct}%` }}
            />
          </div>

          <div className="mt-2.5 flex items-center justify-between border-t border-[var(--border-subtle)] pt-2">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onMessageAgent(agent);
              }}
              className="text-xs font-medium text-[var(--accent)] hover:underline"
            >
              Message
            </button>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                openEditDrawer(agent);
              }}
              className="text-xs text-[var(--ink-muted)] hover:text-[var(--ink)]"
            >
              Edit
            </button>
          </div>
        </div>

        {reports.length > 0 ? (
          <>
            <div className="h-6 w-px bg-[var(--border-strong)]" />
            <div className="relative w-full">
              {reports.length > 1 ? (
                <div className="mx-auto mb-5 hidden h-px w-4/5 bg-[var(--border-strong)] sm:block" />
              ) : null}
              <div
                className={`grid grid-cols-1 gap-3.5 ${
                  reports.length === 1
                    ? 'mx-auto max-w-sm'
                    : reports.length === 2
                      ? 'sm:grid-cols-2'
                      : 'sm:grid-cols-3'
                }`}
              >
                {reports.map((rep) => renderAgentSubtree(rep, depth + 1))}
              </div>
            </div>
          </>
        ) : null}
      </div>
    );
  };

  return (
    <main className="relative flex-1 overflow-y-auto bg-[var(--canvas)] px-6 py-6">
      <div className="mx-auto max-w-7xl space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4 border-b border-[var(--border-subtle)] pb-5">
          <div>
            <h1 className="font-display text-2xl font-semibold tracking-tight text-[var(--ink)]">
              Org chart &amp; structured A2A
            </h1>
            <p className="mt-1 text-sm text-[var(--ink-secondary)]">
              Explicit reporting hierarchy, hard budget caps, and typed agent-to-agent handoffs—no chaotic group chats.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <div
              role="tablist"
              aria-label="Agents view mode"
              className="flex items-center rounded-xl border border-[var(--border-subtle)] bg-[var(--surface)] p-1"
            >
              <button
                type="button"
                role="tab"
                aria-selected={subView === 'org'}
                onClick={() => setSubView('org')}
                className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition-colors whitespace-nowrap ${
                  subView === 'org'
                    ? 'bg-[var(--primary)] text-[var(--on-primary)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Org chart &amp; A2A
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={subView === 'roster'}
                onClick={() => setSubView('roster')}
                className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition-colors whitespace-nowrap ${
                  subView === 'roster'
                    ? 'bg-[var(--primary)] text-[var(--on-primary)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Agent roster ({agents.length})
              </button>
            </div>

            <button
              type="button"
              onClick={openNewDrawer}
              className="flex items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-medium text-[var(--on-accent)] transition-opacity hover:opacity-90 whitespace-nowrap"
            >
              <Plus className="h-3.5 w-3.5" />
              Hire agent
            </button>
          </div>
        </div>

        {/* SUBVIEW 1: ORG CHART & A2A PROTOCOL */}
        {subView === 'org' ? (
          <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
            {/* Org Tree Canvas (7 cols) */}
            <section className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--surface)] p-6 xl:col-span-7">
              <div className="mb-6 flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 className="font-display text-sm font-semibold text-[var(--ink)]">
                    Reporting hierarchy
                  </h2>
                  <p className="text-xs text-[var(--ink-muted)]">
                    Click any node to filter its A2A envelopes, budget cap, and delegation paths.
                  </p>
                </div>
                <span className="text-xs text-[var(--ink-muted)] tabular-nums">
                  {workingCount} working · {awaitingHumanCount} awaiting board
                </span>
              </div>

              <div className="flex flex-col items-center">
                {/* Tier 0: Human Board */}
                <button
                  type="button"
                  onClick={() =>
                    setSelectedNodeId(selectedNodeId === 'human' ? 'all' : 'human')
                  }
                  className={`w-full max-w-sm rounded-2xl border p-4 text-left transition-colors ${
                    selectedNodeId === 'human'
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                      : 'border-[var(--border-strong)] bg-[var(--surface-subtle)] hover:border-[var(--accent)]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                      <span className="font-display flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[var(--primary)] text-xs font-semibold text-[var(--on-primary)]">
                        YOU
                      </span>
                      <div>
                        <div className="font-display text-sm font-semibold text-[var(--ink)]">
                          Human Board
                        </div>
                        <div className="text-xs text-[var(--ink-muted)]">
                          Board &amp; Human Override · Hard-stop owner
                        </div>
                      </div>
                    </div>
                    <UserCheck className="h-4 w-4 shrink-0 text-[var(--accent)]" />
                  </div>
                </button>

                {topTierAgents.length > 0 ? (
                  <>
                    <div className="h-7 w-px bg-[var(--border-strong)]" />
                    <div className="flex w-full flex-col items-center gap-6">
                      {topTierAgents.map((lead) => renderAgentSubtree(lead, 0))}
                    </div>
                  </>
                ) : (
                  <p className="mt-6 text-xs text-[var(--ink-muted)]">
                    No agents hired yet. Click Hire agent to build your reporting hierarchy.
                  </p>
                )}
              </div>

              <div className="mt-6 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-subtle)] pt-4 text-xs text-[var(--ink-muted)]">
                <div className="flex items-center gap-2">
                  <ShieldAlert className="h-4 w-4 shrink-0 text-[var(--accent)]" />
                  <span>
                    Delegation flows top-down. Escalations walk one hop at a time along reports_to until resolved or answered by you.
                  </span>
                </div>
              </div>
            </section>

            {/* Right Column: Structured A2A Protocol Bus & Dispatcher (5 cols) */}
            <section className="flex flex-col justify-between rounded-2xl border border-[var(--border-subtle)] bg-[var(--surface)] p-5 xl:col-span-5">
              <div className="space-y-4">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <h2 className="font-display text-sm font-semibold text-[var(--ink)]">
                      Structured A2A Bus
                    </h2>
                    <p className="text-xs text-[var(--ink-muted)]">
                      {selectedNodeId === 'all'
                        ? `Showing all typed inter-agent handoffs (${focusedPackets.length})`
                        : `Filtered by ${entityLabel(selectedNodeId)} (${focusedPackets.length})`}
                    </p>
                  </div>
                  {selectedNodeId !== 'all' ? (
                    <button
                      type="button"
                      onClick={() => setSelectedNodeId('all')}
                      className="text-xs font-medium text-[var(--accent)] hover:underline"
                    >
                      Show all
                    </button>
                  ) : null}
                </div>

                {/* Live A2A Envelopes */}
                <div className="max-h-96 space-y-2.5 overflow-y-auto pr-1">
                  {focusedPackets.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-[var(--border-subtle)] p-6 text-center text-xs text-[var(--ink-muted)]">
                      No A2A packets recorded yet.
                    </div>
                  ) : (
                    focusedPackets.map((pkt) => {
                      const pktId = pkt.id || '';
                      const goal = goalById(pkt.goal_id);
                      const needsHuman =
                        pkt.to?.kind === 'human' && pkt.status === 'awaiting';
                      return (
                        <div
                          key={pktId}
                          className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3.5 space-y-2"
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                            <div className="flex items-center gap-1.5 font-mono">
                              <span className="font-semibold text-[var(--ink)]">
                                {pktId.slice(0, 12)}
                              </span>
                              <span aria-hidden="true">·</span>
                              <span
                                className={
                                  pkt.type === 'ESCALATE_APPROVAL'
                                    ? 'font-semibold text-[var(--warn)]'
                                    : 'font-semibold text-[var(--accent)]'
                                }
                              >
                                {pkt.type}
                              </span>
                            </div>
                            <span className="font-mono text-[var(--ink-muted)] tabular-nums">
                              {shortTime(pkt.created_at)}
                              {pkt.token_budget ? ` · ${shortTokens(pkt.token_budget)}` : ''}
                            </span>
                          </div>

                          <div className="flex items-center gap-1.5 text-xs font-medium text-[var(--ink)]">
                            <span>{entityLabel(pkt.from)}</span>
                            <ArrowRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                            <span>{entityLabel(pkt.to)}</span>
                            <span className="ml-auto truncate text-xs font-normal text-[var(--ink-muted)]">
                              {goal?.title || pkt.goal_id}
                            </span>
                          </div>

                          <p className="text-xs leading-5 text-[var(--ink-secondary)]">
                            {pkt.summary}
                          </p>

                          {pkt.answer ? (
                            <p className="rounded-lg bg-[var(--ok-tint)] px-2.5 py-1.5 text-xs text-[var(--ok)]">
                              Answer: {pkt.answer}
                            </p>
                          ) : null}

                          <div className="flex items-center justify-between text-xs">
                            <span
                              className={`font-medium ${
                                pkt.status === 'completed'
                                  ? 'text-[var(--ok)]'
                                  : pkt.status === 'awaiting'
                                    ? 'text-[var(--warn)]'
                                    : 'text-[var(--accent)]'
                              }`}
                            >
                              {pkt.status === 'awaiting'
                                ? pkt.to?.kind === 'human'
                                  ? 'Awaiting human approval'
                                  : 'Awaiting recipient'
                                : pkt.status === 'completed'
                                  ? 'Completed & audited'
                                  : 'Delivered to inbox'}
                            </span>
                            <span className="font-mono text-[var(--ink-muted)]">
                              {pkt.status}
                            </span>
                          </div>

                          {needsHuman ? (
                            <div className="flex gap-2 pt-1">
                              <input
                                type="text"
                                aria-label={`Answer for ${pktId}`}
                                value={answers[pktId] || ''}
                                onChange={(e) =>
                                  setAnswers((prev) => ({
                                    ...prev,
                                    [pktId]: e.target.value,
                                  }))
                                }
                                placeholder="Approve with guidance…"
                                className="min-w-0 flex-1 rounded-lg border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none"
                              />
                              <button
                                type="button"
                                disabled={completingId === pktId}
                                onClick={() => void handleCompletePacket(pktId)}
                                className="flex items-center gap-1 rounded-lg bg-[var(--accent)] px-3 py-1.5 text-xs font-medium text-[var(--on-accent)] whitespace-nowrap"
                              >
                                <CheckCircle2 className="h-3.5 w-3.5" />
                                Complete
                              </button>
                            </div>
                          ) : null}
                        </div>
                      );
                    })
                  )}
                </div>
              </div>

              {/* Interactive A2A Dispatcher */}
              <form
                onSubmit={(e) => void handleDispatch(e)}
                className="mt-5 space-y-3 border-t border-[var(--border-subtle)] pt-4"
              >
                <div className="text-xs font-semibold text-[var(--ink)]">
                  Dispatch structured A2A handoff
                </div>

                {dispatchError ? (
                  <p role="alert" className="rounded-lg bg-[var(--danger-tint)] px-3 py-2 text-xs text-[var(--danger)]">
                    {dispatchError}
                  </p>
                ) : null}

                <div className="grid grid-cols-2 gap-2">
                  <select
                    aria-label="To agent"
                    value={toId}
                    onChange={(e) => setToId(e.target.value)}
                    className="rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-1.5 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    {agents.map((a) => (
                      <option key={a.id} value={a.id}>
                        To: {a.name}
                      </option>
                    ))}
                  </select>

                  <select
                    aria-label="Packet type"
                    value={packetType}
                    onChange={(e) => setPacketType(e.target.value as PacketType)}
                    className="rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-1.5 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    {PACKET_TYPES.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.label}
                      </option>
                    ))}
                  </select>
                </div>

                <select
                  aria-label="Goal reference"
                  value={goalId}
                  onChange={(e) => setGoalId(e.target.value)}
                  className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-1.5 font-mono text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                >
                  {goals.length === 0 ? (
                    <option value="">No goals available</option>
                  ) : (
                    goals.map((g) => (
                      <option key={g.id} value={g.id}>
                        {g.title} ({g.status})
                      </option>
                    ))
                  )}
                </select>

                <div className="flex gap-2">
                  <input
                    type="text"
                    value={summary}
                    onChange={(e) => setSummary(e.target.value)}
                    placeholder="Payload: e.g. Audit idempotency key validation"
                    className="min-w-0 flex-1 rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-xs text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none"
                  />
                  <button
                    type="submit"
                    disabled={dispatching || !summary.trim() || !toId || !goalId}
                    className="flex items-center gap-1.5 rounded-lg bg-[var(--primary)] px-3.5 py-2 text-xs font-medium text-[var(--on-primary)] transition-opacity hover:opacity-90 disabled:opacity-40 whitespace-nowrap"
                  >
                    <Send className="h-3.5 w-3.5" />
                    Send
                  </button>
                </div>
              </form>
            </section>
          </div>
        ) : (
          /* SUBVIEW 2: FULL AGENT ROSTER */
          <div className="grid grid-cols-1 gap-5 md:grid-cols-2 xl:grid-cols-3">
            {agents.map((ag) => {
              const id = ag.id || '';
              const st = getRuntimeStatus(ag);
              const eng = engineById(ag.engine_id);
              const cap = usdAmount(ag.budget_monthly_usd);
              const spent = usdAmount(ag.spend?.month?.cost);
              const spendPct = cap > 0 ? Math.min(100, Math.round((spent / cap) * 100)) : 0;
              const stats = statsById[id];

              return (
                <section
                  key={id}
                  className="flex flex-col justify-between rounded-2xl border border-[var(--border-subtle)] bg-[var(--surface)] p-5"
                >
                  <div className="space-y-4">
                    <div className="flex items-start justify-between gap-3">
                      <div className="flex items-center gap-3 min-w-0">
                        <span
                          className={`font-display flex h-11 w-11 shrink-0 items-center justify-center rounded-xl text-base font-semibold ${avatarTone(ag)}`}
                        >
                          {(ag.name || '?')[0]?.toUpperCase()}
                        </span>
                        <div className="min-w-0">
                          <h2 className="font-display truncate text-base font-semibold text-[var(--ink)]">
                            {ag.name}
                          </h2>
                          <div className="truncate text-xs text-[var(--ink-muted)]">
                            {ag.title || ag.role} · Reports to {entityLabel(ag.reports_to || 'human')}
                          </div>
                        </div>
                      </div>

                      <span
                        className={`flex items-center gap-1.5 text-xs font-medium whitespace-nowrap ${st.tone}`}
                      >
                        {st.spin ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : null}
                        {st.label}
                      </span>
                    </div>

                    {ag.soul ? (
                      <p className="text-xs italic leading-5 text-[var(--ink-secondary)]">
                        “{ag.soul}”
                      </p>
                    ) : null}

                    <div className="space-y-1.5 border-y border-[var(--border-subtle)] py-3 text-xs">
                      <div className="flex items-center justify-between">
                        <span className="text-[var(--ink-muted)]">Monthly spend cap</span>
                        <span className="font-mono text-[var(--ink)] tabular-nums">
                          {cap > 0 ? `$${spent.toFixed(2)} / $${cap}` : `$${spent.toFixed(2)} · No cap`}
                        </span>
                      </div>
                      <div className="h-1.5 overflow-hidden rounded-full bg-[var(--surface-subtle)]">
                        <div
                          className="h-full rounded-full bg-[var(--accent)]"
                          style={{ width: `${spendPct}%` }}
                        />
                      </div>
                    </div>

                    <div className="grid grid-cols-3 gap-2">
                      <div>
                        <div className="text-xs text-[var(--ink-muted)]">Issues 7d</div>
                        <div className="font-mono text-sm font-semibold text-[var(--ink)] tabular-nums">
                          {stats ? stats.issues_7d : '—'}
                        </div>
                      </div>
                      <div>
                        <div className="text-xs text-[var(--ink-muted)]">Success</div>
                        <div className="font-mono text-sm font-semibold text-[var(--ink)] tabular-nums">
                          {stats?.success_rate != null
                            ? `${Math.round(stats.success_rate * 100)}%`
                            : '—'}
                        </div>
                      </div>
                      <div>
                        <div className="text-xs text-[var(--ink-muted)]">First token</div>
                        <div className="font-mono text-sm font-semibold text-[var(--ink)] tabular-nums">
                          {formatMs(stats?.ttft_p50_ms)}
                        </div>
                      </div>
                    </div>

                    <div className="space-y-1 text-xs text-[var(--ink-muted)]">
                      <div>
                        Skills:{' '}
                        <span className="text-[var(--ink-secondary)]">
                          {ag.skills?.length ? ag.skills.join(' · ') : 'None'}
                        </span>
                      </div>
                      <div>
                        Engine:{' '}
                        <strong className="font-medium text-[var(--ink)]">
                          {eng?.name || ag.engine_id}
                        </strong>
                        {eng?.command ? (
                          <span className="ml-1 font-mono text-xs">({eng.command})</span>
                        ) : null}
                      </div>
                    </div>
                  </div>

                  <div className="mt-5 flex items-center gap-2 border-t border-[var(--border-subtle)] pt-3.5">
                    <button
                      type="button"
                      onClick={() => onMessageAgent(ag)}
                      className="flex items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 text-xs font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)] whitespace-nowrap"
                    >
                      <MessageSquare className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      Message {ag.name}
                    </button>
                    <button
                      type="button"
                      onClick={() => openEditDrawer(ag)}
                      className="flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] whitespace-nowrap"
                    >
                      <Pencil className="h-3.5 w-3.5" />
                      Edit
                    </button>
                  </div>
                </section>
              );
            })}

            <button
              type="button"
              onClick={openNewDrawer}
              className="flex min-h-64 flex-col items-center justify-center gap-2 rounded-2xl border border-dashed border-[var(--border-strong)] p-6 text-center transition-colors hover:border-[var(--accent)] hover:bg-[var(--surface)]"
            >
              <Plus className="h-6 w-6 text-[var(--ink-muted)]" />
              <span className="font-display text-sm font-semibold text-[var(--ink)]">
                Hire new agent
              </span>
              <span className="max-w-xs text-xs leading-5 text-[var(--ink-muted)]">
                Assign reporting line, budget hard-stop, skills, and engine runtime.
              </span>
            </button>
          </div>
        )}
      </div>

      {/* Slide-over Hire / Edit Agent Drawer */}
      {editing ? (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={editing.isNew ? 'Hire agent' : `Edit ${editing.draft.name}`}
          className="fixed inset-0 z-50 flex justify-end bg-[var(--scrim)]"
          onClick={() => setEditing(null)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => void handleSaveAgent(e)}
            className="flex h-full w-full max-w-md flex-col border-l border-[var(--border-strong)] bg-[var(--surface)] shadow-2xl"
          >
            <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
              <h2 className="font-display text-base font-semibold text-[var(--ink)]">
                {editing.isNew ? 'Hire agent into org chart' : `Edit ${editing.draft.name}`}
              </h2>
              <button
                type="button"
                onClick={() => setEditing(null)}
                aria-label="Close drawer"
                className="rounded-md p-1 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="flex-1 space-y-4 overflow-y-auto p-5">
              {drawerError ? (
                <p role="alert" className="rounded-lg bg-[var(--danger-tint)] px-3 py-2 text-xs text-[var(--danger)]">
                  {drawerError}
                </p>
              ) : null}

              <div className="grid grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--ink-muted)]">Name</span>
                  <input
                    type="text"
                    required
                    value={editing.draft.name}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, name: e.target.value },
                      })
                    }
                    className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--ink-muted)]">Title</span>
                  <input
                    type="text"
                    value={editing.draft.title}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, title: e.target.value },
                      })
                    }
                    className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--ink-muted)]">
                    Reports to
                  </span>
                  <select
                    value={editing.draft.reports_to}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, reports_to: e.target.value },
                      })
                    }
                    className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    <option value="human">You (Board)</option>
                    {agents
                      .filter((a) => a.id !== editing.draft.id)
                      .map((a) => (
                        <option key={a.id} value={a.id}>
                          {a.name} {a.title ? `(${a.title})` : ''}
                        </option>
                      ))}
                  </select>
                </label>

                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--ink-muted)]">
                    Monthly cap (USD)
                  </span>
                  <input
                    type="number"
                    min={0}
                    step={10}
                    placeholder="No limit"
                    value={editing.draft.budget_monthly_usd}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, budget_monthly_usd: e.target.value },
                      })
                    }
                    className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-sm text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <div className="flex flex-wrap gap-4 text-xs text-[var(--ink-secondary)]">
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.draft.can_lead}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, can_lead: e.target.checked },
                      })
                    }
                  />
                  Can lead
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.draft.can_delegate}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, can_delegate: e.target.checked },
                      })
                    }
                  />
                  Can delegate
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.draft.can_receive}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, can_receive: e.target.checked },
                      })
                    }
                  />
                  Can receive A2A
                </label>
              </div>

              <label className="block space-y-1">
                <span className="text-xs font-medium text-[var(--ink-muted)]">
                  Working principle (soul)
                </span>
                <textarea
                  rows={2}
                  value={editing.draft.soul}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      draft: { ...editing.draft, soul: e.target.value },
                    })
                  }
                  className="w-full resize-none rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                />
              </label>

              <div className="space-y-2">
                <div className="text-xs font-medium text-[var(--ink-muted)]">
                  Engine runtime
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {engines.map((eng) => {
                    const eid = eng.id || '';
                    const active = editing.draft.engine_id === eid;
                    return (
                      <button
                        key={eid}
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            draft: { ...editing.draft, engine_id: eid },
                          })
                        }
                        className={`flex flex-col rounded-lg border p-2.5 text-left transition-colors ${
                          active
                            ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                            : 'border-[var(--border-subtle)] hover:border-[var(--border-strong)]'
                        }`}
                      >
                        <span className="text-xs font-semibold text-[var(--ink)]">
                          {eng.name}
                        </span>
                        <span className="truncate font-mono text-xs text-[var(--ink-muted)]">
                          {eng.status}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {spaces.length > 0 ? (
                <div className="space-y-2">
                  <div className="text-xs font-medium text-[var(--ink-muted)]">Spaces</div>
                  <div className="flex flex-wrap gap-1.5">
                    {spaces.map((sp) => {
                      const sid = sp.id || '';
                      const active = editing.draft.space_ids.includes(sid);
                      return (
                        <button
                          key={sid}
                          type="button"
                          onClick={() => {
                            const next = active
                              ? editing.draft.space_ids.filter((s) => s !== sid)
                              : [...editing.draft.space_ids, sid];
                            setEditing({
                              ...editing,
                              draft: { ...editing.draft, space_ids: next },
                            });
                          }}
                          className={`rounded-lg border px-2.5 py-1 text-xs transition-colors ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          {sp.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : null}

              {skills.length > 0 ? (
                <div className="space-y-2">
                  <div className="text-xs font-medium text-[var(--ink-muted)]">Skills</div>
                  <div className="flex flex-wrap gap-1.5">
                    {skills.map((sk) => {
                      const slug = sk.slug || '';
                      const active = editing.draft.skills.includes(slug);
                      return (
                        <button
                          key={slug}
                          type="button"
                          onClick={() => {
                            const next = active
                              ? editing.draft.skills.filter((s) => s !== slug)
                              : [...editing.draft.skills, slug];
                            setEditing({
                              ...editing,
                              draft: { ...editing.draft, skills: next },
                            });
                          }}
                          className={`rounded-lg border px-2.5 py-1 text-xs transition-colors ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          {sk.name || slug}
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : null}
            </div>

            <div className="flex items-center justify-between gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
              {!editing.isNew ? (
                <button
                  type="button"
                  disabled={saving}
                  onClick={() => void handleDeleteAgent()}
                  className="flex items-center gap-1 rounded-lg px-2.5 py-2 text-xs font-medium text-[var(--danger)] hover:bg-[var(--danger-tint)]"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  Remove
                </button>
              ) : (
                <span />
              )}
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setEditing(null)}
                  className="rounded-lg px-3.5 py-2 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={saving}
                  className="rounded-lg bg-[var(--accent)] px-4 py-2 text-xs font-medium text-[var(--on-accent)] hover:opacity-90"
                >
                  {editing.isNew ? 'Hire agent' : 'Save changes'}
                </button>
              </div>
            </div>
          </form>
        </div>
      ) : null}
    </main>
  );
}
