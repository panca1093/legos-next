import { AlertCircle, CheckCircle2, Clock, Loader2 } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { GoalTypeIcon } from './GoalTypeIcon';
import { STATUS_LABEL } from '../lib/overview';
import type { OverviewItem, OverviewStatus } from '../lib/overview';
import type { AgentProfile } from '../types/studio';

export function StatusGlyph({ status, className = 'h-3.5 w-3.5' }: { status: OverviewStatus; className?: string }) {
  if (status === 'needs') return <AlertCircle aria-label={STATUS_LABEL.needs} className={`${className} text-[var(--warn)]`} />;
  if (status === 'working') return <Loader2 aria-label={STATUS_LABEL.working} className={`${className} animate-spin text-[var(--accent)]`} />;
  if (status === 'planned') return <Clock aria-label={STATUS_LABEL.planned} className={`${className} text-[var(--ink-muted)]`} />;
  return <CheckCircle2 aria-label={STATUS_LABEL.done} className={`${className} text-[var(--ok)]`} />;
}

const SECTIONS: { status: OverviewStatus; title: string; empty?: string }[] = [
  { status: 'needs', title: 'Needs you', empty: 'Nothing waiting on you.' },
  { status: 'working', title: 'In progress' },
  { status: 'planned', title: 'Planned' },
  { status: 'done', title: 'Done' },
];

/** Needs you, in progress, planned and done across every space. */
export function OverviewList({
  items,
  agents,
  onOpen,
}: {
  items: OverviewItem[];
  agents: AgentProfile[];
  onOpen: (item: OverviewItem) => void;
}) {
  const agentById = (id: string) => agents.find((a) => a.id === id) ?? agents[0];
  return (
    <div className="space-y-5">
      {SECTIONS.map(({ status, title, empty }) => {
        const list = items.filter((i) => i.status === status);
        if (!list.length && !empty) return null;
        return (
          <section key={status} aria-label={title}>
            <div className="mb-1 flex items-center justify-between px-1.5 text-[11.5px] font-semibold text-[var(--ink-secondary)]">
              {title}
              <span className="font-mono font-normal text-[var(--ink-muted)] tabular-nums">{list.length}</span>
            </div>
            {list.length === 0 ? (
              <div className="px-2.5 py-1 text-xs text-[var(--ink-muted)]">{empty}</div>
            ) : (
              list.map((item) => (
                <button
                  key={item.key}
                  type="button"
                  onClick={() => onOpen(item)}
                  className="flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-[var(--surface-hover)]"
                >
                  <span className="mt-0.5 shrink-0">
                    <StatusGlyph status={item.status} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[12.5px] font-medium text-[var(--ink)]">{item.title}</span>
                    <span className="flex items-center gap-1.5 text-[11px] text-[var(--ink-muted)]">
                      <GoalTypeIcon type={item.type} className="h-3 w-3 shrink-0" />
                      <span className="truncate">
                        {item.spaceName}
                        {item.detail ? ` · ${item.detail}` : ''}
                      </span>
                    </span>
                    {item.needs ? (
                      <span className="mt-0.5 line-clamp-2 block text-[11.5px] leading-4 text-[var(--warn)]">{item.needs.text}</span>
                    ) : null}
                  </span>
                  <AgentIcon agent={agentById(item.agentId)} size="xs" />
                </button>
              ))
            )}
          </section>
        );
      })}
    </div>
  );
}
