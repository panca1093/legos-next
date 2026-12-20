import { Bell, Blocks, CalendarClock, ChevronLeft, ChevronRight, Columns3, House, Layers, ListTodo, Moon, Network, Settings, Sun } from 'lucide-react';
import { useState } from 'react';
import type { NavView } from '../types/studio';
import './shell.css';

interface NavRailProps {
  view: NavView;
  onChangeView: (v: NavView) => void;
  needsCount: number;
  accountOpen: boolean;
  onToggleAccount: () => void;
  onActivity?: () => void;
  activityOpen?: boolean;
  onTheme?: () => void;
  dark?: boolean;
}

export function NavRail({
  view, onChangeView, needsCount, accountOpen, onToggleAccount, onActivity, activityOpen, onTheme, dark,
}: NavRailProps) {
  const [pinned, setPinned] = useState(true);
  const Grip = pinned ? ChevronLeft : ChevronRight;
  const Theme = dark ? Sun : Moon;
  const button = 'prototype-rail-tool relative flex h-9 w-9 items-center justify-center rounded-ds-md focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent-bright)]';

  return (
    <div className="prototype-rail-zone" data-pinned={pinned}>
      <button type="button" className="prototype-rail-grip" aria-pressed={pinned}
        aria-label={pinned ? 'Hide rail' : 'Pin rail'} title={pinned ? 'Hide rail' : 'Pin rail'} onClick={() => setPinned(!pinned)}>
        <Grip size={14} aria-hidden />
      </button>
      <nav data-tour="rail" aria-label="Primary navigation"
        className="prototype-rail flex h-full w-13 shrink-0 select-none flex-col items-center gap-2 bg-[var(--surface)] py-3">
        <span className="flex h-9 w-9 items-center justify-center text-[var(--accent)]" title="Legos Studio">
          <Blocks size={17} aria-hidden />
        </span>
        <button type="button" className={button} title="Workspace" aria-label="Sessions & code"
          aria-current={view === 'sessions' && !activityOpen ? 'page' : undefined}
          onClick={() => onChangeView('sessions')}><Layers size={19} aria-hidden /></button>
        <button type="button" className={button} title="Needs you & activity" aria-label="Needs you & activity"
          aria-pressed={Boolean(activityOpen)} disabled={!onActivity} onClick={onActivity}>
          <Bell size={19} aria-hidden />
          {needsCount > 0 && <span aria-label={`${needsCount} pending approvals`}
            className="absolute right-0 top-0 grid h-4 min-w-4 place-items-center rounded-full bg-[var(--warn)] px-1 text-mono-sm text-[var(--on-accent)]">
            {needsCount}
          </span>}
        </button>
        <button type="button" className={button} disabled title="Tasks · Coming soon" aria-label="Tasks · Coming soon">
          <ListTodo size={19} aria-hidden />
        </button>
        <button type="button" className={button} disabled title="Scheduler · Coming soon" aria-label="Scheduler · Coming soon">
          <CalendarClock size={19} aria-hidden />
        </button>
        <div className="grow" />
        {!onActivity && ([
          ['home', 'Home dashboard', House], ['board', 'Board · all goals', Columns3], ['agents', 'Org chart & A2A', Network],
        ] as const).map(([id, label, Icon]) => <button key={id} type="button" className={button} title={label}
          aria-label={label} aria-current={view === id ? 'page' : undefined} onClick={() => onChangeView(id)}>
          <Icon size={19} aria-hidden />
        </button>)}
        {onTheme && <button type="button" className={button} aria-label={dark ? 'Light theme' : 'Dark theme'}
          title={dark ? 'Light theme' : 'Dark theme'} onClick={onTheme}><Theme size={19} aria-hidden /></button>}
        <button type="button" className={button} title="Settings" aria-label="Settings"
          aria-current={view === 'settings' ? 'page' : undefined} onClick={() => onChangeView('settings')}>
          <Settings size={19} aria-hidden />
        </button>
        <button type="button" onClick={onToggleAccount} title="Account menu" aria-label="Account menu" aria-expanded={accountOpen}
          className="font-display flex h-7 w-7 items-center justify-center rounded-full bg-[var(--accent-soft)] text-label font-semibold text-[var(--accent)] transition-colors hover:brightness-95">
          SP
        </button>
      </nav>
    </div>
  );
}
