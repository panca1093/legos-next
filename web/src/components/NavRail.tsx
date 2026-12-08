import { Columns3, LayoutGrid, MessageSquareCode, Network } from 'lucide-react';

export type View = 'home' | 'sessions' | 'board' | 'agents' | 'settings';
const items = [
  { label: 'Home dashboard', icon: LayoutGrid, view: 'home' },
  { label: 'Sessions & code', icon: MessageSquareCode, view: 'sessions' },
  { label: 'Board · all goals', icon: Columns3, view: 'board' },
  { label: 'Org chart & A2A', icon: Network, view: 'agents' },
] as const;

export function NavRail({ view, needsCount, accountOpen, onChangeView, onToggleAccount }: {
  view: View; needsCount: number; accountOpen: boolean; onChangeView: (view: View) => void; onToggleAccount: () => void;
}) {
  return <nav aria-label="Primary navigation"
    className="flex h-full shrink-0 flex-col items-center justify-between border-r border-[var(--line)] bg-[var(--surface)] py-2 select-none">
    <div className="flex flex-col items-center gap-0.5">
      {items.map(({ label, icon: Icon, view: target }) => {
        const current = target === view;
        return (
        <button key={label} type="button" title={label} aria-label={label} aria-current={current ? 'page' : undefined}
          disabled={!target} onClick={() => target && onChangeView(target)}
          className={`icon-button relative ${current ? 'bg-[var(--accent-tint)] text-[var(--accent)]' : ''}`}>
          <Icon size={16} aria-hidden />
          {target === 'sessions' && needsCount > 0 && <span aria-label={`${needsCount} pending approval`}
            className="tabular-nums absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-0.5 font-mono text-[9px] font-semibold text-white ring-2 ring-[var(--surface)]">{needsCount}</span>}
        </button>
      );})}
    </div>
    <button type="button" className="account-avatar" title="Account menu" aria-label="Account menu" aria-expanded={accountOpen} onClick={onToggleAccount}>
      SP
    </button>
  </nav>;
}
