import { useMemo, useState } from 'react';
import { ArrowUpDown } from 'lucide-react';
import { ENGINES, METRICS_BY_RANGE } from '../data/initialData';
import type { AgentProfile, MetricsRange } from '../types/studio';
import { AgentFigure } from './AgentFigure';

interface MetricsViewProps {
  agents: AgentProfile[];
  /** Rendered inside Home: no page wrapper, no goals-met tile (Home already shows it). */
  embedded?: boolean;
}

type SortKey = 'jobs' | 'errors' | 'name';

export function MetricsView({ agents, embedded = false }: MetricsViewProps) {
  const [range, setRange] = useState<MetricsRange>('7d');
  const [hoveredAgent, setHoveredAgent] = useState<string | null>(null);
  const [sortKey, setSortKey] = useState<SortKey>('jobs');
  const [sortAsc, setSortAsc] = useState(false);

  const data = METRICS_BY_RANGE[range];
  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];

  const sortedRows = useMemo(() => {
    const rows = data.rows.map((r) => ({
      ...r,
      agent: agentById(r.agentId),
    }));
    rows.sort((a, b) => {
      let cmp = 0;
      if (sortKey === 'jobs') cmp = a.jobs - b.jobs;
      else if (sortKey === 'errors') cmp = a.errors - b.errors;
      else cmp = a.agent.name.localeCompare(b.agent.name);
      return sortAsc ? cmp : -cmp;
    });
    return rows;
  }, [data.rows, sortKey, sortAsc, agents]);

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) setSortAsc((v) => !v);
    else {
      setSortKey(key);
      setSortAsc(false);
    }
  };

  return (
    <Wrapper embedded={embedded}>
        {embedded ? null : (
<>
        {/* Header + Range Segmented Control */}
        <div className="flex flex-wrap items-end justify-between gap-4 border-b border-[var(--border-subtle)] pb-5">
          <div>
            <h2 className="font-display text-title font-semibold tracking-tight text-[var(--ink)]">
              Performance & latency
            </h2>
            <p className="mt-1 text-body text-[var(--ink-secondary)]">
              How your agents and engines spend time, and how long they wait on human approvals.
            </p>
          </div>

          <div
            role="tablist"
            aria-label="Metrics time range"
            className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1"
          >
            {(
              [
                ['7d', '7 days'],
                ['24h', '24 hours'],
                ['1h', '1 hour'],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={range === id}
                onClick={() => setRange(id)}
                className={`rounded-ds-sm px-3 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                  range === id
                    ? 'bg-[var(--primary)] text-[var(--on-primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Top 4 KPI strip */}
        <div className={`grid grid-cols-1 gap-4 sm:grid-cols-2 ${embedded ? 'lg:grid-cols-3' : 'lg:grid-cols-4'}`}>
          {embedded ? null : (
          <div className="rounded-ds-md bg-[var(--accent)] p-5 text-[var(--on-accent)] dark:bg-[var(--accent-bright)]">
            <div className="text-label text-[var(--on-deep)]">Goals met</div>
            <div className="font-display mt-1 text-display font-semibold tabular-nums">
              {data.goalsMet}
            </div>
            <div className="mt-2 text-label text-[var(--on-deep)] tabular-nums">
              {data.goalsDelta} · {data.jobsCount} jobs
            </div>
          </div>
          )}

          {data.kpis.map((kpi) => (
            <div
              key={kpi.label}
              className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-5"
            >
              <div className="text-label text-[var(--ink-muted)]">{kpi.label}</div>
              <div className="font-mono mt-1 text-display font-semibold text-[var(--ink)] tabular-nums">
                {kpi.value}
              </div>
              <div
                className={`mt-2 text-label ${
                  kpi.tone === 'ok'
                    ? 'text-[var(--ok)]'
                    : kpi.tone === 'warn'
                      ? 'text-[var(--warn)]'
                      : 'text-[var(--ink-muted)]'
                }`}
              >
                {kpi.note}
              </div>
            </div>
          ))}
        </div>

        {/* Chart + Hop Breakdown */}
        <div className="grid grid-cols-1 gap-5 lg:grid-cols-12">
          {/* Grouped Bar Chart */}
          <section className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-5 lg:col-span-7">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                Time to first token by agent
              </h2>
              <div className="flex items-center gap-4 text-label text-[var(--ink-muted)]">
                <span className="flex items-center gap-2">
                  <span className="h-2.5 w-2.5 rounded-ds-xs bg-[var(--primary)]" />
                  p50
                </span>
                <span className="flex items-center gap-2">
                  <span className="h-2.5 w-2.5 rounded-ds-xs bg-[var(--accent-bright)] dark:bg-[var(--accent-bright)]" />
                  p95
                </span>
              </div>
            </div>

            <div className="mt-5 grid grid-cols-[36px_1fr] gap-3">
              {/* Y-axis */}
              <div className="flex h-52 flex-col justify-between text-right font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                <span>6s</span>
                <span>4s</span>
                <span>2s</span>
                <span>0</span>
              </div>

              {/* Bars */}
              <div className="relative flex h-52 items-end justify-around border-b border-[var(--border-strong)] px-4">
                {/* Horizontal gridlines */}
                <div className="pointer-events-none absolute inset-0 flex flex-col justify-between">
                  <div className="border-t border-dashed border-[var(--border-subtle)]" />
                  <div className="border-t border-dashed border-[var(--border-subtle)]" />
                  <div className="border-t border-dashed border-[var(--border-subtle)]" />
                  <div />
                </div>

                {data.bars.map((bar) => {
                  const ag = agentById(bar.agentId);
                  const isHover = hoveredAgent === bar.agentId;
                  return (
                    <div
                      key={bar.agentId}
                      onMouseEnter={() => setHoveredAgent(bar.agentId)}
                      onMouseLeave={() => setHoveredAgent(null)}
                      className="relative z-10 flex h-full items-end gap-2 px-2"
                    >
                      {isHover ? (
                        <div className="pointer-events-none absolute -top-9 left-1/2 -translate-x-1/2 whitespace-nowrap rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface)] px-2 py-1 font-mono text-mono-sm text-[var(--ink)] shadow-[var(--shadow-frame)] tabular-nums">
                          p50 {bar.p50.toFixed(1)}s · p95 {bar.p95.toFixed(1)}s
                        </div>
                      ) : null}
                      <div
                        className="w-6 rounded-t-ds-xs bg-[var(--primary)] transition-opacity dark:bg-[var(--primary)]"
                        style={{
                          height: `${(bar.p50 / 6) * 100}%`,
                          opacity: hoveredAgent && !isHover ? 0.45 : 1,
                        }}
                      />
                      <div
                        className="w-6 rounded-t-ds-xs bg-[var(--accent-bright)] transition-opacity dark:bg-[var(--accent-bright)]"
                        style={{
                          height: `${(bar.p95 / 6) * 100}%`,
                          opacity: hoveredAgent && !isHover ? 0.45 : 1,
                        }}
                      />
                    </div>
                  );
                })}
              </div>

              <div />
              <div className="flex justify-around px-4 text-center text-label">
                {data.bars.map((bar) => {
                  const ag = agentById(bar.agentId);
                  const eng = ENGINES[ag.engine];
                  return (
                    <div key={bar.agentId} className="space-y-1">
                      <div className="font-medium text-[var(--ink)]">{ag.name}</div>
                      <div className="font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                        {eng.name} · {bar.p95.toFixed(1)}s
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </section>

          {/* 5-Hop Latency Breakdown */}
          <section className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-5 lg:col-span-5">
            <h2 className="font-display text-body font-semibold text-[var(--ink)]">
              Where a message spends its time · p95
            </h2>
            <div className="mt-3 divide-y divide-[var(--border-subtle)]">
              {data.hops.map((hop) => (
                <div
                  key={hop.n}
                  className="flex items-center gap-3 py-3 text-label"
                >
                  <span className="font-mono text-[var(--ink-muted)] tabular-nums">
                    {hop.n}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="font-medium text-[var(--ink)]">{hop.label}</div>
                    <div className="text-label text-[var(--ink-muted)]">
                      {hop.note}
                    </div>
                  </div>
                  <span
                    className={`font-mono text-body font-semibold tabular-nums ${
                      hop.warn ? 'text-[var(--warn)]' : 'text-[var(--ink)]'
                    }`}
                  >
                    {hop.value}
                  </span>
                </div>
              ))}
            </div>
          </section>
        </div>

</>
        )}

        {/* Sortable Agent Performance Table */}
        <section className="overflow-hidden rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)]">
          <div className="border-b border-[var(--border-subtle)] px-5 py-3">
            <h2 className="font-display text-body font-semibold text-[var(--ink)]">
              Performance by agent
            </h2>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left text-label">
              <thead>
                <tr className="border-b border-[var(--border-subtle)] text-[var(--ink-muted)]">
                  <th className="px-5 py-3 font-medium">
                    <button
                      type="button"
                      onClick={() => toggleSort('name')}
                      className="flex h-6 items-center rounded-ds-xs gap-1 hover:text-[var(--ink)]"
                    >
                      Agent
                      <ArrowUpDown className="h-3 w-3" />
                    </button>
                  </th>
                  <th className="px-4 py-3 font-medium">Engine</th>
                  <th className="px-4 py-3 text-right font-medium">
                    <button
                      type="button"
                      onClick={() => toggleSort('jobs')}
                      className="ml-auto flex h-6 items-center rounded-ds-xs gap-1 hover:text-[var(--ink)]"
                    >
                      Jobs
                      <ArrowUpDown className="h-3 w-3" />
                    </button>
                  </th>
                  <th className="px-4 py-3 text-right font-medium">Success</th>
                  <th className="px-4 py-3 text-right font-medium">Turn p95</th>
                  <th className="px-4 py-3 text-right font-medium">Waited on you</th>
                  <th className="px-4 py-3 text-right font-medium">
                    <button
                      type="button"
                      onClick={() => toggleSort('errors')}
                      className="ml-auto flex h-6 items-center rounded-ds-xs gap-1 hover:text-[var(--ink)]"
                    >
                      Errors
                      <ArrowUpDown className="h-3 w-3" />
                    </button>
                  </th>
                  <th className="px-5 py-3 font-medium">Health</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border-subtle)]">
                {sortedRows.map((row) => {
                  const eng = ENGINES[row.agent.engine];
                  return (
                    <tr
                      key={row.agentId}
                      className="transition-colors hover:bg-[var(--surface-subtle)]"
                    >
                      <td className="px-5 py-3">
                        <div className="flex items-center gap-3">
                          <span className="flex h-6 w-6 shrink-0 overflow-hidden rounded-ds-xs bg-[var(--surface-2)]">
                            <AgentFigure outfit={row.agent.character} still className="h-full w-full" />
                          </span>
                          <span className="font-medium text-[var(--ink)]">
                            {row.agent.name}
                          </span>
                        </div>
                      </td>
                      <td className="px-4 py-3 text-[var(--ink-secondary)]">
                        {eng.name}
                      </td>
                      <td className="px-4 py-3 text-right font-mono text-[var(--ink)] tabular-nums">
                        {row.jobs}
                      </td>
                      <td className="px-4 py-3 text-right font-mono text-[var(--ink)] tabular-nums">
                        {row.success}
                      </td>
                      <td className="px-4 py-3 text-right font-mono text-[var(--ink)] tabular-nums">
                        {row.turnP95}
                      </td>
                      <td className="px-4 py-3 text-right font-mono text-[var(--ink)] tabular-nums">
                        {row.waited}
                      </td>
                      <td className="px-4 py-3 text-right font-mono text-[var(--ink)] tabular-nums">
                        {row.errors}
                      </td>
                      <td className="px-5 py-3">
                        <span
                          className={`font-medium ${
                            row.healthy ? 'text-[var(--ok)]' : 'text-[var(--warn)]'
                          }`}
                        >
                          {row.health}
                        </span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </section>
    </Wrapper>
  );
}

function Wrapper({ embedded, children }: { embedded: boolean; children: React.ReactNode }) {
  return embedded ? (
    <div aria-label="Performance">{children}</div>
  ) : (
    <main className="flex-1 overflow-y-auto bg-[var(--canvas)] px-8 py-8">
      <div className="mx-auto max-w-6xl space-y-6">{children}</div>
    </main>
  );
}
