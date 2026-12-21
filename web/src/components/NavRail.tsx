import { Bell, Blocks, CalendarClock, ChevronLeft, ChevronRight, Columns3, House, Layers, ListTodo, MessageSquareCode, Moon, Network, Settings, Sun } from 'lucide-react';
import { useState } from 'react';
import './shell.css';

export type View = 'home' | 'sessions' | 'board' | 'agents' | 'settings';
const phoneItems = [
  { label: 'Home', icon: House, view: 'home' },
  { label: 'Chat', icon: MessageSquareCode, view: 'sessions' },
  { label: 'Board', icon: Columns3, view: 'board' },
  { label: 'Agents', icon: Network, view: 'agents' },
  { label: 'Settings', icon: Settings, view: 'settings' },
] as const;

export function NavRail({ view, needsCount, pairPending, accountOpen, phone, onChangeView, onToggleAccount, onActivity, activityOpen, onTheme, dark }: {
  view: View; needsCount: number; pairPending: number; accountOpen: boolean; phone?: boolean; onChangeView: (view: View) => void; onToggleAccount: () => void;
  onActivity?: () => void; activityOpen?: boolean; onTheme?: () => void; dark?: boolean;
}) {
  const [pinned, setPinned] = useState(true);
  const Grip = pinned ? ChevronLeft : ChevronRight;
  const Theme = dark ? Sun : Moon;
  if (phone) return <nav aria-label="Primary navigation" className="phone-tabbar">
    {phoneItems.map(({ label, icon: Icon, view: target }) => <button key={label} type="button" aria-label={label}
      aria-current={target === view ? 'page' : undefined} onClick={() => onChangeView(target)}>
      <span className="relative"><Icon size={18} aria-hidden />
        {target === 'sessions' && needsCount > 0 && <span aria-label={`${needsCount} pending approval`}
          className="tabular-nums absolute -top-1.5 -right-2.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-1 font-mono text-overline font-semibold text-[var(--on-accent)] ring-2 ring-[var(--surface)]">{needsCount}</span>}
        {target === 'settings' && pairPending > 0 && <span aria-label={`${pairPending} pending device approval`}
          className="tabular-nums absolute -top-1.5 -right-2.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-1 font-mono text-overline font-semibold text-[var(--on-accent)] ring-2 ring-[var(--surface)]">{pairPending}</span>}
      </span>{label}
    </button>)}
  </nav>;
  return <div className="studio-rail-zone" data-pinned={pinned}>
    <button type="button" className="icon-button studio-rail-grip" aria-pressed={pinned}
      aria-label={pinned ? 'Hide rail' : 'Pin rail'} title={pinned ? 'Hide rail' : 'Pin rail'} onClick={() => setPinned(!pinned)}>
      <Grip size={14} aria-hidden />
    </button>
    <nav aria-label="Primary navigation" data-tour="rail" className="studio-rail">
      <div className="rail-drag" data-tauri-drag-region />
      <span className="studio-shell-mark" title="Legos Studio"><Blocks size={17} aria-hidden /></span>
      <button type="button" className="icon-button" title="Sessions & code" aria-label="Sessions & code"
        aria-current={view === 'sessions' && !activityOpen ? 'page' : undefined}
        onClick={() => onChangeView('sessions')}><Layers size={19} aria-hidden /></button>
      {onActivity && <button type="button" data-tour="needs" className="icon-button relative" title="Needs you & activity"
        aria-label="Needs you & activity" aria-pressed={Boolean(activityOpen)} onClick={onActivity}>
        <Bell size={19} aria-hidden />
        {needsCount > 0 && <span className="studio-rail-badge" aria-label={`${needsCount} pending approvals`}>{needsCount}</span>}
      </button>}
      <button type="button" className="icon-button" disabled title="Tasks · Coming soon" aria-label="Tasks · Coming soon">
        <ListTodo size={19} aria-hidden />
      </button>
      <button type="button" className="icon-button" disabled title="Scheduler · Coming soon" aria-label="Scheduler · Coming soon">
        <CalendarClock size={19} aria-hidden />
      </button>
      <div className="studio-rail-spacer" />
      {onTheme && <button type="button" className="icon-button" aria-label={dark ? 'Light theme' : 'Dark theme'}
        title={dark ? 'Light theme' : 'Dark theme'} onClick={onTheme}><Theme size={19} aria-hidden /></button>}
      <button type="button" className="icon-button" aria-label="Settings" title="Settings"
        aria-current={view === 'settings' ? 'page' : undefined}
        onClick={() => onChangeView('settings')}><Settings size={19} aria-hidden /></button>
      <button type="button" className="account-avatar relative" title="Account menu" aria-label="Account menu" aria-expanded={accountOpen} onClick={onToggleAccount}>
        SP
        {pairPending > 0 && <span className="studio-rail-badge" aria-label={`${pairPending} pending device approval`}>{pairPending}</span>}
      </button>
    </nav>
  </div>;
}
