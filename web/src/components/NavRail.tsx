import { Blocks, Columns3, LayoutGrid, MessageSquareCode, Network } from 'lucide-react';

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
    className="flex h-full shrink-0 flex-col items-center justify-between border-r border-[var(--line)] bg-[var(--surface)] py-2">
    <div className="flex flex-col items-center gap-1">
      {items.map(({ label, icon: Icon, view: target }) => {
        const current = target === view;
        return (
        <button key={label} type="button" title={label} aria-label={label} aria-current={current ? 'page' : undefined}
          disabled={!target} onClick={() => target && onChangeView(target)}
          className={`icon-button relative ${current ? 'bg-[var(--accent-tint)] text-[var(--accent)]' : ''}`}>
          <Icon size={16} aria-hidden />
          {target === 'sessions' && needsCount > 0 && <span className="absolute top-0 right-0 text-[var(--warn)] font-mono text-[10px]">{needsCount}</span>}
        </button>
      );})}
    </div>
    <button type="button" className="icon-button" aria-label="Account menu" aria-expanded={accountOpen} onClick={onToggleAccount}>
      <Blocks size={15} aria-hidden />
    </button>
  </nav>;
}
