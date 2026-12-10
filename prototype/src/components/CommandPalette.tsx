import { useEffect, useMemo, useRef, useState } from 'react';
import {
  BarChart3,
  FileCode2,
  FolderPlus,
  LayoutGrid,
  MessageSquare,
  Moon,
  Network,
  Plug,
  Plus,
  Search,
  Settings,
  Sparkles,
  Sun,
} from 'lucide-react';
import type {
  AgentProfile,
  CodeFile,
  NavView,
  SessionRecord,
  SettingsTab,
} from '../types/studio';

interface CommandItem {
  id: string;
  category: string;
  title: string;
  subtitle: string;
  icon: typeof Search;
  action: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  sessions: SessionRecord[];
  files: CodeFile[];
  agents: AgentProfile[];
  dark: boolean;
  onOpenSession: (id: string) => void;
  onOpenFile: (path: string) => void;
  onNewSession: () => void;
  onOpenAddSpace: () => void;
  onChangeView: (view: NavView, settingsTab?: SettingsTab) => void;
  onToggleDark: () => void;
}

export function CommandPalette({
  open,
  onClose,
  sessions,
  files,
  agents,
  dark,
  onOpenSession,
  onOpenFile,
  onNewSession,
  onOpenAddSpace,
  onChangeView,
  onToggleDark,
}: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      setQuery('');
      setSelectedIndex(0);
      setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [open]);

  const items = useMemo<CommandItem[]>(() => {
    const list: CommandItem[] = [
      {
        id: 'act-home',
        category: 'Navigation',
        title: 'Home dashboard',
        subtitle: 'Spaces overview, token budgets, and recent activity',
        icon: LayoutGrid,
        action: () => onChangeView('home'),
      },
      {
        id: 'act-new-session',
        category: 'Actions',
        title: 'New session',
        subtitle: 'Start a session on a new worktree or space',
        icon: Plus,
        action: onNewSession,
      },
      {
        id: 'act-add-space',
        category: 'Actions',
        title: 'Add space or connect repository',
        subtitle: 'Create a new space or attach a git repo',
        icon: FolderPlus,
        action: onOpenAddSpace,
      },
      {
        id: 'act-org',
        category: 'Navigation',
        title: 'Org chart & structured A2A',
        subtitle: `${agents.length} agents · reporting tree & live A2A packets`,
        icon: Network,
        action: () => onChangeView('agents'),
      },
      {
        id: 'act-mcp',
        category: 'Settings',
        title: 'MCP Connections',
        subtitle: 'Manage GitHub, Postgres, Grafana, and custom MCP servers',
        icon: Plug,
        action: () => onChangeView('settings', 'mcp'),
      },
      {
        id: 'act-skills',
        category: 'Settings',
        title: 'Plugin Skills',
        subtitle: 'Enable skills and assign capabilities to agents',
        icon: Sparkles,
        action: () => onChangeView('settings', 'skills'),
      },
      {
        id: 'act-metrics',
        category: 'Navigation',
        title: 'Metrics & latency',
        subtitle: 'Time to first token, hop latency, agent health',
        icon: BarChart3,
        action: () => onChangeView('metrics'),
      },
      {
        id: 'act-settings',
        category: 'Settings',
        title: 'General guardrails & budgets',
        subtitle: 'Approval defaults, hard-stop caps, daemon host',
        icon: Settings,
        action: () => onChangeView('settings', 'general'),
      },
      {
        id: 'act-theme',
        category: 'Preferences',
        title: dark ? 'Switch to light theme' : 'Switch to dark theme',
        subtitle: 'Toggle studio color scheme',
        icon: dark ? Sun : Moon,
        action: onToggleDark,
      },
      ...sessions.map((s) => ({
        id: `ses-${s.id}`,
        category: 'Sessions',
        title: s.title,
        subtitle: s.branch ? `${s.repoName} · ${s.branch}` : 'Research space',
        icon: MessageSquare,
        action: () => onOpenSession(s.id),
      })),
      ...files.map((f) => ({
        id: `file-${f.path}`,
        category: 'Files',
        title: f.path,
        subtitle:
          f.status === 'clean'
            ? `payments-api · edited by ${f.editedBy}`
            : `payments-api · ${f.status === 'A' ? 'Added' : 'Modified'} by ${f.editedBy}`,
        icon: FileCode2,
        action: () => onOpenFile(f.path),
      })),
    ];

    const q = query.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (i) =>
        i.title.toLowerCase().includes(q) ||
        i.subtitle.toLowerCase().includes(q) ||
        i.category.toLowerCase().includes(q)
    );
  }, [
    agents.length,
    dark,
    files,
    onChangeView,
    onNewSession,
    onOpenAddSpace,
    onOpenFile,
    onOpenSession,
    onToggleDark,
    query,
    sessions,
  ]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  if (!open) return null;

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      setSelectedIndex((prev) => (items.length ? (prev + 1) % items.length : 0));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setSelectedIndex((prev) =>
        items.length ? (prev - 1 + items.length) % items.length : 0
      );
    } else if (e.key === 'Enter' && items[selectedIndex]) {
      e.preventDefault();
      items[selectedIndex].action();
      onClose();
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      className="fixed inset-0 z-50 flex items-start justify-center bg-[var(--scrim)] pt-24 backdrop-blur-xs"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-ds-lg border border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={handleKeyDown}
      >
        <div className="flex items-center gap-3 border-b border-[var(--border-subtle)] px-4 py-3">
          <Search className="h-4 w-4 text-[var(--ink-muted)]" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Jump to Home, Add space, Org & A2A, MCP, skills, sessions, or files…"
            className="w-full bg-transparent text-body text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
          />
          <span className="font-mono text-mono-sm text-[var(--ink-muted)]">ESC</span>
        </div>

        <div className="max-h-80 overflow-y-auto p-2">
          {items.length === 0 ? (
            <div className="px-4 py-8 text-center text-body text-[var(--ink-muted)]">
              No matches for "{query}"
            </div>
          ) : (
            items.map((item, idx) => {
              const Icon = item.icon;
              const selected = idx === selectedIndex;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => {
                    item.action();
                    onClose();
                  }}
                  className={`flex w-full items-center gap-3 rounded-ds-md px-3 py-2 text-left transition-colors ${
                    selected
                      ? 'bg-[var(--accent-soft)] text-[var(--ink)]'
                      : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  <Icon
                    className={`h-4 w-4 shrink-0 ${
                      selected ? 'text-[var(--accent)]' : 'text-[var(--ink-muted)]'
                    }`}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-body font-medium text-[var(--ink)]">
                      {item.title}
                    </div>
                    <div className="truncate text-label text-[var(--ink-muted)]">
                      {item.subtitle}
                    </div>
                  </div>
                  <span className="text-label text-[var(--ink-muted)]">
                    {item.category}
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
