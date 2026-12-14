import { useEffect, useRef } from 'react';
import type { CSSProperties } from 'react';
import { Circle, CircleDot, Minus, Plus, RotateCcw } from 'lucide-react';

export type ChatWidth = 'comfortable' | 'wide' | 'full';

export interface ChatPrefs {
  /** Reading size in px. Everything in the transcript and composer scales with it. */
  textSize: number;
  width: ChatWidth;
}

export const DEFAULT_CHAT_PREFS: ChatPrefs = { textSize: 13, width: 'comfortable' };
export const TEXT_SIZE_MIN = 11;
export const TEXT_SIZE_MAX = 18;

const WIDTH: Record<ChatWidth, string | null> = { comfortable: 'var(--chat-measure)', wide: '(var(--chat-measure) + var(--inspector-width))', full: null };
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
  return { zoom, maxWidth: width ? `calc(${width} / ${zoom})` : 'none' };
}

interface ChatSettingsMenuProps {
  open: boolean;
  onClose: () => void;
  prefs: ChatPrefs;
  onChange: (prefs: ChatPrefs) => void;
}

export function ChatSettingsMenu({ open, onClose, prefs, onChange }: ChatSettingsMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    const onDown = (e: MouseEvent) => {
      const target = e.target as Element | null;
      if (target?.closest('.lx-chat-corner')) return;
      if (!menuRef.current?.contains(target)) onClose();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onDown);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mousedown', onDown);
    };
  }, [open, onClose]);

  if (!open) return null;

  const setSize = (n: number) => onChange({ ...prefs, textSize: clampTextSize(n) });
  const isDefaultSize = prefs.textSize === DEFAULT_CHAT_PREFS.textSize;

  const item =
    'flex w-full items-center gap-3 rounded-ds-md px-3 py-2 text-left text-label text-[var(--ink)] hover:bg-[var(--surface-hover)] disabled:opacity-40 disabled:hover:bg-transparent';

  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label="Conversation settings"
      className="absolute right-4 top-12 z-40 w-64 rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] p-2 shadow-[var(--shadow-pop)]"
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
  );
}
