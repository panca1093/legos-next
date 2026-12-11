import { MoreHorizontal } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { FOCUS, MENU, MENU_ITEM, useMenu } from './OnboardingV3';

export interface RowMenuItem {
  label: string;
  icon: LucideIcon;
  onSelect: () => void;
  danger?: boolean;
  /** Why the action is unavailable; the item stays visible but disabled. */
  disabledReason?: string;
}

/** The ⋯ menu on a list row; a new `openSignal` value opens it too, for right-click on the row. */
export function RowMenu({ label, items, openSignal }: { label: string; items: RowMenuItem[]; openSignal?: number }) {
  const { open, setOpen, rootRef } = useMenu();
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    if (openSignal) setOpen(true);
  }, [openSignal, setOpen]);
  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        title={label}
        onClick={(e) => {
          e.stopPropagation();
          setOpen(!open);
        }}
        className={`flex h-6 w-6 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] transition-opacity hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] ${open ? 'opacity-100' : 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100'} ${FOCUS}`}
      >
        <MoreHorizontal className="h-3.5 w-3.5" />
      </button>
      {open ? (
        <div role="menu" aria-label={label} className={`${MENU} right-0 top-full mt-1 w-56`}>
          {items.map(({ label: l, icon: Icon, onSelect, danger, disabledReason }) => (
            <button
              key={l}
              type="button"
              role="menuitem"
              disabled={!!disabledReason}
              title={disabledReason}
              onClick={(e) => {
                e.stopPropagation();
                setOpen(false);
                onSelect();
              }}
              className={`${MENU_ITEM} disabled:cursor-default disabled:opacity-50 disabled:hover:bg-transparent ${danger ? 'text-[var(--danger)]' : ''}`}
            >
              <Icon className="h-3.5 w-3.5 shrink-0" />
              <span className="min-w-0 flex-1">
                {l}
                {disabledReason ? <span className="block text-label text-[var(--muted)]">{disabledReason}</span> : null}
              </span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
