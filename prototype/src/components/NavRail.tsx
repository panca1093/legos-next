import { Columns3, LayoutGrid, MessageSquareCode, Network } from 'lucide-react';
import type { NavView } from '../types/studio';

interface NavRailProps {
  view: NavView;
  onChangeView: (v: NavView) => void;
  needsCount: number;
  accountOpen: boolean;
  onToggleAccount: () => void;
}

/**
 * The icon column of the left panel. It shares the sidebar's surface and sits flush against it,
 * so rail and sidebar read as one panel (like Codex).
 */
export function NavRail({
  view,
  onChangeView,
  needsCount,
  accountOpen,
  onToggleAccount,
}: NavRailProps) {
  const navItems: {
    id: NavView;
    label: string;
    icon: typeof LayoutGrid;
    badge?: number;
  }[] = [
    { id: 'home', label: 'Home dashboard', icon: LayoutGrid },
    { id: 'sessions', label: 'Sessions & code', icon: MessageSquareCode, badge: needsCount },
    { id: 'board', label: 'Board · all goals', icon: Columns3 },
    { id: 'agents', label: 'Org chart & A2A', icon: Network },
  ];

  const button = (active: boolean) =>
    `relative flex h-8 w-8 items-center justify-center rounded-ds-md transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent-bright)] ${
      active
        ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
        : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
    }`;

  return (
    <nav
      aria-label="Primary navigation"
      className="flex h-full w-11 shrink-0 flex-col items-center justify-between border-r border-[var(--border-subtle)] bg-[var(--surface)] py-2 select-none"
    >
      <div className="flex flex-col items-center gap-1">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = view === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onChangeView(item.id)}
              title={item.label}
              aria-label={item.label}
              aria-current={active ? 'page' : undefined}
              className={button(active)}
            >
              <Icon className="h-4 w-4" strokeWidth={1.85} />
              {item.badge && item.badge > 0 ? (
                <span
                  aria-label={`${item.badge} pending approval`}
                  className="tabular-nums absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-1 font-mono text-mono-sm font-semibold text-[var(--on-accent)] ring-2 ring-[var(--surface)] dark:bg-[var(--warn)] dark:text-[var(--on-accent)]"
                >
                  {item.badge}
                </span>
              ) : null}
            </button>
          );
        })}
      </div>

      <div className="flex flex-col items-center gap-1">
        <button
          type="button"
          onClick={onToggleAccount}
          title="Saiful Panca · Workspace owner"
          aria-label="Account menu"
          aria-expanded={accountOpen}
          className="font-display flex h-7 w-7 items-center justify-center rounded-full bg-[var(--accent-soft)] text-label font-semibold text-[var(--accent)] transition-colors hover:brightness-95"
        >
          SP
        </button>
      </div>
    </nav>
  );
}
