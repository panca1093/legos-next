import { useEffect, useRef, useState } from 'react';
import { AlertCircle, Check, ChevronRight, RefreshCw, SquareTerminal } from 'lucide-react';

const USAGE = [
  { name: 'Claude', plan: 'Max', pct: 54, reset: '2h 34m', windows: [{ label: '5h', pct: 54, reset: '2h 34m' }, { label: 'Weekly', pct: 39, reset: '5d 21h' }], mark: '✳', color: 'text-[var(--warn)]' },
  { name: 'Codex', plan: 'Plus', pct: 11, reset: '3h 35m', windows: [{ label: '5h', pct: 11, reset: '3h 35m' }, { label: 'Weekly', pct: 6, reset: '6d 2h' }], mark: '◎', color: 'text-[var(--ink-secondary)]' },
  { name: 'Gemini', plan: 'Antigravity', pct: 0, reset: '6d 23h', windows: [{ label: '5h', pct: 0, reset: '4h 59m' }, { label: 'Weekly', pct: 0, reset: '6d 23h' }], mark: '▲', color: 'text-[var(--code-fn)]' },
];

const HOSTS = [
  { id: 'local', label: 'Local', host: 'localhost:4080' },
  { id: 'vps', label: 'VPS Jakarta', host: 'vps-jakarta.tailnet:4080' },
];

interface StatusBarProps {
  needsCount: number;
  onOpenNeeds: () => void;
  daemonHost: string;
  onChangeDaemon: (host: string) => void;
  terminalAvailable: boolean;
  terminalOpen: boolean;
  onToggleTerminal: () => void;
}

function Popover({ open, onClose, children, className = '' }: { open: boolean; onClose: () => void; children: React.ReactNode; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      if (ref.current && !ref.current.parentElement?.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('mousedown', down);
    document.addEventListener('keydown', key);
    return () => {
      document.removeEventListener('mousedown', down);
      document.removeEventListener('keydown', key);
    };
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div ref={ref} className={`absolute bottom-full z-40 mb-2 rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] p-2 shadow-[var(--shadow-pop)] ${className}`}>
      {children}
    </div>
  );
}

/** Bottom edge of the app frame: engine usage, daemon target, needs you, terminal toggle. */
export function StatusBar({ needsCount, onOpenNeeds, daemonHost, onChangeDaemon, terminalAvailable, terminalOpen, onToggleTerminal }: StatusBarProps) {
  const [usageOpen, setUsageOpen] = useState(false);
  const [hostOpen, setHostOpen] = useState(false);
  const [expanded, setExpanded] = useState<string | null>('Claude');
  const active = HOSTS.find((h) => h.host === daemonHost) ?? { id: 'custom', label: 'Custom', host: daemonHost };
  const btn = 'flex h-5 items-center gap-2 rounded-ds-xs px-2 transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]';

  return (
    <footer
      aria-label="Status bar"
      className="flex h-7 shrink-0 items-center gap-2 border-t border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 font-mono text-mono-sm text-[var(--ink-muted)]"
    >
      <div className="relative">
        <button type="button" onClick={() => setUsageOpen((v) => !v)} aria-expanded={usageOpen} title="Subscription usage" className={btn}>
          <span>Used</span>
          {USAGE.map((u) => (
            <span key={u.name} className="flex items-center gap-1 tabular-nums">
              <span className={u.color} aria-hidden="true">{u.mark}</span>
              {u.name} {u.pct}%
            </span>
          ))}
        </button>
        <Popover open={usageOpen} onClose={() => setUsageOpen(false)} className="left-0 w-80 font-sans">
          <div className="flex items-center justify-between px-2 py-2 text-label">
            <span className="text-body font-semibold text-[var(--ink)]">Usage <span className="text-label font-normal text-[var(--ink-muted)]">· all agents</span></span>
            <RefreshCw className="h-3 w-3" aria-hidden="true" />
          </div>
          {USAGE.map((u) => (
            <div key={u.name}>
              <button
                type="button"
                aria-expanded={expanded === u.name}
                onClick={() => setExpanded(expanded === u.name ? null : u.name)}
                className="flex w-full items-center gap-2 rounded-ds-md px-2 py-2 text-left hover:bg-[var(--surface-hover)]"
              >
                <span className={`w-4 text-center text-body ${u.color}`} aria-hidden="true">{u.mark}</span>
                <span className="min-w-0 flex-1 truncate">
                  <span className="text-body font-semibold text-[var(--ink)]">{u.name}</span>
                  <span className="ml-2 text-label font-normal text-[var(--ink-muted)]">{u.plan}</span>
                </span>
                <span className="text-label font-normal tabular-nums">{u.reset}</span>
                <span role="img" aria-label={`${u.pct}% used`} className="h-1 w-12 overflow-hidden rounded-full bg-[var(--surface-hover)]">
                  <span className="block h-full rounded-full bg-[var(--accent-bright)]" style={{ width: `${Math.max(u.pct, 2)}%` }} />
                </span>
                <span className="w-9 text-right text-body font-semibold tabular-nums text-[var(--ink)]">{u.pct}%</span>
                <ChevronRight className={`h-3 w-3 transition-transform ${expanded === u.name ? 'rotate-90' : ''}`} aria-hidden="true" />
              </button>
              {expanded === u.name ? (
                <div className="mx-2 mb-2 mt-1 space-y-2 rounded-ds-md bg-[var(--surface-subtle)] px-3 py-2">
                  {u.windows.map((w) => (
                    <div key={w.label}>
                      <div className="mb-1 flex items-baseline justify-between">
                        <span className="text-body-sm font-semibold text-[var(--ink)]">
                          {w.label} <span className="font-normal text-[var(--ink-muted)]">· resets in {w.reset}</span>
                        </span>
                        <span className="text-body-sm font-semibold tabular-nums text-[var(--ink)]">{w.pct}%</span>
                      </div>
                      <div className="h-1.5 overflow-hidden rounded-full bg-[var(--surface-hover)]">
                        <div className="h-full rounded-full bg-[var(--accent-bright)]" style={{ width: `${Math.max(w.pct, 2)}%` }} />
                      </div>
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
          ))}
        </Popover>
      </div>

      <div className="relative">
        <button type="button" onClick={() => setHostOpen((v) => !v)} aria-expanded={hostOpen} title={`Daemon · ${active.host}`} className={btn}>
          <span className="h-1.5 w-1.5 rounded-full bg-[var(--ok)]" aria-hidden="true" />
          {active.label}
        </button>
        <Popover open={hostOpen} onClose={() => setHostOpen(false)} className="left-0 w-60 font-sans">
          <div className="px-2 py-2 text-label font-semibold text-[var(--ink)]">Run agents on</div>
          {HOSTS.map((h) => (
            <button
              key={h.id}
              type="button"
              onClick={() => {
                onChangeDaemon(h.host);
                setHostOpen(false);
              }}
              className="flex w-full items-center gap-2 rounded-ds-md px-2 py-2 text-left text-label hover:bg-[var(--surface-hover)]"
            >
              <span className="min-w-0 flex-1">
                <span className="block text-[var(--ink)]">{h.label}</span>
                <span className="block font-mono text-mono-sm text-[var(--ink-muted)]">{h.host}</span>
              </span>
              {h.host === daemonHost ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" aria-label="Active" /> : null}
            </button>
          ))}
        </Popover>
      </div>

      <span className="flex-1" />

      {needsCount > 0 ? (
        <button type="button" onClick={onOpenNeeds} title="Open what needs you" className={`${btn} font-medium text-[var(--warn)] hover:bg-[var(--warn-soft)] hover:text-[var(--warn)]`}>
          <AlertCircle className="h-3 w-3" />
          {needsCount} {needsCount === 1 ? 'needs' : 'need'} you
        </button>
      ) : null}

      {terminalAvailable ? (
        <button
          type="button"
          onClick={onToggleTerminal}
          aria-pressed={terminalOpen}
          title={terminalOpen ? 'Hide terminal (⌘J)' : 'Show terminal (⌘J)'}
          className={`${btn} ${terminalOpen ? 'bg-[var(--accent-soft)] text-[var(--accent)] hover:text-[var(--accent)]' : ''}`}
        >
          <SquareTerminal className="h-3 w-3" />
          Terminal
        </button>
      ) : null}
    </footer>
  );
}
