import { Blocks, Columns3, LayoutGrid, MessageSquareCode, Network } from 'lucide-react';

const items = [
  { label: 'Home dashboard', icon: LayoutGrid, available: false },
  { label: 'Sessions & code', icon: MessageSquareCode, available: true },
  { label: 'Board · all goals', icon: Columns3, available: false },
  { label: 'Org chart & A2A', icon: Network, available: false },
];

export function NavRail({ needsCount, accountOpen, onToggleAccount }: {
  needsCount: number; accountOpen: boolean; onToggleAccount: () => void;
}) {
  return <nav aria-label="Primary navigation"
    className="flex h-full shrink-0 flex-col items-center justify-between border-r border-[var(--line)] bg-[var(--surface)] py-2">
    <div className="flex flex-col items-center gap-1">
      {items.map(({ label, icon: Icon, available }) => (
        <button key={label} type="button" title={label} aria-label={label} aria-current={available ? 'page' : undefined}
          disabled={!available} className={`icon-button relative ${available ? 'bg-[var(--accent-tint)] text-[var(--accent)]' : ''}`}>
          <Icon size={16} aria-hidden />
          {available && needsCount > 0 && <span className="absolute top-0 right-0 text-[var(--warn)] font-mono text-[10px]">{needsCount}</span>}
        </button>
      ))}
    </div>
    <button type="button" className="icon-button" aria-label="Account menu" aria-expanded={accountOpen} onClick={onToggleAccount}>
      <Blocks size={15} aria-hidden />
    </button>
  </nav>;
}
