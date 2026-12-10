import { Columns3, LayoutGrid, MessageSquareCode, Network, Settings } from 'lucide-react';

export type View = 'home' | 'sessions' | 'board' | 'agents' | 'settings';
const items = [
  { label: 'Home dashboard', icon: LayoutGrid, view: 'home' },
  { label: 'Sessions & code', icon: MessageSquareCode, view: 'sessions' },
  { label: 'Board · all goals', icon: Columns3, view: 'board' },
  { label: 'Org chart & A2A', icon: Network, view: 'agents' },
] as const;
const phoneItems = [
  { label: 'Home', icon: LayoutGrid, view: 'home' },
  { label: 'Chat', icon: MessageSquareCode, view: 'sessions' },
  { label: 'Board', icon: Columns3, view: 'board' },
  { label: 'Agents', icon: Network, view: 'agents' },
  { label: 'Settings', icon: Settings, view: 'settings' },
] as const;

export function NavRail({ view, needsCount, pairPending, accountOpen, phone, onChangeView, onToggleAccount }: {
  view: View; needsCount: number; pairPending: number; accountOpen: boolean; phone?: boolean; onChangeView: (view: View) => void; onToggleAccount: () => void;
}) {
  if (phone) return <nav aria-label="Primary navigation" className="phone-tabbar">
    {phoneItems.map(({ label, icon: Icon, view: target }) => <button key={label} type="button" aria-label={label}
      aria-current={target === view ? 'page' : undefined} onClick={() => onChangeView(target)}>
      <span className="relative"><Icon size={18} aria-hidden />
        {target === 'sessions' && needsCount > 0 && <span aria-label={`${needsCount} pending approval`}
          className="tabular-nums absolute -top-1.5 -right-2.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-0.5 font-mono text-[9px] font-semibold text-white ring-2 ring-[var(--surface)]">{needsCount}</span>}
        {target === 'settings' && pairPending > 0 && <span aria-label={`${pairPending} pending device approval`}
          className="tabular-nums absolute -top-1.5 -right-2.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-0.5 font-mono text-[9px] font-semibold text-white ring-2 ring-[var(--surface)]">{pairPending}</span>}
      </span>{label}
    </button>)}
  </nav>;
  return <nav aria-label="Primary navigation"
    className="flex h-full shrink-0 flex-col items-center justify-between border-r border-[var(--line)] bg-[var(--surface)] py-2 select-none">
    <div className="rail-drag" data-tauri-drag-region />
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
    <button type="button" className="account-avatar relative" title="Account menu" aria-label="Account menu" aria-expanded={accountOpen} onClick={onToggleAccount}>
      SP
      {pairPending > 0 && <span aria-label={`${pairPending} pending device approval`}
        className="tabular-nums absolute -top-1 -right-1 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-0.5 font-mono text-[9px] font-semibold text-white ring-2 ring-[var(--surface)]">{pairPending}</span>}
    </button>
  </nav>;
}
