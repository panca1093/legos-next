import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { Check, ChevronDown, ChevronRight, type LucideIcon } from 'lucide-react';
import { FOCUS } from './OnboardingV3';

/** `plain` drops the outline, for a surface that already has its own edge such as a dialog. */
export function SettingsGroup({ title, note, label, plain, children }: { title?: string; note?: ReactNode; label?: string; plain?: boolean; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={label ? undefined : id} aria-label={label} className="space-y-2">
      {title && <div className={`flex flex-wrap items-baseline justify-between gap-2 ${plain ? 'px-4' : 'px-1'}`}>
        <h3 id={id} className="text-heading font-semibold">{title}</h3>
        {note && <span className="text-label text-[var(--ink-muted)]">{note}</span>}
      </div>}
      <div className={plain ? '[&_.settings-row]:py-2' : 'divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]'}>{children}</div>
    </section>
  );
}

export function SettingsRow({ icon: Icon, label, detail, children }: { icon: LucideIcon; label: ReactNode; detail?: ReactNode; children?: ReactNode }) {
  return (
    <div className="settings-row flex flex-wrap items-center gap-3 px-4 py-3">
      <span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-sm bg-[var(--surface-subtle)] text-[var(--ink-secondary)]"><Icon size={16} aria-hidden /></span>
      <div className="min-w-0 flex-1 basis-40">
        <div className="text-body font-medium">{label}</div>
        {detail && <div className="break-words text-body-sm text-[var(--ink-muted)]">{detail}</div>}
      </div>
      {children && <div className="flex flex-wrap items-center gap-2">{children}</div>}
    </div>
  );
}

/** A whole row that opens something. */
export function SettingsLink({ icon: Icon, media, label, detail, value, expanded, onClick }: {
  icon?: LucideIcon; media?: ReactNode; label: string; detail?: ReactNode; value?: ReactNode; expanded?: boolean; onClick: () => void;
}) {
  return (
    <button type="button" aria-expanded={expanded} onClick={onClick}
      className={`settings-row group flex w-full items-center gap-3 rounded-ds-md px-4 py-3 text-left transition-colors hover:bg-[var(--surface-hover)] ${FOCUS}`}>
      {media ?? (Icon && <span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-sm bg-[var(--surface-subtle)] text-[var(--ink-secondary)]"><Icon size={16} aria-hidden /></span>)}
      <span className="min-w-0 flex-1">
        <span className="block break-words text-body font-medium">{label}</span>
        {detail && <span className="block break-words text-body-sm text-[var(--ink-muted)]">{detail}</span>}
      </span>
      {value && <span className="shrink-0 text-body-sm text-[var(--ink-muted)]">{value}</span>}
      <ChevronRight size={16} aria-hidden className={`shrink-0 text-[var(--ink-muted)] transition-transform duration-200 ${expanded ? 'rotate-90' : expanded === undefined ? 'group-hover:translate-x-1' : ''}`} />
    </button>
  );
}

/** An icon that shows its words on hover and keyboard focus. The name is always there for screen readers. */
export function HoverButton({ icon: Icon, label, text = label, onClick }: { icon: LucideIcon; label: string; text?: string; onClick: () => void }) {
  return (
    <button type="button" aria-label={label} title={label} onClick={onClick}
      className={`group flex h-control-md items-center rounded-ds-pill px-2 text-body-sm font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] ${FOCUS}`}>
      <Icon size={16} aria-hidden />
      <span aria-hidden className="grid grid-cols-[0fr] opacity-0 transition-[grid-template-columns,opacity] duration-200 ease-out group-hover:grid-cols-[1fr] group-hover:opacity-100 group-focus-visible:grid-cols-[1fr] group-focus-visible:opacity-100">
        <span className="overflow-hidden whitespace-nowrap"><span className="pl-2 pr-1">{text}</span></span>
      </span>
    </button>
  );
}

/** Keeps its content mounted while it folds, so it can animate both ways. */
export function Reveal({ open, children }: { open: boolean; children: ReactNode }) {
  return (
    <div inert={!open} aria-hidden={!open} className={`grid transition-[grid-template-rows,opacity] duration-200 ease-out ${open ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0'}`}>
      <div className="min-h-0 overflow-hidden">{children}</div>
    </div>
  );
}

export function Switch({ checked, label, disabled, onChange }: { checked: boolean; label: string; disabled?: boolean; onChange: (next: boolean) => void }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} disabled={disabled} onClick={() => onChange(!checked)}
      className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors duration-200 disabled:opacity-50 ${FOCUS} ${checked ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'}`}>
      <span className={`inline-block h-4 w-4 rounded-full bg-[var(--surface)] shadow-[var(--shadow-frame)] transition-transform duration-200 ease-out ${checked ? 'translate-x-[18px]' : 'translate-x-[2px]'}`} />
    </button>
  );
}

export type SelectOption<T extends string> = { id: T; label: string; note?: string };

export function SelectMenu<T extends string>({ label, value, options, disabled, align = 'right', onChange }: {
  label: string; value: T; options: readonly SelectOption<T>[]; disabled?: boolean; align?: 'left' | 'right'; onChange: (next: T) => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const items = () => Array.from(root.current?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]') ?? []);
  useEffect(() => {
    if (!open) return;
    (items().find((item) => item.getAttribute('aria-checked') === 'true') ?? items()[0])?.focus();
    const away = (event: MouseEvent) => { if (!root.current?.contains(event.target as Node)) setOpen(false); };
    document.addEventListener('mousedown', away);
    return () => document.removeEventListener('mousedown', away);
  }, [open]);
  function onKey(event: KeyboardEvent) {
    if (!open) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      trigger.current?.focus();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const list = items();
      const at = list.indexOf(document.activeElement as HTMLButtonElement);
      list[(at + (event.key === 'ArrowDown' ? 1 : -1) + list.length) % list.length].focus();
    }
  }
  return (
    <div ref={root} className="relative" onKeyDown={onKey}
      onBlur={(event) => { if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}>
      <button ref={trigger} type="button" disabled={disabled} aria-label={`${label} · ${options.find(({ id }) => id === value)?.label}`} aria-haspopup="menu" aria-expanded={open}
        onClick={() => setOpen(!open)}
        className={`flex h-control-md min-w-36 items-center justify-between gap-3 rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 text-body-sm font-medium transition-colors hover:bg-[var(--surface-hover)] disabled:opacity-50 ${FOCUS}`}>
        {options.find(({ id }) => id === value)?.label}
        <ChevronDown size={14} aria-hidden className={`text-[var(--ink-muted)] transition-transform duration-200 ${open ? 'rotate-180' : ''}`} />
      </button>
      {open && (
        <div role="menu" aria-label={label} className={`animate-msg-rise absolute ${align === 'left' ? 'left-0' : 'right-0'} top-full z-30 mt-1 w-64 max-w-[80vw] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1 shadow-[var(--shadow-pop)]`}>
          {options.map((option) => (
            <button key={option.id} type="button" role="menuitemradio" aria-checked={option.id === value} tabIndex={-1}
              onClick={() => { setOpen(false); trigger.current?.focus(); if (option.id !== value) onChange(option.id); }}
              className={`flex w-full items-center gap-3 rounded-ds-sm px-3 py-2 text-left hover:bg-[var(--surface-hover)] focus-visible:bg-[var(--surface-hover)] ${FOCUS}`}>
              <span className="min-w-0 flex-1">
                <span className="block text-body-sm font-medium">{option.label}</span>
                {option.note && <span className="block text-label text-[var(--ink-muted)]">{option.note}</span>}
              </span>
              {option.id === value && <Check size={14} aria-hidden className="shrink-0 text-[var(--accent)]" />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
