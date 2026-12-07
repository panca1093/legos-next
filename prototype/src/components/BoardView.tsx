import { useState } from 'react';
import { AgentIcon } from './AgentIcon';
import { GoalTypeIcon } from './GoalTypeIcon';
import { StatusGlyph } from './OverviewList';
import { STATUS_LABEL } from '../lib/overview';
import type { OverviewItem, OverviewStatus } from '../lib/overview';
import type { AgentProfile, WorkspaceSpace } from '../types/studio';

const COLUMNS: OverviewStatus[] = ['planned', 'working', 'needs', 'done'];

interface BoardViewProps {
  items: OverviewItem[];
  spaces: WorkspaceSpace[];
  agents: AgentProfile[];
  onOpen: (item: OverviewItem) => void;
  onAnswer: (item: OverviewItem, optionId: string) => void;
}

/** Every goal in every space as columns. A page you open on purpose; chat stays the main place. */
export function BoardView({ items, spaces, agents, onOpen, onAnswer }: BoardViewProps) {
  const [spaceId, setSpaceId] = useState('all');
  const agentById = (id: string) => agents.find((a) => a.id === id) ?? agents[0];
  const shown = spaceId === 'all' ? items : items.filter((i) => i.spaceId === spaceId);
  const needs = shown.filter((i) => i.status === 'needs').length;

  return (
    <main className="flex min-w-0 flex-1 flex-col overflow-hidden bg-[var(--canvas)]">
      <div className="flex flex-wrap items-end justify-between gap-3 px-7 pt-6 pb-3">
        <div>
          <h1 className="font-display text-xl font-semibold text-[var(--ink)]">Board</h1>
          <p className="text-sm text-[var(--ink-muted)]">
            {needs === 0 ? 'Nothing needs you.' : needs === 1 ? 'One thing needs you.' : `${needs} things need you.`} Every goal across your spaces.
          </p>
        </div>
        <div role="group" aria-label="Space" className="flex flex-wrap items-center gap-1 rounded-full border border-[var(--border-subtle)] bg-[var(--surface)] p-1">
          {[{ id: 'all', name: 'All' }, ...spaces.map((s) => ({ id: s.id, name: s.name }))].map((s) => (
            <button
              key={s.id}
              type="button"
              aria-pressed={spaceId === s.id}
              onClick={() => setSpaceId(s.id)}
              className={`rounded-full px-3 py-1 text-xs font-medium transition-colors ${
                spaceId === s.id ? 'bg-slate-900 text-white dark:bg-teal-500 dark:text-slate-950' : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
              }`}
            >
              {s.name}
            </button>
          ))}
        </div>
      </div>

      <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 overflow-y-auto px-7 pb-6 md:grid-cols-2 xl:grid-cols-4">
        {COLUMNS.map((status) => {
          const list = shown.filter((i) => i.status === status);
          return (
            <section key={status} aria-label={STATUS_LABEL[status]} className="flex min-h-40 flex-col gap-2">
              <div className="flex items-center gap-2 px-1 text-[12.5px] font-semibold text-[var(--ink)]">
                <StatusGlyph status={status} />
                {STATUS_LABEL[status]}
                <span className="ml-auto font-mono text-[11px] font-normal text-[var(--ink-muted)] tabular-nums">{list.length}</span>
              </div>
              <div className="flex flex-1 flex-col gap-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-2">
                {list.length === 0 ? (
                  <div className="p-2 text-xs text-[var(--ink-muted)]">{status === 'needs' ? 'Nothing waiting on you.' : 'Empty'}</div>
                ) : (
                  list.map((item) => (
                    <div
                      key={item.key}
                      role="button"
                      tabIndex={0}
                      aria-label={item.title}
                      onClick={() => onOpen(item)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') onOpen(item);
                      }}
                      className={`cursor-pointer space-y-2 rounded-lg border bg-[var(--surface)] p-3 transition-colors hover:border-[var(--border-strong)] ${
                        item.status === 'needs' ? 'border-[var(--warn-border)]' : 'border-[var(--border-subtle)]'
                      }`}
                    >
                      <div className="flex items-start gap-2">
                        <span className="mt-0.5 shrink-0 text-[var(--ink-muted)]">
                          <GoalTypeIcon type={item.type} />
                        </span>
                        <span className="min-w-0 flex-1 text-[13px] font-medium leading-5 text-[var(--ink)]">{item.title}</span>
                      </div>
                      <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--ink-muted)]">
                        <span className="truncate">
                          {item.spaceName}
                          {item.detail ? ` · ${item.detail}` : ''}
                        </span>
                        <AgentIcon agent={agentById(item.agentId)} size="xs" />
                      </div>
                      <div className="flex gap-1" role="img" aria-label={`Progress ${item.stage} of 4`}>
                        {[1, 2, 3, 4].map((n) => (
                          <span key={n} className={`h-[3px] flex-1 rounded-full ${n <= item.stage ? 'bg-[var(--accent-bright)]' : 'bg-[var(--surface-hover)]'}`} />
                        ))}
                      </div>
                      {item.needs ? (
                        <div className="space-y-2" onClick={(e) => e.stopPropagation()}>
                          <p className="line-clamp-3 rounded-md bg-[var(--warn-soft)] px-2 py-1.5 text-xs leading-4 text-[var(--ink-secondary)]">{item.needs.text}</p>
                          {item.needs.options.length > 0 ? (
                            <div className="flex flex-wrap gap-1.5">
                              {item.needs.options.slice(0, 2).map((o) => (
                                <button
                                  key={o.id}
                                  type="button"
                                  onClick={() => onAnswer(item, o.id)}
                                  className={
                                    o.recommended
                                      ? 'rounded-md bg-teal-700 px-2.5 py-1 text-[11.5px] font-medium text-white hover:bg-teal-600 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400'
                                      : 'rounded-md border border-[var(--border-strong)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--ink)] hover:bg-[var(--surface-hover)]'
                                  }
                                >
                                  {o.label}
                                </button>
                              ))}
                            </div>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  ))
                )}
              </div>
            </section>
          );
        })}
      </div>
    </main>
  );
}
