import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { BTN, FOCUS } from './OnboardingV3';

const PILL = `inline-flex items-center justify-center gap-2 rounded-ds-pill font-medium transition-colors ${FOCUS}`;

/** A small modal for an action that can't be undone; Esc and Cancel close it, focus starts on Cancel. */
export function ConfirmDialog({ title, children, confirm, onConfirm, onCancel }: { title: string; children: ReactNode; confirm: string; onConfirm: () => void; onCancel: () => void }) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    cancelRef.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onCancel();
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onCancel]);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--scrim)] p-4" onMouseDown={onCancel}>
      <div
        role="alertdialog"
        aria-modal="true"
        aria-label={title}
        onMouseDown={(e) => e.stopPropagation()}
        className="animate-msg-rise w-full max-w-sm space-y-3 rounded-ds-lg border border-[var(--line)] bg-[var(--surface)] p-6 shadow-[var(--shadow-pop)]"
      >
        <h2 className="text-heading text-[var(--ink)]">{title}</h2>
        <div className="text-body-sm text-[var(--ink-2)]">{children}</div>
        <div className="flex justify-end gap-2 pt-2">
          <button ref={cancelRef} type="button" className={BTN.ghost} onClick={onCancel}>Cancel</button>
          <button type="button" className={`${PILL} h-control-md border border-[var(--danger)] bg-[var(--surface)] px-4 text-body-sm text-[var(--danger)] hover:bg-[var(--danger-tint)]`} onClick={onConfirm}>{confirm}</button>
        </div>
      </div>
    </div>
  );
}
