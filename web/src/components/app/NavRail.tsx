import { Bell, Blocks, CalendarClock, ChevronLeft, ChevronRight, Columns3, House, Layers, ListTodo, MessageSquareCode, Network, Settings } from 'lucide-react';
import { useState } from 'react';
import { Avatar } from './AccountMenu';
import './shell.css';

export type View = 'home' | 'sessions' | 'board' | 'tasks' | 'agents' | 'settings';
const phoneItems = [
  { label: 'Home', icon: House, view: 'home' },
  { label: 'Chat', icon: MessageSquareCode, view: 'sessions' },
  { label: 'Board', icon: Columns3, view: 'board' },
  { label: 'Tasks', icon: ListTodo, view: 'tasks' },
  { label: 'Agents', icon: Network, view: 'agents' },
  { label: 'Settings', icon: Settings, view: 'settings' },
] as const;

export function NavRail({ view, needsCount, pairPending, accountOpen, name, phone, onChangeView, onToggleAccount, onActivity, activityOpen }: {
  view: View; needsCount: number; pairPending: number; accountOpen: boolean; name?: string | null; phone?: boolean; onChangeView: (view: View, trigger?: HTMLButtonElement) => void; onToggleAccount: () => void;
  onActivity?: () => void; activityOpen?: boolean;
}) {
  const [pinned, setPinned] = useState(true);
  const Grip = pinned ? ChevronLeft : ChevronRight;
  if (phone) return <nav aria-label="Primary navigation" className="phone-tabbar">
    {phoneItems.map(({ label, icon: Icon, view: target }) => <button key={label} type="button" aria-label={label}
      aria-current={target === view ? 'page' : undefined} onClick={(event) => onChangeView(target, event.currentTarget)}>
      <span className="relative"><Icon size={18} aria-hidden />
        {target === 'sessions' && needsCount > 0 && <span aria-label={`${needsCount} pending approval`}
          className="tabular-nums absolute -top-1.5 -right-2.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-1 font-mono text-overline font-semibold text-[var(--on-accent)] ring-2 ring-[var(--surface)]">{needsCount}</span>}
        {target === 'settings' && pairPending > 0 && <span aria-label={`${pairPending} pending device approval`}
          className="tabular-nums absolute -top-1.5 -right-2.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[var(--warn)] px-1 font-mono text-overline font-semibold text-[var(--on-accent)] ring-2 ring-[var(--surface)]">{pairPending}</span>}
      </span>{label}
    </button>)}
  </nav>;
  return <div className="studio-rail-zone" data-pinned={pinned}>
    <button type="button" className="studio-rail-grip" aria-pressed={pinned}
      aria-label={pinned ? 'Hide rail' : 'Pin rail'} title={pinned ? 'Hide rail' : 'Pin rail'} onClick={() => setPinned((current) => !current)}>
      <Grip size={10} aria-hidden />
    </button>
    <nav aria-label="Primary navigation" data-tour="rail" className="studio-rail">
      <div className="rail-drag" data-tauri-drag-region />
      <span className="studio-shell-mark" title="Legos Studio"><Blocks size={15} aria-hidden /></span>
      <button type="button" className="icon-button" title="Sessions & code" aria-label="Sessions & code"
        aria-current={view === 'sessions' && !activityOpen ? 'page' : undefined}
        onClick={() => onChangeView('sessions')}><Layers size={16} aria-hidden /></button>
      {onActivity && <button type="button" data-tour="needs" className="icon-button relative" title="Needs you & activity"
        aria-label="Needs you & activity" aria-pressed={Boolean(activityOpen)} onClick={onActivity}>
        <Bell size={16} aria-hidden />
        {needsCount > 0 && <span className="studio-rail-badge" aria-label={`${needsCount} pending approvals`}>{needsCount}</span>}
      </button>}
      <button type="button" className="icon-button" title="Tasks" aria-label="Tasks" aria-current={view === 'tasks' ? 'page' : undefined}
        onClick={() => onChangeView('tasks')}><ListTodo size={16} aria-hidden /></button>
      <button type="button" className="icon-button" disabled title="Scheduler · Coming soon" aria-label="Scheduler · Coming soon">
        <CalendarClock size={16} aria-hidden />
      </button>
      <div className="studio-rail-spacer" />
      <button type="button" className="icon-button relative" aria-label="Settings" title="Settings"
        aria-current={view === 'settings' ? 'page' : undefined}
        onClick={(event) => onChangeView('settings', event.currentTarget)}><Settings size={16} aria-hidden />
        {pairPending > 0 && <span className="studio-rail-badge" aria-label={`${pairPending} pending device approval`}>{pairPending}</span>}</button>
      <button type="button" className="account-avatar" title="Account menu" aria-label="Account menu" aria-expanded={accountOpen} onClick={onToggleAccount}>
        <Avatar name={name} />
      </button>
    </nav>
  </div>;
}
