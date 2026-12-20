import { useMemo, useState } from 'react';
import {
  ArrowRight,
  Clock,
  Loader2,
  MessageSquare,
  Pencil,
  Plus,
  Send,
  ShieldAlert,
  UserCheck,
  X,
} from 'lucide-react';
import { ALL_SKILLS, ENGINES } from '../data/initialData';
import { AgentFigure, FIGURE_OUTFITS } from './AgentFigure';
import { AgentPage } from './AgentPage';
import { AgentSettings, type AgentSettingsTarget } from './AgentSettings';
import type {
  A2APacket,
  A2APacketType,
  AgentProfile,
  EngineId,
  HealthzWorkflowState,
  McpServer,
  SettingsTab,
} from '../types/studio';

interface AgentsViewProps {
  agents: AgentProfile[];
  a2aPackets: A2APacket[];
  healthzState: HealthzWorkflowState;
  typingAgentId: string | null;
  onMessageAgent: (agentName: string) => void;
  onSaveAgent: (agent: AgentProfile, isNew: boolean) => void;
  mcpServers: McpServer[];
  onOpenSettings: (tab: SettingsTab) => void;
  initialAgentId?: string;
  onDispatchA2A: (packet: Omit<A2APacket, 'id' | 'timestamp'>) => void;
}

const AVATAR_PALETTE = [
  { color: '#0f766e', fg: '#ffffff' },
  { color: '#0d9488', fg: '#ffffff' },
  { color: '#115e59', fg: '#ccfbf1' },
  { color: '#334155', fg: '#f8fafc' },
  { color: '#0369a1', fg: '#ffffff' },
];

const PACKET_TYPES: { id: A2APacketType; label: string }[] = [
  { id: 'DELEGATE', label: 'Delegate task' },
  { id: 'REVIEW_REQUEST', label: 'Request review' },
  { id: 'CHANGE_REQUEST', label: 'Request changes' },
  { id: 'ESCALATE_APPROVAL', label: 'Escalate to human' },
  { id: 'MEMORY_SYNC', label: 'Sync space memory' },
];

export function AgentsView({
  agents,
  a2aPackets,
  healthzState,
  typingAgentId,
  onMessageAgent,
  onSaveAgent,
  onDispatchA2A,
  mcpServers,
  onOpenSettings,
  initialAgentId,
}: AgentsViewProps) {
  const [page, setPage] = useState<{ id: string; target?: AgentSettingsTarget } | null>(initialAgentId ? { id: initialAgentId } : null);
  const [subView, setSubView] = useState<'org' | 'roster'>('org');
  const [selectedNodeId, setSelectedNodeId] = useState<string>('rhea');
  const [editing, setEditing] = useState<{ agent: AgentProfile; isNew: boolean } | null>(null);

  // A2A Dispatcher form state
  const [fromId, setFromId] = useState<string>('rhea');
  const [toId, setToId] = useState<string>('kai');
  const [packetType, setPacketType] = useState<A2APacketType>('DELEGATE');
  const [summary, setSummary] = useState('');
  const [goalRef, setGoalRef] = useState('GOAL-419 · /healthz endpoint');

  const agentById = (id: string) => agents.find((a) => a.id === id);

  const entityLabel = (id: string) => {
    if (id === 'human') return 'Panca (Board)';
    return agentById(id)?.name || id;
  };

  const getRuntimeStatus = (ag: AgentProfile) => {
    if (typingAgentId === ag.id) {
      return {
        label: 'Working',
        doing: ag.id === 'kai' ? 'Running commands in job/kai-healthz' : 'Processing turn',
        tone: 'text-[var(--accent)]',
        spin: true,
      };
    }
    if (ag.id === 'kai' && healthzState.approval === 'pending') {
      return {
        label: 'Needs approval',
        doing: 'Escalated `go test ./...` to Panca',
        tone: 'text-[var(--warn)]',
        spin: false,
      };
    }
    if (ag.id === 'pip') {
      return {
        label: 'Working',
        doing: 'Updating pricing comparison in Launch research',
        tone: 'text-[var(--accent)]',
        spin: true,
      };
    }
    if (ag.id === 'rhea') {
      return {
        label: healthzState.merged ? 'Idle' : 'Orchestrating',
        doing: healthzState.merged
          ? 'Triaging next goal'
          : 'Supervising Kai & Iris on /healthz',
        tone: 'text-[var(--ink-secondary)]',
        spin: false,
      };
    }
    if (ag.id === 'iris') {
      return {
        label: healthzState.reviewDone ? 'Reviewed' : 'Standby',
        doing: healthzState.reviewDone
          ? 'Signed off /healthz diff with 1 note'
          : 'Awaiting REVIEW_REQUEST from Kai',
        tone: 'text-[var(--ink-secondary)]',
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

  // Build org tiers: top-level reports to 'human', second-level reports to top-level
  const topTierAgents = useMemo(
    () => agents.filter((a) => a.reportsTo === 'human' || !a.reportsTo),
    [agents]
  );
  const directReportsOf = (managerId: string) =>
    agents.filter((a) => a.reportsTo === managerId);

  const focusedPackets = useMemo(() => {
    if (!selectedNodeId || selectedNodeId === 'all') return a2aPackets;
    return a2aPackets.filter(
      (p) => p.fromId === selectedNodeId || p.toId === selectedNodeId
    );
  }, [a2aPackets, selectedNodeId]);

  const openNewDrawer = () => {
    const palette = AVATAR_PALETTE[agents.length % AVATAR_PALETTE.length];
    setEditing({
      isNew: true,
      agent: {
        id: `agent-${Date.now()}`,
        name: 'Vale',
        role: 'Tester',
        title: 'QA Automation Engineer',
        reportsTo: 'rhea',
        engine: 'antigravity',
        character: FIGURE_OUTFITS[agents.length % FIGURE_OUTFITS.length].id,
        color: palette.color,
        fg: palette.fg,
        soul: 'Every change ends with a test that would have caught the bug.',
        skills: ['Write tests', 'Go'],
        spaces: ['Payments platform'],
        budgetMonthlyUsd: 80,
        spentMonthlyUsd: 0,
        heartbeat: 'On PR / test request',
        stats: { jobs7d: 0, successRate: '—', firstToken: '—' },
      },
    });
  };

  const handleDispatch = (e: React.FormEvent) => {
    e.preventDefault();
    if (!summary.trim() || fromId === toId) return;
    onDispatchA2A({
      type: packetType,
      fromId,
      toId,
      goalRef: goalRef.trim() || 'GOAL-419 · /healthz endpoint',
      summary: summary.trim(),
      tokenBudget: '15k tokens',
      status: toId === 'human' ? 'awaiting' : 'delivered',
    });
    setSummary('');
  };

  const workingCount = agents.filter((a) => getRuntimeStatus(a).spin).length;
  const needsCount = healthzState.approval === 'pending' ? 1 : 0;

  const pageAgent = page ? agents.find((a) => a.id === page.id) : undefined;
  if (pageAgent) {
    return (
      <main className="flex min-h-0 flex-1 flex-col bg-[var(--canvas)]">
        <AgentPage
          key={`${pageAgent.id}:${page?.target ?? ''}`}
          agent={pageAgent}
          agents={agents}
          initialTarget={page?.target}
          mcpServers={mcpServers}
          onBack={() => setPage(null)}
          onEdit={() => setEditing({ agent: { ...pageAgent }, isNew: false })}
          onOpenSettings={onOpenSettings}
        />
      </main>
    );
  }

  return (
    <main className="relative flex-1 overflow-y-auto bg-[var(--canvas)] px-8 py-6">
      <div className="mx-auto max-w-[1380px] space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4 border-b border-[var(--border-subtle)] pb-5">
          <div>
            <h1 className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">
              Org chart & structured A2A
            </h1>
            <p className="mt-1 text-body text-[var(--ink-secondary)]">
              Explicit reporting hierarchy, hard budget caps, and typed agent-to-agent handoffs—no chaotic group chats.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <div
              role="tablist"
              aria-label="Agents view mode"
              className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1"
            >
              <button
                type="button"
                role="tab"
                aria-selected={subView === 'org'}
                onClick={() => setSubView('org')}
                className={`rounded-ds-md px-4 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                  subView === 'org'
                    ? 'bg-[var(--primary)] text-[var(--on-primary)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Org chart & A2A
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={subView === 'roster'}
                onClick={() => setSubView('roster')}
                className={`rounded-ds-md px-4 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                  subView === 'roster'
                    ? 'bg-[var(--primary)] text-[var(--on-primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Agent roster ({agents.length})
              </button>
            </div>

            <button
              type="button"
              onClick={openNewDrawer}
              style={{ paddingInline: 'calc((var(--space-3) + var(--space-4)) / 2)' }}
              className="inline-flex h-control-md shrink-0 items-center justify-center gap-2 rounded-full border border-transparent text-body-sm font-medium whitespace-nowrap transition-opacity hover:opacity-90 bg-[var(--accent)] text-[var(--on-accent)]"
            >
              <Plus className="h-3.5 w-3.5" />
              Hire agent
            </button>
          </div>
        </div>

        {/* SUBVIEW 1: PAPERCLIP-STYLE ORG CHART & A2A PROTOCOL */}
        {subView === 'org' ? (
          <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
            {/* Org Tree Canvas (7 cols) */}
            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-6 xl:col-span-7">
              <div className="mb-6 flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                    Reporting hierarchy
                  </h2>
                  <p className="text-label text-[var(--ink-muted)]">
                    Click any node to filter its A2A envelopes, budget cap, and delegation paths.
                  </p>
                </div>
                <span className="text-label text-[var(--ink-muted)] tabular-nums">
                  {workingCount} working · {needsCount} awaiting board
                </span>
              </div>

              {/* Tree Hierarchy */}
              <div className="flex flex-col items-center">
                {/* Tier 0: Human Board */}
                <button
                  type="button"
                  onClick={() =>
                    setSelectedNodeId(selectedNodeId === 'human' ? 'all' : 'human')
                  }
                  className={`w-full max-w-sm rounded-ds-lg border p-4 text-left transition-colors ${
                    selectedNodeId === 'human'
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                      : 'border-[var(--border-strong)] bg-[var(--surface-subtle)] hover:border-[var(--accent)]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                      <span className="font-display flex h-10 w-10 shrink-0 items-center justify-center rounded-ds-md bg-[var(--primary)] text-label font-semibold text-[var(--on-primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]">
                        SP
                      </span>
                      <div>
                        <div className="font-display text-body font-semibold text-[var(--ink)]">
                          Saiful Panca
                        </div>
                        <div className="text-label text-[var(--ink-muted)]">
                          Board & Human Override · Hard-stop owner
                        </div>
                      </div>
                    </div>
                    <UserCheck className="h-4 w-4 shrink-0 text-[var(--accent)]" />
                  </div>
                </button>

                {/* Vertical Connector */}
                <div className="h-7 w-px bg-[var(--border-strong)]" />

                {/* Tier 1: Top-level Lead Agent(s) */}
                <div className="flex w-full flex-col items-center gap-6">
                  {topTierAgents.map((lead) => {
                    const st = getRuntimeStatus(lead);
                    const eng = ENGINES[lead.engine];
                    const reports = directReportsOf(lead.id);
                    const spendPct = Math.min(
                      100,
                      Math.round((lead.spentMonthlyUsd / Math.max(1, lead.budgetMonthlyUsd)) * 100)
                    );
                    const isSelected = selectedNodeId === lead.id;

                    return (
                      <div key={lead.id} className="flex w-full flex-col items-center">
                        <div
                          onClick={() =>
                            setSelectedNodeId(isSelected ? 'all' : lead.id)
                          }
                          role="button"
                          tabIndex={0}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter' || e.key === ' ') {
                              e.preventDefault();
                              setSelectedNodeId(isSelected ? 'all' : lead.id);
                            }
                          }}
                          className={`w-full max-w-md cursor-pointer rounded-ds-lg border p-4 transition-colors ${
                            isSelected
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                              : 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          <div className="flex items-start justify-between gap-3">
                            <div className="flex items-center gap-3">
                              <span className="flex h-10 w-10 shrink-0 overflow-hidden rounded-ds-md bg-[var(--surface-2)]">
                                <AgentFigure outfit={lead.character} still className="h-full w-full" />
                              </span>
                              <div>
                                <div className="flex items-center gap-2">
                                  <span className="font-display text-body font-semibold text-[var(--ink)]">
                                    {lead.name}
                                  </span>
                                  <span className="text-label text-[var(--ink-muted)]">
                                    {lead.title}
                                  </span>
                                </div>
                                <div className="text-label text-[var(--ink-muted)]">
                                  {eng.name} · {lead.heartbeat}
                                </div>
                              </div>
                            </div>
                            <span className={`text-label font-medium ${st.tone}`}>
                              {st.label}
                            </span>
                          </div>

                          <div className="mt-3 flex items-center justify-between text-label text-[var(--ink-secondary)]">
                            <span>Monthly cap</span>
                            <span className="font-mono tabular-nums">
                              ${lead.spentMonthlyUsd.toFixed(0)} / ${lead.budgetMonthlyUsd}
                            </span>
                          </div>
                          <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[var(--surface-subtle)]">
                            <div
                              className="h-full rounded-full bg-[var(--accent-bright)] dark:bg-[var(--accent-bright)]"
                              style={{ width: `${spendPct}%` }}
                            />
                          </div>
                        </div>

                        {/* Connectors to direct reports */}
                        {reports.length > 0 ? (
                          <>
                            <div className="h-6 w-px bg-[var(--border-strong)]" />
                            <div className="relative w-full">
                              <div className="mx-auto mb-5 hidden h-px w-4/5 bg-[var(--border-strong)] sm:block" />
                              <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                                {reports.map((rep) => {
                                  const rst = getRuntimeStatus(rep);
                                  const reng = ENGINES[rep.engine];
                                  const rPct = Math.min(
                                    100,
                                    Math.round(
                                      (rep.spentMonthlyUsd /
                                        Math.max(1, rep.budgetMonthlyUsd)) *
                                        100
                                    )
                                  );
                                  const repSelected = selectedNodeId === rep.id;
                                  return (
                                    <div
                                      key={rep.id}
                                      onClick={() =>
                                        setSelectedNodeId(repSelected ? 'all' : rep.id)
                                      }
                                      role="button"
                                      tabIndex={0}
                                      onKeyDown={(e) => {
                                        if (e.key === 'Enter' || e.key === ' ') {
                                          e.preventDefault();
                                          setSelectedNodeId(
                                            repSelected ? 'all' : rep.id
                                          );
                                        }
                                      }}
                                      className={`cursor-pointer rounded-ds-md border p-4 transition-colors ${
                                        repSelected
                                          ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                                          : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)] hover:border-[var(--border-strong)]'
                                      }`}
                                    >
                                      <div className="flex items-start justify-between gap-2">
                                        <span className="flex h-8 w-8 shrink-0 overflow-hidden rounded-ds-md bg-[var(--surface-2)]">
                                          <AgentFigure outfit={rep.character} still className="h-full w-full" />
                                        </span>
                                        <span
                                          className={`flex items-center gap-1 text-label font-medium ${rst.tone}`}
                                        >
                                          {rst.spin ? (
                                            <Loader2 className="h-3 w-3 animate-spin" />
                                          ) : null}
                                          {rst.label}
                                        </span>
                                      </div>

                                      <div className="mt-3">
                                        <div className="font-display text-body font-semibold text-[var(--ink)]">
                                          {rep.name}
                                        </div>
                                        <div className="truncate text-label text-[var(--ink-muted)]">
                                          {rep.title}
                                        </div>
                                      </div>

                                      <div className="mt-2 flex items-center justify-between text-label text-[var(--ink-muted)]">
                                        <span>{reng.name}</span>
                                        <span className="font-mono tabular-nums">
                                          ${rep.spentMonthlyUsd.toFixed(0)}/${rep.budgetMonthlyUsd}
                                        </span>
                                      </div>
                                      <div className="mt-1 h-1 overflow-hidden rounded-full bg-[var(--surface)]">
                                        <div
                                          className="h-full rounded-full bg-[var(--accent-bright)] dark:bg-[var(--accent-bright)]"
                                          style={{ width: `${rPct}%` }}
                                        />
                                      </div>

                                      <div className="mt-3 flex items-center justify-between border-t border-[var(--border-subtle)] pt-2">
                                        <button
                                          type="button"
                                          onClick={(e) => {
                                            e.stopPropagation();
                                            onMessageAgent(rep.name);
                                          }}
                                          className="text-label font-medium text-[var(--accent)] hover:underline"
                                        >
                                          Message
                                        </button>
                                        <button
                                          type="button"
                                          onClick={(e) => {
                                            e.stopPropagation();
                                            setEditing({ agent: { ...rep }, isNew: false });
                                          }}
                                          className="text-label text-[var(--ink-muted)] hover:text-[var(--ink)]"
                                        >
                                          Edit
                                        </button>
                                      </div>
                                    </div>
                                  );
                                })}
                              </div>
                            </div>
                          </>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Structural A2A Policy Legend */}
              <div className="mt-6 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-subtle)] pt-4 text-label text-[var(--ink-muted)]">
                <div className="flex items-center gap-2">
                  <ShieldAlert className="h-4 w-4 text-[var(--accent)]" />
                  <span>
                    Delegation flows top-down. Direct peer-to-peer loops are blocked unless routed through a review stage.
                  </span>
                </div>
              </div>
            </section>

            {/* Right Column: Structured A2A Protocol Bus & Dispatcher (5 cols) */}
            <section className="flex flex-col justify-between rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5 xl:col-span-5">
              <div className="space-y-4">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                      Structured A2A Bus
                    </h2>
                    <p className="text-label text-[var(--ink-muted)]">
                      {selectedNodeId === 'all'
                        ? 'Showing all typed inter-agent handoffs'
                        : `Filtered by ${entityLabel(selectedNodeId)}`}
                    </p>
                  </div>
                  {selectedNodeId !== 'all' ? (
                    <button
                      type="button"
                      onClick={() => setSelectedNodeId('all')}
                      className="text-label font-medium text-[var(--accent)] hover:underline"
                    >
                      Show all
                    </button>
                  ) : null}
                </div>

                {/* Live A2A Envelopes */}
                <div className="max-h-[360px] space-y-3 overflow-y-auto pr-1">
                  {focusedPackets.map((pkt) => (
                    <div
                      key={pkt.id}
                      className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-4 space-y-2"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2 text-label">
                        <div className="flex items-center gap-2 font-mono">
                          <span className="font-semibold text-[var(--ink)]">
                            {pkt.id}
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
                          {pkt.timestamp} · {pkt.tokenBudget}
                        </span>
                      </div>

                      <div className="flex items-center gap-2 text-label font-medium text-[var(--ink)]">
                        <span>{entityLabel(pkt.fromId)}</span>
                        <ArrowRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                        <span>{entityLabel(pkt.toId)}</span>
                        <span className="ml-auto text-label font-normal text-[var(--ink-muted)]">
                          {pkt.goalRef}
                        </span>
                      </div>

                      <p className="text-label leading-5 text-[var(--ink-secondary)]">
                        {pkt.summary}
                      </p>

                      <div className="flex items-center justify-between text-label">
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
                            ? 'Awaiting human approval'
                            : pkt.status === 'completed'
                              ? 'Completed & audited'
                              : 'Delivered to inbox'}
                        </span>
                      </div>
                    </div>
                  ))}
                </div>
              </div>

              {/* Interactive A2A Dispatcher */}
              <form
                onSubmit={handleDispatch}
                className="mt-5 space-y-3 border-t border-[var(--border-subtle)] pt-4"
              >
                <div className="text-label font-semibold text-[var(--ink)]">
                  Dispatch structured A2A handoff
                </div>

                <div className="grid grid-cols-3 gap-2">
                  <select
                    aria-label="From agent"
                    value={fromId}
                    onChange={(e) => setFromId(e.target.value)}
                    className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    <option value="human">Panca (Board)</option>
                    {agents.map((a) => (
                      <option key={a.id} value={a.id}>
                        From: {a.name}
                      </option>
                    ))}
                  </select>

                  <select
                    aria-label="To agent"
                    value={toId}
                    onChange={(e) => setToId(e.target.value)}
                    className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    <option value="human">To: Panca</option>
                    {agents.map((a) => (
                      <option key={a.id} value={a.id}>
                        To: {a.name}
                      </option>
                    ))}
                  </select>

                  <select
                    aria-label="Packet type"
                    value={packetType}
                    onChange={(e) => setPacketType(e.target.value as A2APacketType)}
                    className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    {PACKET_TYPES.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.label}
                      </option>
                    ))}
                  </select>
                </div>

                <input
                  type="text"
                  value={goalRef}
                  onChange={(e) => setGoalRef(e.target.value)}
                  placeholder="Goal reference…"
                  className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                />

                <div className="flex gap-2">
                  <input
                    type="text"
                    value={summary}
                    onChange={(e) => setSummary(e.target.value)}
                    placeholder="Payload: e.g. Audit idempotency key validation in payments.go"
                    className="min-w-0 flex-1 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none"
                  />
                  <button
                    type="submit"
                    disabled={!summary.trim() || fromId === toId}
                    style={{ paddingInline: 'calc((var(--space-3) + var(--space-4)) / 2)' }}
                    className="inline-flex h-control-md shrink-0 items-center justify-center gap-2 rounded-full border border-transparent text-body-sm font-medium whitespace-nowrap transition-opacity hover:opacity-90 bg-[var(--primary)] text-[var(--on-primary)] disabled:opacity-40"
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
              const st = getRuntimeStatus(ag);
              const eng = ENGINES[ag.engine];
              const spendPct = Math.min(
                100,
                Math.round((ag.spentMonthlyUsd / Math.max(1, ag.budgetMonthlyUsd)) * 100)
              );

              return (
                <section
                  key={ag.id}
                  className="flex flex-col justify-between rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5"
                >
                  <div className="space-y-4">
                    <div className="flex items-start justify-between gap-3">
                      <div className="flex items-center gap-3">
                        <span className="flex h-11 w-11 shrink-0 overflow-hidden rounded-ds-md bg-[var(--surface-2)]">
                          <AgentFigure outfit={ag.character} className="h-full w-full" />
                        </span>
                        <div>
                          <h2 className="font-display text-title font-semibold text-[var(--ink)]">
                            {ag.name}
                          </h2>
                          <div className="text-label text-[var(--ink-muted)]">
                            {ag.title} · Reports to {entityLabel(ag.reportsTo || 'human')}
                          </div>
                        </div>
                      </div>

                      <span
                        className={`flex items-center gap-2 text-label font-medium whitespace-nowrap ${st.tone}`}
                      >
                        {st.spin ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : null}
                        {st.label}
                      </span>
                    </div>

                    <p className="text-body italic leading-5 text-[var(--ink-secondary)]">
                      “{ag.soul}”
                    </p>

                    <div className="space-y-2 border-y border-[var(--border-subtle)] py-3 text-label">
                      <div className="flex items-center justify-between">
                        <span className="text-[var(--ink-muted)]">Monthly spend cap</span>
                        <span className="font-mono text-[var(--ink)] tabular-nums">
                          ${ag.spentMonthlyUsd.toFixed(2)} / ${ag.budgetMonthlyUsd}
                        </span>
                      </div>
                      <div className="h-1.5 overflow-hidden rounded-full bg-[var(--surface-subtle)]">
                        <div
                          className="h-full rounded-full bg-[var(--accent-bright)] dark:bg-[var(--accent-bright)]"
                          style={{ width: `${spendPct}%` }}
                        />
                      </div>
                      <div className="flex items-center gap-2 pt-1 text-label text-[var(--ink-muted)]">
                        <Clock className="h-3 w-3" />
                        Heartbeat: {ag.heartbeat}
                      </div>
                    </div>

                    <div className="grid grid-cols-3 gap-2">
                      <div>
                        <div className="text-label text-[var(--ink-muted)]">Jobs 7d</div>
                        <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                          {ag.stats.jobs7d}
                        </div>
                      </div>
                      <div>
                        <div className="text-label text-[var(--ink-muted)]">Success</div>
                        <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                          {ag.stats.successRate}
                        </div>
                      </div>
                      <div>
                        <div className="text-label text-[var(--ink-muted)]">First token</div>
                        <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                          {ag.stats.firstToken}
                        </div>
                      </div>
                    </div>

                    <div className="space-y-1 text-label text-[var(--ink-muted)]">
                      <div>
                        Skills:{' '}
                        <span className="text-[var(--ink-secondary)]">
                          {ag.skills.join(' · ')}
                        </span>
                      </div>
                      <div>
                        Engine:{' '}
                        <strong className="font-medium text-[var(--ink)]">
                          {eng.name}
                        </strong>{' '}
                        <span className="font-mono text-mono-sm">({eng.cmd})</span>
                      </div>
                    </div>
                  </div>

                  <div className="mt-5 flex items-center gap-2 border-t border-[var(--border-subtle)] pt-4">
                    <button
                      type="button"
                      onClick={() => setPage({ id: ag.id })}
                      className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)]"
                    >
                      <ArrowRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      Open
                    </button>
                    <button
                      type="button"
                      onClick={() => onMessageAgent(ag.name)}
                      className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)] whitespace-nowrap"
                    >
                      <MessageSquare className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      Message {ag.name}
                    </button>
                    <button
                      type="button"
                      onClick={() => setEditing({ agent: { ...ag }, isNew: false })}
                      className="flex items-center gap-2 rounded-ds-md px-3 py-2 text-label font-medium text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] whitespace-nowrap"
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
              className="flex min-h-64 flex-col items-center justify-center gap-2 rounded-ds-lg border border-dashed border-[var(--border-strong)] p-6 text-center transition-colors hover:border-[var(--accent)] hover:bg-[var(--surface)]"
            >
              <Plus className="h-6 w-6 text-[var(--ink-muted)]" />
              <span className="font-display text-body font-semibold text-[var(--ink)]">
                Hire new agent
              </span>
              <span className="max-w-xs text-label leading-5 text-[var(--ink-muted)]">
                Assign reporting line, budget hard-stop, heartbeat, skills, and engine runtime.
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
          aria-label={editing.isNew ? 'Hire agent' : `Edit ${editing.agent.name}`}
          className="fixed inset-0 z-50 flex justify-end bg-[var(--scrim)] backdrop-blur-xs"
          onClick={() => setEditing(null)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => {
              e.preventDefault();
              if (!editing.agent.name.trim()) return;
              onSaveAgent(editing.agent, editing.isNew);
              setEditing(null);
            }}
            className="flex h-full w-full max-w-md flex-col border-l border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
          >
            <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
              <h2 className="font-display text-title font-semibold text-[var(--ink)]">
                {editing.isNew ? 'Hire agent into org chart' : `Edit ${editing.agent.name}`}
              </h2>
              <button
                type="button"
                onClick={() => setEditing(null)}
                aria-label="Close drawer"
                className="rounded-ds-sm p-1 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="flex-1 space-y-4 overflow-y-auto p-5">
              <div className="space-y-1">
                <span className="text-label font-medium text-[var(--ink-muted)]">Character</span>
                <div role="radiogroup" aria-label="Character" className="flex gap-2">
                  {FIGURE_OUTFITS.map((f) => (
                    <button
                      key={f.id}
                      type="button"
                      role="radio"
                      aria-checked={editing.agent.character === f.id}
                      aria-label={f.label}
                      title={f.label}
                      onClick={() => setEditing({ ...editing, agent: { ...editing.agent, character: f.id } })}
                      className={`overflow-hidden rounded-ds-md border bg-[var(--surface-2)] transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)] ${
                        editing.agent.character === f.id ? 'border-[var(--accent)] ring-2 ring-[var(--accent)]' : 'border-[var(--border-subtle)] hover:border-[var(--border-strong)]'
                      }`}
                    >
                      <AgentFigure outfit={f.id} size="md" still={editing.agent.character !== f.id} />
                    </button>
                  ))}
                </div>
              </div>
              <div className="grid grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">Name</span>
                  <input
                    type="text"
                    required
                    value={editing.agent.name}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        agent: { ...editing.agent, name: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">Title</span>
                  <input
                    type="text"
                    required
                    value={editing.agent.title}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        agent: { ...editing.agent, title: e.target.value, role: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Reports to
                  </span>
                  <select
                    value={editing.agent.reportsTo || 'human'}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        agent: { ...editing.agent, reportsTo: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    <option value="human">Panca (Board)</option>
                    {agents
                      .filter((a) => a.id !== editing.agent.id)
                      .map((a) => (
                        <option key={a.id} value={a.id}>
                          {a.name} ({a.title})
                        </option>
                      ))}
                  </select>
                </label>

                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Monthly cap (USD)
                  </span>
                  <input
                    type="number"
                    min={10}
                    max={1000}
                    step={10}
                    value={editing.agent.budgetMonthlyUsd}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        agent: {
                          ...editing.agent,
                          budgetMonthlyUsd: Number(e.target.value) || 50,
                        },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-body text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <label className="block space-y-1">
                <span className="text-label font-medium text-[var(--ink-muted)]">
                  Heartbeat cadence
                </span>
                <input
                  type="text"
                  value={editing.agent.heartbeat}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      agent: { ...editing.agent, heartbeat: e.target.value },
                    })
                  }
                  className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                />
              </label>

              {editing.isNew ? (<>
              <label className="block space-y-1">
                <span className="text-label font-medium text-[var(--ink-muted)]">
                  Working principle (soul)
                </span>
                <textarea
                  rows={2}
                  value={editing.agent.soul}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      agent: { ...editing.agent, soul: e.target.value },
                    })
                  }
                  className="w-full resize-none rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                />
              </label>

              <div className="space-y-2">
                <div className="text-label font-medium text-[var(--ink-muted)]">
                  Engine runtime · {ENGINES[editing.agent.engine].statusNote}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {(Object.keys(ENGINES) as EngineId[]).map((eid) => {
                    const active = editing.agent.engine === eid;
                    return (
                      <button
                        key={eid}
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            agent: { ...editing.agent, engine: eid },
                          })
                        }
                        className={`flex flex-col rounded-ds-md border p-3 text-left transition-colors ${
                          active
                            ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                            : 'border-[var(--border-subtle)] hover:border-[var(--border-strong)]'
                        }`}
                      >
                        <span className="text-label font-semibold text-[var(--ink)]">
                          {ENGINES[eid].name}
                        </span>
                        <span className="font-mono text-mono-sm text-[var(--ink-muted)]">
                          {ENGINES[eid].cmd}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="space-y-2">
                <div className="text-label font-medium text-[var(--ink-muted)]">Skills</div>
                <div className="flex flex-wrap gap-2">
                  {ALL_SKILLS.map((sk) => {
                    const active = editing.agent.skills.includes(sk);
                    return (
                      <button
                        key={sk}
                        type="button"
                        onClick={() => {
                          const next = active
                            ? editing.agent.skills.filter((s) => s !== sk)
                            : [...editing.agent.skills, sk];
                          setEditing({
                            ...editing,
                            agent: { ...editing.agent, skills: next },
                          });
                        }}
                        className={`rounded-ds-md border px-3 py-1 text-label transition-colors ${
                          active
                            ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                            : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                        }`}
                      >
                        {sk}
                      </button>
                    );
                  })}
                </div>
              </div>
              </>) : (
                <AgentSettings
                  agent={editing.agent}
                  onOpen={(target) => { const id = editing.agent.id; setEditing(null); setPage({ id, target }); }}
                  onEngineChange={(engine) => setEditing({ ...editing, agent: { ...editing.agent, engine } })}
                />
              )}
            </div>

            <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-4">
              <button
                type="button"
                onClick={() => setEditing(null)}
                className="rounded-ds-md px-4 py-2 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
              >
                Cancel
              </button>
              <button
                type="submit"
                className="rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] hover:bg-[var(--accent-bright)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
              >
                {editing.isNew ? 'Hire agent' : 'Save changes'}
              </button>
            </div>
          </form>
        </div>
      ) : null}
    </main>
  );
}
