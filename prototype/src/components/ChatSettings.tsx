import { useEffect, useRef, useState } from 'react';
import type { CSSProperties, ReactNode } from 'react';
import { AgentIcon } from './AgentIcon';
import type { AgentProfile } from '../types/studio';
import { Circle, CircleDot, Minus, Plus, RotateCcw, Settings } from 'lucide-react';

export type ChatWidth = 'comfortable' | 'wide' | 'full';

export interface ChatPrefs {
  /** Reading size in px. Everything in the transcript and composer scales with it. */
  textSize: number;
  width: ChatWidth;
}

export const DEFAULT_CHAT_PREFS: ChatPrefs = { textSize: 13, width: 'comfortable' };
export const TEXT_SIZE_MIN = 11;
export const TEXT_SIZE_MAX = 18;

const WIDTH: Record<ChatWidth, string | null> = { comfortable: '(var(--chat-measure) - var(--space-6) * 2)', wide: '1024px', full: null };
const WIDTH_OPTIONS: { id: ChatWidth; label: string }[] = [
  { id: 'comfortable', label: 'Comfortable' },
  { id: 'wide', label: 'Wide' },
  { id: 'full', label: 'Full' },
];
const STORAGE_KEY = 'legos.chat.v1';

export function clampTextSize(n: number): number {
  return Math.min(TEXT_SIZE_MAX, Math.max(TEXT_SIZE_MIN, Math.round(n)));
}

export function loadChatPrefs(): ChatPrefs {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) || '{}');
    return {
      textSize: clampTextSize(Number(saved.textSize) || DEFAULT_CHAT_PREFS.textSize),
      width: WIDTH_OPTIONS.some((o) => o.id === saved.width) ? saved.width : DEFAULT_CHAT_PREFS.width,
    };
  } catch {
    return DEFAULT_CHAT_PREFS;
  }
}

export function saveChatPrefs(prefs: ChatPrefs) {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
}

/** Style for the transcript and composer columns. Zoom keeps every card in proportion. */
export function chatSurfaceStyle(prefs: ChatPrefs): CSSProperties {
  const zoom = prefs.textSize / DEFAULT_CHAT_PREFS.textSize;
  const width = WIDTH[prefs.width];
  return { zoom, maxWidth: width ? `calc(${width} / ${zoom})` : undefined };
}

export function ChatCorner({ agents, extra, prefs, onChange }: { agents: { agent: AgentProfile; working: boolean }[]; extra?: ReactNode; prefs: ChatPrefs; onChange: (p: ChatPrefs) => void }) {
  return (
    <div className="pointer-events-none absolute right-4 top-3 z-10">
      <div className="pointer-events-auto flex items-center gap-2 rounded-ds-pill bg-[var(--surface-subtle)] py-1 pl-2 pr-1">
        <div className="flex items-center gap-2" aria-label="Agents in this chat">
          {agents.map(({ agent, working }) => (
            <AgentIcon key={agent.id} agent={agent} size="sm" working={working} />
          ))}
        </div>
        {extra}
        <ChatSettingsButton prefs={prefs} onChange={onChange} />
      </div>
    </div>
  );
}

interface ChatSettingsButtonProps {
  prefs: ChatPrefs;
  onChange: (prefs: ChatPrefs) => void;
}

export function ChatSettingsButton({ prefs, onChange }: ChatSettingsButtonProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    const onDown = (e: MouseEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onDown);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mousedown', onDown);
    };
  }, [open]);

  const setSize = (n: number) => onChange({ ...prefs, textSize: clampTextSize(n) });
  const isDefaultSize = prefs.textSize === DEFAULT_CHAT_PREFS.textSize;

  const item =
    'flex w-full items-center gap-3 rounded-ds-md px-3 py-2 text-left text-label text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)] disabled:opacity-40 disabled:hover:bg-transparent';

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="menu"
        aria-label="Conversation settings"
        title="Conversation settings"
        className={`flex h-7 w-7 items-center justify-center rounded-ds-sm transition-colors ${
          open
            ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
            : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
        }`}
      >
        <Settings className="h-3.5 w-3.5" />
      </button>

      {open ? (
        <div
          role="menu"
          aria-label="Conversation settings"
          className="absolute right-0 top-full z-40 mt-2 w-64 rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] p-2 shadow-[var(--shadow-pop)]"
        >
          <div className="flex items-center justify-between px-3 py-2 text-label font-medium text-[var(--ink-muted)]">
            <span>Text size</span>
            <span className="font-mono tabular-nums">{prefs.textSize} px</span>
          </div>
          <button
            type="button"
            role="menuitem"
            disabled={prefs.textSize >= TEXT_SIZE_MAX}
            onClick={() => setSize(prefs.textSize + 1)}
            className={item}
          >
            <Plus className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
            <span className="flex-1">Increase font size</span>
            <span className="font-mono text-mono-sm text-[var(--ink-muted)]">⌘=</span>
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={prefs.textSize <= TEXT_SIZE_MIN}
            onClick={() => setSize(prefs.textSize - 1)}
            className={item}
          >
            <Minus className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
            <span className="flex-1">Decrease font size</span>
            <span className="font-mono text-mono-sm text-[var(--ink-muted)]">⌘-</span>
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={isDefaultSize}
            onClick={() => setSize(DEFAULT_CHAT_PREFS.textSize)}
            className={item}
          >
            <RotateCcw className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
            <span className="flex-1">Reset</span>
            <span className="font-mono text-mono-sm text-[var(--ink-muted)]">⌘0</span>
          </button>

          <div className="my-2 h-px bg-[var(--border-subtle)]" />

          <div className="px-3 py-2 text-label font-medium text-[var(--ink-muted)]">Width</div>
          {WIDTH_OPTIONS.map((o) => {
            const selected = prefs.width === o.id;
            return (
              <button
                key={o.id}
                type="button"
                role="menuitemradio"
                aria-checked={selected}
                onClick={() => onChange({ ...prefs, width: o.id })}
                className={item}
              >
                {selected ? (
                  <CircleDot className="h-3.5 w-3.5 text-[var(--accent)]" />
                ) : (
                  <Circle className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                )}
                <span className={`flex-1 ${selected ? 'font-medium' : ''}`}>{o.label}</span>
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
