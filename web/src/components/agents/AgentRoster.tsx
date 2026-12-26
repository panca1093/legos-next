import { Loader2, Plus } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';
import { type AgentSettingsTarget } from './AgentSettings';
import { AgentIcon } from './AgentIcon';
import { type Schema } from '../../lib/client';
import { avatarTone, formatMs, getRuntimeStatus, hasBudgetCap, usdAmount, type Agent, type AgentStats, type Engine } from './agentDisplay';

type Props = {
  agents: Agent[];
  engines: Engine[];
  statsById: Record<string, AgentStats>;
  entityLabel: (party?: Schema['PacketParty'] | string) => string;
  onOpenAgent: (agent: Agent, target?: AgentSettingsTarget, archived?: boolean, trigger?: HTMLElement) => void;
  openNewDrawer: () => void;
};

export function AgentRoster({ agents, engines, statsById, entityLabel, onOpenAgent, openNewDrawer }: Props) {
  const engineById = (id?: string | null) => engines.find((e) => e.id === id);
  return (
    <div className="grid grid-cols-1 gap-5 md:grid-cols-2 xl:grid-cols-3">
      {agents.map((ag) => {
        const id = ag.id || '';
        const st = getRuntimeStatus(ag);
        const eng = engineById(ag.engine_id);
        const capped = hasBudgetCap(ag.budget_monthly_usd);
        const cap = usdAmount(ag.budget_monthly_usd);
        const spent = usdAmount(ag.spend?.month?.cost);
        const spendPct = capped
          ? cap === 0
            ? 100
            : Math.min(100, Math.round((spent / cap) * 100))
          : 0;
        const stats = statsById[id];

        return (
          <section
            key={id}
            className="home-card flex flex-col justify-between"
          >
            <div className="space-y-4">
              <div className="flex items-start justify-between gap-3">
                <div className="flex items-center gap-3 min-w-0">
                  {ag.character ? <AgentIcon agent={ag} size="md" /> : <span
                    className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-ds-md text-title font-semibold ${avatarTone(agents, ag)}`}
                  >
                    {(ag.name || '?')[0]?.toUpperCase()}
                  </span>}
                  <div className="min-w-0">
                    <h2 className="truncate text-title text-[var(--ink)]">
                      {ag.name}
                    </h2>
                    <div className="truncate text-label text-[var(--ink-muted)]">
                      {ag.title || ag.role} · Reports to {entityLabel(ag.reports_to || 'human')}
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

              {ag.soul ? (
                <p className="text-label italic leading-5 text-[var(--ink-secondary)]">
                  “{ag.soul.split('\n').find(line => line.trim() && !line.startsWith('#')) || ag.soul}”
                </p>
              ) : null}

              <div className="space-y-2 border-y border-[var(--border-subtle)] py-3 text-label">
                <div className="flex items-center justify-between">
                  <span className="text-[var(--ink-muted)]">Monthly spend cap</span>
                  <span className="font-mono text-[var(--ink)] tabular-nums">
                    {capped ? `$${spent.toFixed(2)} / $${cap}` : `$${spent.toFixed(2)} · No cap`}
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
                  <div className="text-label text-[var(--ink-muted)]">Issues 7d</div>
                  <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                    {stats?.issues != null ? stats.issues : '—'}
                  </div>
                </div>
                <div>
                  <div className="text-label text-[var(--ink-muted)]">Success</div>
                  <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                    {stats?.success_rate != null
                      ? `${Math.round(stats.success_rate * 100)}%`
                      : '—'}
                  </div>
                </div>
                <div>
                  <div className="text-label text-[var(--ink-muted)]">First token</div>
                  <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                    {formatMs(stats?.ttft_p50_ms)}
                  </div>
                </div>
              </div>

              <div className="space-y-1 text-label text-[var(--ink-muted)]">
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
                    <span
                      className="ml-1 font-mono text-mono"
                      title={eng.command}
                    >
                      ({eng.command.split(/[\\/]/).at(-1) || eng.command})
                    </span>
                  ) : null}
                </div>
              </div>
            </div>

            <div className="mt-5 flex items-center gap-2 border-t border-[var(--border-subtle)] pt-4">
              <Button variant="quiet" size="sm" icon="arrowRight" onClick={() => onOpenAgent(ag)}>Open {ag.name}</Button>
              <Button variant="ghost" size="sm" onClick={(event?: React.MouseEvent<HTMLButtonElement>) => onOpenAgent(ag, 'overview', false, event?.currentTarget)}>Edit</Button>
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
        <span className="text-heading text-[var(--ink)]">
          Hire new agent
        </span>
        <span className="max-w-xs text-label leading-5 text-[var(--ink-muted)]">
          Assign reporting line, budget hard-stop, skills, and engine runtime.
        </span>
      </button>
    </div>
  );
}
