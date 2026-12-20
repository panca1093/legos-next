import { useEffect, useMemo, useState } from 'react';
import {
  AlertCircle,
  ArrowUpRight,
  FolderGit2,
  Minus,
  Network,
  Plug,
  Plus,
  Search,
  SlidersHorizontal,
  Sparkles,
  X,
} from 'lucide-react';
import { HOME_CHART_SERIES } from '../data/initialData';
import type {
  A2APacket,
  ActivityEntry,
  AgentProfile,
  HealthzWorkflowState,
  McpServer,
  NavView,
  PluginSkill,
  SessionRecord,
  SettingsTab,
  WorkspaceSettings,
  WorkspaceSpace,
} from '../types/studio';
import { MetricsView } from './MetricsView';
import { AgentIcon } from './AgentIcon';
import type { NewSessionTarget } from './WorkspaceSidebar';

const ACTIVITY_PAGE_SIZE = 50;

interface HomeDashboardProps {
  spaces: WorkspaceSpace[];
  sessions: SessionRecord[];
  agents: AgentProfile[];
  a2aPackets: A2APacket[];
  mcpServers: McpServer[];
  skills: PluginSkill[];
  activities: ActivityEntry[];
  healthzState: HealthzWorkflowState;
  settings: WorkspaceSettings;
  onNewSession: (target?: NewSessionTarget) => void;
  onOpenAddSpace: (defaultSpaceId?: string) => void;
  onOpenSession: (id: string) => void;
  onNavigateView: (view: NavView, settingsTab?: SettingsTab) => void;
  onJumpToApproval: () => void;
  onToggleMcp: (id: string) => void;
  onToggleSkill: (id: string) => void;
  onUpdateSpendLimit: (limitUsd: number) => void;
}

const CAP_PRESETS = [250, 500, 800, 1200];

export function HomeDashboard({
  spaces,
  sessions,
  agents,
  a2aPackets,
  mcpServers,
  skills,
  activities,
  healthzState,
  settings,
  onNewSession,
  onOpenAddSpace,
  onOpenSession,
  onNavigateView,
  onJumpToApproval,
  onToggleMcp,
  onToggleSkill,
  onUpdateSpendLimit,
}: HomeDashboardProps) {
  const [activityPage, setActivityPage] = useState(0);
  const [searchQuery, setSearchQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<
    'all' | 'Needs approval' | 'In Progress' | 'Completed'
  >('all');
  const [spaceFilterId, setSpaceFilterId] = useState<string | null>(null);
  const [selectedRows, setSelectedRows] = useState<Record<string, boolean>>({});
  const [hoveredBar, setHoveredBar] = useState<string | null>(null);
  const [pinnedBar, setPinnedBar] = useState<string | null>(null);
  const [chartMode, setChartMode] = useState<'jobs' | 'tokens'>('jobs');
  const [capEditorOpen, setCapEditorOpen] = useState(false);
  const [dockTab, setDockTab] = useState<'mcp' | 'skills'>('mcp');

  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];

  const totalSpentUsd = useMemo(
    () => spaces.reduce((acc, s) => acc + s.spentUsd, 0),
    [spaces]
  );

  const spendRatio = Math.min(
    100,
    Math.round((totalSpentUsd / Math.max(1, settings.monthlySpendLimitUsd)) * 100)
  );

  // Dynamically scales remaining token headroom with the live spend cap
  const remainingTokensK = Math.max(
    0,
    Number(((settings.monthlySpendLimitUsd - totalSpentUsd) * 1.28).toFixed(1))
  );

  const connectedMcpCount = mcpServers.filter(
    (m) => m.enabled && m.status === 'connected'
  ).length;
  const activeSkillsCount = skills.filter((s) => s.enabled).length;
  const needsApproval = healthzState.approval === 'pending';

  const activeSpaceFilter = useMemo(
    () => spaces.find((s) => s.id === spaceFilterId) || null,
    [spaces, spaceFilterId]
  );

  // Keep live activity rows synced with the flagship healthz workflow
  const liveActivities = useMemo(() => {
    return activities.map((act) => {
      if (act.id === 'act-419') {
        if (healthzState.merged) {
          return {
            ...act,
            status: 'Completed' as const,
            tokens: '34.2k',
            costUsd: '$3.12',
          };
        }
        if (healthzState.approval !== 'pending') {
          return {
            ...act,
            status: 'In Progress' as const,
            tokens: healthzState.reviewDone ? '31.4k' : '24.6k',
          };
        }
      }
      return act;
    });
  }, [activities, healthzState]);

  const filteredActivities = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return liveActivities.filter((a) => {
      const statusMatch = statusFilter === 'all' || a.status === statusFilter;
      const spaceMatch =
        !activeSpaceFilter ||
        a.spaceName
          .toLowerCase()
          .includes(activeSpaceFilter.name.toLowerCase()) ||
        activeSpaceFilter.repos.some((r) =>
          a.spaceName.toLowerCase().includes(r.name.toLowerCase())
        );
      const textMatch =
        !q ||
        a.title.toLowerCase().includes(q) ||
        a.runCode.toLowerCase().includes(q) ||
        a.spaceName.toLowerCase().includes(q) ||
        agentById(a.agentId).name.toLowerCase().includes(q);
      return statusMatch && spaceMatch && textMatch;
    });
  }, [liveActivities, searchQuery, statusFilter, activeSpaceFilter, agents]);

  const lastActivityPage = Math.max(0, Math.ceil(filteredActivities.length / ACTIVITY_PAGE_SIZE) - 1);
  const page = Math.min(activityPage, lastActivityPage);
  const pageStart = page * ACTIVITY_PAGE_SIZE;
  const visibleActivities = filteredActivities.slice(pageStart, pageStart + ACTIVITY_PAGE_SIZE);
  useEffect(() => { setActivityPage(0); }, [searchQuery, statusFilter, spaceFilterId]);
  useEffect(() => { setActivityPage((current) => Math.min(current, lastActivityPage)); }, [lastActivityPage]);

  const toggleRow = (id: string) =>
    setSelectedRows((prev) => ({ ...prev, [id]: !prev[id] }));

  const openSpaceLatestSession = (space: WorkspaceSpace) => {
    const match = sessions.find((s) => s.spaceId === space.id);
    if (match) {
      onOpenSession(match.id);
    } else {
      onNavigateView('sessions');
    }
  };

  const activeBarLabel = hoveredBar || pinnedBar;
  const activeBarData = HOME_CHART_SERIES.find(
    (b) => b.label === activeBarLabel
  );

  const spendBarGradient =
    spendRatio >= 90
      ? 'from-[var(--danger)] to-[var(--danger)]'
      : spendRatio >= 75
        ? 'from-[var(--warn)] to-[var(--warn)]'
        : 'from-[var(--accent)] to-[var(--accent)]';

  const adjustCap = (delta: number) => {
    const next = Math.min(2000, Math.max(150, settings.monthlySpendLimitUsd + delta));
    onUpdateSpendLimit(next);
  };

  return (
    <main className="min-w-0 flex-1 overflow-y-auto bg-[var(--canvas)] px-5 py-4 lg:px-6 lg:py-5">
      <div className="mx-auto max-w-[1400px] space-y-4">
        {/* Compact Top Greeting Header */}
        <header className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <h1 className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">
              Agent Dashboard
            </h1>
            <p className="text-label text-[var(--ink-secondary)]">
              Monitor your agents, workspaces and recent activity.
            </p>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => onOpenAddSpace()}
              className="flex h-control-md items-center gap-2 rounded-full border border-[var(--border-strong)] bg-[var(--surface)] px-3 text-body-sm font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)] whitespace-nowrap"
            >
              <Plus className="h-3.5 w-3.5" />
              Add workspace
            </button>
            <button
              type="button"
              onClick={() => onNewSession()}
              className="flex h-control-md items-center gap-2 rounded-full bg-[var(--primary)] px-4 text-body-sm font-medium text-[var(--on-primary)] transition-colors hover:opacity-90 whitespace-nowrap"
            >
              <Plus className="h-3.5 w-3.5" />
              New session
            </button>
          </div>
        </header>

        {/* Balanced 12-Col Bento Grid (activates at lg: so laptop widths stay compact) */}
        {/* Row 1: spend and the four headline tiles */}
        <div className="grid grid-cols-1 items-stretch gap-4 lg:grid-cols-12">
          <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-4 lg:col-span-5 xl:col-span-4">
              {/* Capacity Headline + Daemon Location */}
              <div className="flex items-start justify-between gap-2">
                <div>
                  <div className="text-label font-medium text-[var(--ink-muted)]">
                    Monthly capacity
                  </div>
                  <div className="mt-1 flex items-baseline gap-2">
                    <span className="font-display text-display font-semibold tracking-tight text-[var(--ink)] tabular-nums">
                      {remainingTokensK}k
                    </span>
                    <span className="text-label text-[var(--ink-muted)]">
                      tokens left
                    </span>
                  </div>
                </div>
              </div>

              {/* Integrated Interactive Spend Hard-Stop Bar */}
              <div className="mt-4 space-y-2">
                <div className="h-2 w-full overflow-hidden rounded-full bg-hatch-track">
                  <div
                    className={`h-full rounded-full bg-gradient-to-r ${spendBarGradient} transition-all duration-200`}
                    style={{ width: `${spendRatio}%` }}
                  />
                </div>

                <div className="flex items-center justify-between gap-2 text-label">
                  <span className="font-mono text-[var(--ink)] tabular-nums">
                    <span className="font-semibold">${totalSpentUsd.toFixed(2)}</span>
                    <span className="text-[var(--ink-muted)]">
                      {' '}
                      / ${settings.monthlySpendLimitUsd.toFixed(0)} · {spendRatio}%
                    </span>
                  </span>
                  <button
                    type="button"
                    onClick={() => setCapEditorOpen((v) => !v)}
                    aria-expanded={capEditorOpen}
                    className={`inline-flex items-center gap-1 rounded-ds-sm px-2 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                      capEditorOpen
                        ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                        : 'text-[var(--accent)] hover:bg-[var(--surface-subtle)]'
                    }`}
                  >
                    <SlidersHorizontal className="h-3 w-3" />
                    {capEditorOpen ? 'Done' : 'Adjust cap'}
                  </button>
                </div>

                {/* Inline Interactive Cap Editor Drawer */}
                {capEditorOpen ? (
                  <div className="mt-2 space-y-3 rounded-ds-md bg-[var(--surface-subtle)] p-3">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1">
                        {CAP_PRESETS.map((preset) => {
                          const active = settings.monthlySpendLimitUsd === preset;
                          return (
                            <button
                              key={preset}
                              type="button"
                              onClick={() => onUpdateSpendLimit(preset)}
                              className={`rounded-ds-sm px-2 py-1 font-mono text-mono-sm font-medium tabular-nums transition-colors ${
                                active
                                  ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                                  : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                              }`}
                            >
                              ${preset >= 1000 ? `${preset / 1000}k` : preset}
                            </button>
                          );
                        })}
                      </div>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => adjustCap(-50)}
                          aria-label="Decrease monthly cap by 50 dollars"
                          className="flex h-6 w-6 items-center justify-center rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:text-[var(--ink)]"
                        >
                          <Minus className="h-3 w-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => adjustCap(50)}
                          aria-label="Increase monthly cap by 50 dollars"
                          className="flex h-6 w-6 items-center justify-center rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:text-[var(--ink)]"
                        >
                          <Plus className="h-3 w-3" />
                        </button>
                      </div>
                    </div>

                    <input
                      type="range"
                      min={150}
                      max={1500}
                      step={50}
                      value={Math.min(1500, settings.monthlySpendLimitUsd)}
                      onChange={(e) => onUpdateSpendLimit(Number(e.target.value))}
                      aria-label="Monthly spend hard-stop limit"
                      className="h-1.5 w-full cursor-pointer accent-[var(--accent-bright)]"
                    />

                    <div className="flex items-center justify-between text-label text-[var(--ink-muted)]">
                      <span>Hard-stop pauses agents at 100%</span>
                      <button
                        type="button"
                        onClick={() => onNavigateView('settings', 'general')}
                        className="font-medium text-[var(--accent)] hover:underline"
                      >
                        Guardrails →
                      </button>
                    </div>
                  </div>
                ) : null}
              </div>
          </section>
          <div className="lg:col-span-7 xl:col-span-8">
            <div className="grid auto-rows-fr grid-cols-2 gap-3">
              {/* Signature Teal Hero KPI */}
              <button
                type="button"
                onClick={() => onNavigateView('metrics')}
                className="flex flex-col justify-between rounded-ds-lg bg-gradient-to-br from-[var(--accent)] to-[var(--accent)] p-4 text-left text-[var(--on-accent)] transition-transform duration-150 hover:-translate-y-0.5"
              >
                <div className="flex items-center justify-between text-label text-[var(--on-deep)]">
                  <span>Goals Met</span>
                  <ArrowUpRight className="h-3.5 w-3.5" />
                </div>
                <div className="mt-3">
                  <div className="font-display text-display font-semibold leading-none tabular-nums">
                    {healthzState.merged ? 20 : 19}
                  </div>
                  <div className="mt-1 text-label text-[var(--on-deep)] tabular-nums">
                    +24% · 128 jobs
                  </div>
                </div>
              </button>

              {/* Needs Approval */}
              <button
                type="button"
                onClick={
                  needsApproval
                    ? onJumpToApproval
                    : () => onNavigateView('sessions')
                }
                className={`flex flex-col justify-between rounded-ds-lg border p-4 text-left transition-colors ${
                  needsApproval
                    ? 'border-[var(--warn-border)] bg-[var(--warn-soft)] hover:brightness-95'
                    : 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'
                }`}
              >
                <div className="flex items-center justify-between text-label text-[var(--ink-muted)]">
                  <span
                    className={
                      needsApproval ? 'font-medium text-[var(--warn)]' : ''
                    }
                  >
                    Needs Approval
                  </span>
                  <AlertCircle
                    className={`h-3.5 w-3.5 ${
                      needsApproval
                        ? 'text-[var(--warn)]'
                        : 'text-[var(--ink-muted)]'
                    }`}
                  />
                </div>
                <div className="mt-3">
                  <div
                    className={`font-display text-display font-semibold leading-none tabular-nums ${
                      needsApproval ? 'text-[var(--warn)]' : 'text-[var(--ink)]'
                    }`}
                  >
                    {needsApproval ? 1 : 0}
                  </div>
                  <div className="mt-1 truncate text-label text-[var(--ink-secondary)]">
                    {needsApproval ? 'Kai · review now' : 'Zero blockers'}
                  </div>
                </div>
              </button>

              {/* Structured A2A Handoffs */}
              <button
                type="button"
                onClick={() => onNavigateView('agents')}
                className="flex flex-col justify-between rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-4 text-left transition-colors hover:border-[var(--border-strong)]"
              >
                <div className="flex items-center justify-between text-label text-[var(--ink-muted)]">
                  <span>A2A Handoffs</span>
                  <Network className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                </div>
                <div className="mt-3">
                  <div className="font-display text-display font-semibold leading-none text-[var(--ink)] tabular-nums">
                    {60 + a2aPackets.length}
                  </div>
                  <div className="mt-1 text-label text-[var(--ok)] tabular-nums">
                    100% org-routed
                  </div>
                </div>
              </button>

              {/* Active Agents with compact icon stack */}
              <button
                type="button"
                onClick={() => onNavigateView('agents')}
                className="flex flex-col justify-between rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-4 text-left transition-colors hover:border-[var(--border-strong)]"
              >
                <div className="flex items-center justify-between text-label text-[var(--ink-muted)]">
                  <span>Active Agents</span>
                  <div className="flex items-center -space-x-1">
                    {agents.slice(0, 4).map((ag) => (
                      <AgentIcon
                        key={ag.id}
                        agent={ag}
                        size="xs"
                        className="!h-4 !w-4 ring-1 ring-[var(--surface)]"
                      />
                    ))}
                  </div>
                </div>
                <div className="mt-3">
                  <div className="font-display text-display font-semibold leading-none text-[var(--ink)] tabular-nums">
                    {agents.length}
                  </div>
                  <div className="mt-1 text-label text-[var(--ink-secondary)] tabular-nums">
                    {spaces.reduce((sum, s) => sum + s.repos.length, 0)} repos ·
                    worktrees
                  </div>
                </div>
              </button>
            </div>
          </div>
        </div>

        {/* Row 2: throughput and agents beside spaces and tools */}
        <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-12">
          <div className="space-y-4 lg:col-span-7 xl:col-span-8">
            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-baseline gap-3">
                  <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                    Agent Throughput
                  </h2>
                  {activeBarData ? (
                    <span className="font-mono text-mono-sm text-[var(--accent)] tabular-nums">
                      {activeBarData.label} ·{' '}
                      {activeBarData.autonomous + activeBarData.review} jobs ·{' '}
                      {activeBarData.tokens} · {activeBarData.cost}
                    </span>
                  ) : (
                    <span className="text-label text-[var(--ink-muted)]">
                      Click or hover a month to inspect
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-3">
                  <div className="hidden sm:flex items-center gap-3 text-label text-[var(--ink-muted)]">
                    <span className="flex items-center gap-2">
                      <span className="h-2 w-2 rounded-ds-xs bg-hatch-teal" />
                      A2A Review
                    </span>
                    <span className="flex items-center gap-2">
                      <span className="h-2 w-2 rounded-ds-xs bg-[var(--primary)]" />
                      Autonomous
                    </span>
                  </div>

                  <div
                    role="group"
                    aria-label="Chart metric"
                    className="flex items-center gap-1 rounded-full border border-[var(--line)] bg-[var(--surface-subtle)] p-1"
                  >
                    {(['jobs', 'tokens'] as const).map((m) => (
                      <button
                        key={m}
                        type="button"
                        aria-pressed={chartMode === m}
                        onClick={() => setChartMode(m)}
                        style={chartMode === m ? { boxShadow: 'var(--shadow-frame)' } : undefined}
                        className={`h-6 rounded-full px-3 text-label font-medium transition-colors ${
                          chartMode === m
                            ? 'bg-[var(--surface)] text-[var(--ink)]'
                            : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                        }`}
                      >
                        {m === 'jobs' ? 'Jobs' : 'Tokens'}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              <div className="mt-4 grid grid-cols-[26px_1fr] gap-2">
                <div className="flex h-32 flex-col justify-between text-right font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                  {chartMode === 'jobs' ? (
                    <>
                      <span>50</span>
                      <span>35</span>
                      <span>20</span>
                      <span>0</span>
                    </>
                  ) : (
                    <>
                      <span>120k</span>
                      <span>80k</span>
                      <span>40k</span>
                      <span>0</span>
                    </>
                  )}
                </div>
                <div className="flex h-32 items-end justify-between gap-2 border-b border-[var(--border-subtle)] px-2 pb-1">
                  {HOME_CHART_SERIES.map((bar) => {
                    const isFocused = activeBarLabel === bar.label;
                    const tokenNum = parseFloat(bar.tokens);
                    const autoPct =
                      chartMode === 'jobs'
                        ? (bar.autonomous / 50) * 100
                        : Math.min(62, (tokenNum / 120) * 58);
                    const revPct =
                      chartMode === 'jobs'
                        ? (bar.review / 50) * 100
                        : Math.min(34, (tokenNum / 120) * 34);

                    return (
                      <button
                        key={bar.label}
                        type="button"
                        onMouseEnter={() => setHoveredBar(bar.label)}
                        onMouseLeave={() => setHoveredBar(null)}
                        onClick={() =>
                          setPinnedBar((prev) =>
                            prev === bar.label ? null : bar.label
                          )
                        }
                        aria-label={`${bar.label}: ${bar.autonomous + bar.review} jobs, ${bar.tokens} tokens, ${bar.cost}`}
                        className="relative flex h-full flex-1 flex-col items-center justify-end gap-1 focus:outline-none"
                      >
                        <div
                          className="w-full max-w-8 rounded-ds-xs bg-hatch-teal transition-opacity"
                          style={{
                            height: `${revPct}%`,
                            opacity: activeBarLabel && !isFocused ? 0.45 : 1,
                          }}
                        />
                        <div
                          className="w-full max-w-8 rounded-ds-xs bg-[var(--primary)] transition-opacity dark:bg-[var(--primary)]"
                          style={{
                            height: `${autoPct}%`,
                            opacity: activeBarLabel && !isFocused ? 0.45 : 1,
                          }}
                        />
                      </button>
                    );
                  })}
                </div>
                <div />
                <div className="flex justify-between px-2 text-center text-label text-[var(--ink-muted)]">
                  {HOME_CHART_SERIES.map((bar) => (
                    <span
                      key={bar.label}
                      className={`flex-1 ${
                        activeBarLabel === bar.label
                          ? 'font-semibold text-[var(--ink)]'
                          : ''
                      }`}
                    >
                      {bar.label}
                    </span>
                  ))}
                </div>
              </div>
            </section>

            <MetricsView agents={agents} embedded />
          </div>
          <div className="space-y-4 lg:col-span-5 xl:col-span-4">
            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-4">
              <div>
                <div className="mb-2 flex items-center justify-between text-label">
                  <span className="font-medium text-[var(--ink)]">
                    Spaces{' '}
                    <span className="font-normal text-[var(--ink-muted)]">
                      · {spaces.length}
                    </span>
                  </span>
                  <div className="flex items-center gap-3">
                    {spaceFilterId ? (
                      <button
                        type="button"
                        onClick={() => setSpaceFilterId(null)}
                        className="text-label font-medium text-[var(--ink-muted)] hover:text-[var(--ink)]"
                      >
                        Clear filter
                      </button>
                    ) : null}
                    <button
                      type="button"
                      onClick={() => onOpenAddSpace('payments')}
                      className="text-label font-medium text-[var(--accent)] hover:underline whitespace-nowrap"
                    >
                      + Connect repo
                    </button>
                  </div>
                </div>

                <div className="divide-y divide-[var(--border-subtle)]">
                  {spaces.map((sp) => {
                    const isFiltered = spaceFilterId === sp.id;
                    const pct = Math.min(
                      100,
                      Math.round((sp.spentUsd / Math.max(1, sp.budgetLimitUsd)) * 100)
                    );
                    const spaceSessionCount = sessions.filter(
                      (s) => s.spaceId === sp.id
                    ).length;

                    return (
                      <div
                        key={sp.id}
                        className={`group -mx-2 flex items-center justify-between gap-2 rounded-ds-md px-2 py-2 transition-colors ${
                          isFiltered
                            ? 'bg-[var(--accent-soft)]'
                            : 'hover:bg-[var(--surface-subtle)]'
                        }`}
                      >
                        {/* Click left area to filter Recent Activities by Space */}
                        <button
                          type="button"
                          onClick={() =>
                            setSpaceFilterId((prev) =>
                              prev === sp.id ? null : sp.id
                            )
                          }
                          title={
                            isFiltered
                              ? `Clear ${sp.name} filter`
                              : `Filter activity by ${sp.name}`
                          }
                          className="flex min-w-0 flex-1 items-center gap-3 text-left"
                        >
                          <span
                            className="font-display flex h-6 w-6 shrink-0 items-center justify-center rounded-ds-sm text-label font-semibold text-[var(--on-accent)]"
                            style={{ backgroundColor: sp.color }}
                          >
                            {sp.icon}
                          </span>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="truncate text-label font-semibold text-[var(--ink)]">
                                {sp.name}
                              </span>
                              <span
                                className={`text-label font-medium ${
                                  sp.active
                                    ? 'text-[var(--ok)]'
                                    : 'text-[var(--ink-muted)]'
                                }`}
                              >
                                {sp.active ? 'Active' : 'Idle'}
                              </span>
                            </div>
                            <div className="text-label text-[var(--ink-muted)] tabular-nums">
                              {sp.repos.length}{' '}
                              {sp.repos.length === 1 ? 'repo' : 'repos'} ·{' '}
                              {spaceSessionCount} chats
                            </div>
                          </div>
                        </button>

                        {/* Spend mini-bar + quick interactive actions */}
                        <div className="flex items-center gap-2 shrink-0">
                          <div className="hidden sm:flex flex-col items-end gap-1">
                            <span className="font-mono text-mono-sm font-medium text-[var(--ink)] tabular-nums">
                              ${sp.spentUsd.toFixed(0)}
                              <span className="font-normal text-[var(--ink-muted)]">
                                /${sp.budgetLimitUsd}
                              </span>
                            </span>
                            <div className="h-1 w-12 overflow-hidden rounded-full bg-[var(--border-subtle)]">
                              <div
                                className="h-full rounded-full bg-[var(--accent-bright)] dark:bg-[var(--accent-bright)]"
                                style={{ width: `${pct}%` }}
                              />
                            </div>
                          </div>

                          <div className="flex items-center gap-1">
                            <button
                              type="button"
                              onClick={() =>
                                onNewSession({
                                  spaceId: sp.id,
                                  repoName: sp.repos[0]?.name,
                                  branch: sp.repos[0]?.defaultBranch,
                                })
                              }
                              title={`New session in ${sp.name}`}
                              aria-label={`New session in ${sp.name}`}
                              className="flex h-6 w-6 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface)] hover:text-[var(--accent)]"
                            >
                              <Plus className="h-3.5 w-3.5" />
                            </button>
                            <button
                              type="button"
                              onClick={() => openSpaceLatestSession(sp)}
                              title={`Open ${sp.name} in workbench`}
                              aria-label={`Open ${sp.name} in workbench`}
                              className="flex h-6 w-6 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface)] hover:text-[var(--ink)]"
                            >
                              <ArrowUpRight className="h-3.5 w-3.5" />
                            </button>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </section>

            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-4">
              <div className="flex items-center justify-between gap-2">
                <div
                  role="tablist"
                  aria-label="MCP servers and plugin skills"
                  className="flex items-center rounded-ds-md bg-[var(--surface-subtle)] p-1"
                >
                  <button
                    type="button"
                    role="tab"
                    aria-selected={dockTab === 'mcp'}
                    onClick={() => setDockTab('mcp')}
                    className={`flex items-center gap-2 rounded-ds-sm px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                      dockTab === 'mcp'
                        ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                        : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                    }`}
                  >
                    <Plug className="h-3 w-3 text-[var(--accent)]" />
                    MCP
                    <span className="font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                      {connectedMcpCount}/{mcpServers.length}
                    </span>
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={dockTab === 'skills'}
                    onClick={() => setDockTab('skills')}
                    className={`flex items-center gap-2 rounded-ds-sm px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                      dockTab === 'skills'
                        ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                        : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                    }`}
                  >
                    <Sparkles className="h-3 w-3 text-[var(--accent)]" />
                    Skills
                    <span className="font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                      {activeSkillsCount}/{skills.length}
                    </span>
                  </button>
                </div>

                <button
                  type="button"
                  onClick={() =>
                    onNavigateView('settings', dockTab === 'mcp' ? 'mcp' : 'skills')
                  }
                  className="text-label font-medium text-[var(--accent)] hover:underline whitespace-nowrap"
                >
                  Manage →
                </button>
              </div>

              {dockTab === 'mcp' ? (
                <div className="mt-3 divide-y divide-[var(--border-subtle)]">
                  {mcpServers.map((srv) => {
                    const isOn = srv.enabled && srv.status === 'connected';
                    return (
                      <div
                        key={srv.id}
                        className="flex items-center justify-between gap-2 py-2 first:pt-1 last:pb-0"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <span className="truncate text-label font-medium text-[var(--ink)]">
                              {srv.name}
                            </span>
                            <span className="font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                              {isOn ? `${srv.latencyMs}ms` : 'Paused'}
                            </span>
                          </div>
                          <div className="truncate text-label text-[var(--ink-muted)]">
                            {srv.tools.slice(0, 3).join(' · ')}
                          </div>
                        </div>

                        <button
                          type="button"
                          role="switch"
                          aria-checked={srv.enabled}
                          aria-label={`Toggle ${srv.name} MCP server`}
                          onClick={() => onToggleMcp(srv.id)}
                          className={`relative inline-flex h-4.5 w-8 shrink-0 items-center rounded-full transition-colors ${
                            srv.enabled
                              ? 'bg-[var(--accent-bright)] dark:bg-[var(--accent)]'
                              : 'bg-[var(--line-strong)] dark:bg-[var(--line-strong)]'
                          }`}
                        >
                          <span
                            className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--surface)] shadow-[var(--shadow-frame)] transition-transform ${
                              srv.enabled ? 'translate-x-4' : 'translate-x-0.5'
                            }`}
                          />
                        </button>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div className="mt-3 divide-y divide-[var(--border-subtle)]">
                  {skills.map((sk) => (
                    <div
                      key={sk.id}
                      className="flex items-center justify-between gap-2 py-2 first:pt-1 last:pb-0"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="truncate text-label font-medium text-[var(--ink)]">
                            {sk.name}
                          </span>
                          <span className="font-mono text-mono-sm text-[var(--ink-muted)]">
                            {sk.trigger}
                          </span>
                        </div>
                        <div className="mt-1 flex items-center gap-2 text-label text-[var(--ink-muted)]">
                          <span>{sk.category}</span>
                          {sk.assignedAgentIds.length > 0 ? (
                            <>
                              <span aria-hidden="true">·</span>
                              <span className="inline-flex items-center gap-1">
                                {sk.assignedAgentIds.slice(0, 3).map((aid) => (
                                  <AgentIcon
                                    key={aid}
                                    agent={agentById(aid)}
                                    size="xs"
                                    className="!h-4 !w-4"
                                  />
                                ))}
                              </span>
                            </>
                          ) : null}
                        </div>
                      </div>

                      <button
                        type="button"
                        role="switch"
                        aria-checked={sk.enabled}
                        aria-label={`Toggle ${sk.name} skill`}
                        onClick={() => onToggleSkill(sk.id)}
                        className={`relative inline-flex h-4.5 w-8 shrink-0 items-center rounded-full transition-colors ${
                          sk.enabled
                            ? 'bg-[var(--accent-bright)] dark:bg-[var(--accent)]'
                            : 'bg-[var(--line-strong)] dark:bg-[var(--line-strong)]'
                        }`}
                      >
                        <span
                          className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--surface)] shadow-[var(--shadow-frame)] transition-transform ${
                            sk.enabled ? 'translate-x-4' : 'translate-x-0.5'
                          }`}
                        />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>
        </div>

        {/* Row 3: recent activity across every space */}
            <section className="overflow-hidden rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)]">
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-4 py-3">
                <div className="flex items-center gap-2">
                  <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                    Recent Agent Activities
                  </h2>
                  {activeSpaceFilter ? (
                    <button
                      type="button"
                      onClick={() => setSpaceFilterId(null)}
                      className="inline-flex items-center gap-1 rounded-ds-sm bg-[var(--accent-soft)] px-2 py-1 text-label font-medium text-[var(--accent)] hover:brightness-95"
                    >
                      {activeSpaceFilter.name}
                      <X className="h-3 w-3" />
                    </button>
                  ) : null}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <div className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-1">
                    <Search className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                    <input
                      type="text"
                      value={searchQuery}
                      onChange={(e) => setSearchQuery(e.target.value)}
                      placeholder="Search runs, spaces…"
                      className="w-36 bg-transparent text-label text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
                    />
                  </div>

                  <div
                    role="tablist"
                    aria-label="Filter activities"
                    className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-1"
                  >
                    {(
                      ['all', 'Needs approval', 'In Progress', 'Completed'] as const
                    ).map((st) => (
                      <button
                        key={st}
                        type="button"
                        role="tab"
                        aria-selected={statusFilter === st}
                        onClick={() => setStatusFilter(st)}
                        className={`rounded-ds-sm px-2 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                          statusFilter === st
                            ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                            : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                        }`}
                      >
                        {st === 'all' ? 'All' : st}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              <div className="overflow-x-auto">
                <table className="w-full border-collapse text-left text-label">
                  <thead>
                    <tr className="border-b border-[var(--border-subtle)] text-label text-[var(--ink-muted)]">
                      <th className="w-9 px-4 py-2 font-medium">
                        <span className="sr-only">Select</span>
                      </th>
                      <th className="px-3 py-2 font-medium">Run ID</th>
                      <th className="px-3 py-2 font-medium">Activity</th>
                      <th className="px-3 py-2 font-medium">Owner</th>
                      <th className="px-3 py-2 text-right font-medium">Cost</th>
                      <th className="px-3 py-2 font-medium">Status</th>
                      <th className="px-4 py-2 text-right font-medium">Time</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-[var(--border-subtle)]">
                    {filteredActivities.length === 0 ? (
                      <tr>
                        <td
                          colSpan={7}
                          className="px-4 py-8 text-center text-label text-[var(--ink-muted)]"
                        >
                          No matching agent runs found.
                          {spaceFilterId ? (
                            <button
                              type="button"
                              onClick={() => setSpaceFilterId(null)}
                              className="ml-2 font-medium text-[var(--accent)] hover:underline"
                            >
                              Show all spaces
                            </button>
                          ) : null}
                        </td>
                      </tr>
                    ) : (
                      visibleActivities.map((act) => {
                        const ag = agentById(act.agentId);
                        const checked = !!selectedRows[act.id];
                        return (
                          <tr
                            key={act.id}
                            onClick={() => {
                              if (act.targetSessionId)
                                onOpenSession(act.targetSessionId);
                              else if (act.targetView)
                                onNavigateView(act.targetView);
                            }}
                            className="cursor-pointer transition-colors hover:bg-[var(--surface-subtle)]"
                          >
                            <td
                              className="px-4 py-3"
                              onClick={(e) => e.stopPropagation()}
                            >
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() => toggleRow(act.id)}
                                aria-label={`Select ${act.runCode}`}
                                className="h-3.5 w-3.5 accent-[var(--accent-bright)]"
                              />
                            </td>
                            <td className="px-3 py-3 font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums whitespace-nowrap">
                              {act.runCode}
                            </td>
                            <td className="px-3 py-3">
                              <div className="font-medium text-[var(--ink)]">
                                {act.title}
                              </div>
                              <div className="flex items-center gap-1 text-label text-[var(--ink-muted)]">
                                <FolderGit2 className="h-3 w-3" />
                                {act.spaceName}
                              </div>
                            </td>
                            <td className="px-3 py-3 whitespace-nowrap">
                              <div className="flex items-center gap-2">
                                <AgentIcon agent={ag} size="xs" />
                                <span className="text-[var(--ink-secondary)]">
                                  {ag.name}
                                </span>
                              </div>
                            </td>
                            <td className="px-3 py-3 text-right font-mono text-[var(--ink)] tabular-nums whitespace-nowrap">
                              {act.costUsd}{' '}
                              <span className="text-label text-[var(--ink-muted)]">
                                ({act.tokens})
                              </span>
                            </td>
                            <td className="px-3 py-3 whitespace-nowrap">
                              <span
                                className={`font-medium ${
                                  act.status === 'Completed'
                                    ? 'text-[var(--ok)]'
                                    : act.status === 'Needs approval'
                                      ? 'text-[var(--warn)]'
                                      : act.status === 'In Progress'
                                        ? 'text-[var(--accent)]'
                                        : 'text-[var(--ink-secondary)]'
                                }`}
                              >
                                {act.status}
                              </span>
                            </td>
                            <td className="px-4 py-3 text-right font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums whitespace-nowrap">
                              {act.date}
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>
              {lastActivityPage > 0 && <footer aria-label="Activity pagination"
                className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] px-4 py-2 text-label text-[var(--ink-muted)]">
                <span aria-live="polite">{pageStart + 1}–{pageStart + visibleActivities.length} of {filteredActivities.length}</span>
                <div className="flex gap-2">
                  <button type="button" className="rounded-ds-sm bg-[var(--surface-hover)] px-3 py-1 disabled:opacity-50"
                    disabled={page === 0} onClick={() => setActivityPage(page - 1)}>Previous page</button>
                  <button type="button" className="rounded-ds-sm bg-[var(--surface-hover)] px-3 py-1 disabled:opacity-50"
                    disabled={page === lastActivityPage} onClick={() => setActivityPage(page + 1)}>Next page</button>
                </div>
              </footer>}
            </section>
      </div>
    </main>
  );
}
