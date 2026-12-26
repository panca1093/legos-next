import { Loader2, ShieldAlert, UserCheck } from 'lucide-react';
import { type AgentSettingsTarget } from './AgentSettings';
import { AgentIcon } from './AgentIcon';
import { avatarTone, getRuntimeStatus, hasBudgetCap, usdAmount, type Agent, type Engine, type Packet } from './agentDisplay';

type Props = {
  agents: Agent[];
  engines: Engine[];
  topTierAgents: Agent[];
  packets: Packet[];
  selectedNodeId: string;
  setSelectedNodeId: (id: string) => void;
  onOpenAgent: (agent: Agent, target?: AgentSettingsTarget, archived?: boolean, trigger?: HTMLElement) => void;
};

export function OrgChart({ agents, engines, topTierAgents, packets, selectedNodeId, setSelectedNodeId, onOpenAgent }: Props) {
  const engineById = (id?: string | null) => engines.find((e) => e.id === id);
  const directReportsOf = (managerId: string) =>
    agents.filter((a) => a.reports_to === managerId);
  const workingCount = agents.filter((a) => a.status === 'working').length;
  const awaitingHumanCount = packets.filter(
    (p) => p.to?.kind === 'human' && p.status === 'awaiting'
  ).length;

  const renderAgentSubtree = (agent: Agent, depth: number) => {
    const id = agent.id || '';
    const st = getRuntimeStatus(agent);
    const eng = engineById(agent.engine_id);
    const reports = directReportsOf(id);
    const capped = hasBudgetCap(agent.budget_monthly_usd);
    const cap = usdAmount(agent.budget_monthly_usd);
    const spent = usdAmount(agent.spend?.month?.cost);
    const spendPct = capped
      ? cap === 0
        ? 100
        : Math.min(100, Math.round((spent / cap) * 100))
      : 0;
    const isSelected = selectedNodeId === id;
    const isTop = depth === 0;

    return (
      <div key={id} className="flex w-full flex-col items-center">
        <div
          className={`w-full p-4 transition-colors ${
            isTop ? 'max-w-md rounded-ds-lg' : 'rounded-ds-md'
          } border ${
            isSelected
              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
              : isTop
                ? 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'
                : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)] hover:border-[var(--border-strong)]'
          }`}
        >
          <button
            type="button"
            aria-pressed={isSelected}
            onClick={() => setSelectedNodeId(isSelected ? 'all' : id)}
            className="w-full text-left"
          >
            <div className="flex items-start justify-between gap-2">
              <div className="flex items-center gap-3 min-w-0">
                {agent.character ? <AgentIcon agent={agent} size="md" /> : <span
                  className={`flex shrink-0 items-center justify-center font-semibold ${avatarTone(agents, agent)} ${
                    isTop ? 'h-10 w-10 rounded-ds-md text-body' : 'h-8 w-8 rounded-ds-md text-label'
                  }`}
                >
                  {(agent.name || '?')[0]?.toUpperCase()}
                </span>}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-heading text-[var(--ink)]">
                      {agent.name}
                    </span>
                    {isTop && agent.title ? (
                      <span className="truncate text-label text-[var(--ink-muted)]">
                        {agent.title}
                      </span>
                    ) : null}
                  </div>
                  <div className="truncate text-label text-[var(--ink-muted)]">
                    {!isTop && agent.title ? `${agent.title} · ` : ''}
                    {eng?.name || agent.engine_id || 'Engine'}
                  </div>
                </div>
              </div>
              <span className={`flex shrink-0 items-center gap-1 text-label font-medium ${st.tone}`}>
                {st.spin ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
                {st.label}
              </span>
            </div>

            <div className="mt-3 flex items-center justify-between text-label text-[var(--ink-secondary)]">
              <span>Monthly cap</span>
              <span className="font-mono tabular-nums">
                {capped ? `$${spent.toFixed(0)} / $${cap}` : `$${spent.toFixed(2)} · No cap`}
              </span>
            </div>
            <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[var(--surface-hover)]">
              <div
                className="h-full rounded-full bg-[var(--accent)]"
                style={{ width: `${spendPct}%` }}
              />
            </div>
          </button>

          <div className="mt-3 flex items-center justify-between border-t border-[var(--border-subtle)] pt-2">
            <button
              type="button"
              onClick={() => onOpenAgent(agent)}
              className="text-label font-medium text-[var(--accent)] hover:underline"
            >
              Open
            </button>
            <button
              type="button"
              onClick={event => onOpenAgent(agent, 'overview', false, event.currentTarget)}
              className="text-label text-[var(--ink-muted)] hover:text-[var(--ink)]"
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
                className={`grid grid-cols-1 gap-4 ${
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
    <section className="home-card xl:col-span-7">
      <div className="mb-6 flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-heading text-[var(--ink)]">
            Reporting hierarchy
          </h2>
          <p className="text-label text-[var(--ink-muted)]">
            Click any node to filter its A2A envelopes, budget cap, and delegation paths.
          </p>
        </div>
        <span className="text-label text-[var(--ink-muted)] tabular-nums">
          {workingCount} working · {awaitingHumanCount} awaiting board
        </span>
      </div>

      <div className="flex flex-col items-center">
        {/* Tier 0: Human Board */}
        <button
          type="button"
          aria-pressed={selectedNodeId === 'human'}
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
              <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-ds-md bg-[var(--primary)] text-label font-semibold text-[var(--on-primary)]">
                YOU
              </span>
              <div>
                <div className="text-heading text-[var(--ink)]">
                  Human Board
                </div>
                <div className="text-label text-[var(--ink-muted)]">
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
          <p className="mt-6 text-label text-[var(--ink-muted)]">
            No agents hired yet. Click Hire agent to build your reporting hierarchy.
          </p>
        )}
      </div>

      <div className="mt-6 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-subtle)] pt-4 text-label text-[var(--ink-muted)]">
        <div className="flex items-center gap-2">
          <ShieldAlert className="h-4 w-4 shrink-0 text-[var(--accent)]" />
          <span>
            Delegation flows top-down. Escalations walk one hop at a time along reports_to until resolved or answered by you.
          </span>
        </div>
      </div>
    </section>
  );
}
