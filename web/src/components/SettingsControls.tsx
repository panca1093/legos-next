import { useId, type ReactNode } from 'react';
import { ChevronRight, type LucideIcon } from 'lucide-react';

const focus = 'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]';

export function SettingsTile({ icon: Icon, children }: { icon?: LucideIcon; children?: ReactNode }) {
  return <span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-sm bg-[var(--surface-subtle)] text-[var(--ink-secondary)]">{Icon ? <Icon size={16} aria-hidden /> : children}</span>;
}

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

/** One setting: icon or `media`, name, at most one line of detail, and its control at the right. */
export function SettingsRow({ icon, media, label, detail, children }: { icon?: LucideIcon; media?: ReactNode; label: ReactNode; detail?: ReactNode; children?: ReactNode }) {
  return (
    <div className="settings-row flex flex-wrap items-center gap-3 px-4 py-3">
      {media ?? <SettingsTile icon={icon} />}
      <div className="min-w-0 flex-1 basis-32">
        <div className="break-words text-body font-medium">{label}</div>
        {detail && <div className="break-words text-body-sm text-[var(--ink-muted)]">{detail}</div>}
      </div>
      {children && <div className="flex flex-wrap items-center gap-2">{children}</div>}
    </div>
  );
}

/** A whole row that opens something. With `expanded` it folds content under it instead. */
export function SettingsLink({ icon, media, label, detail, value, expanded, ariaLabel, disabled, onClick }: {
  icon?: LucideIcon; media?: ReactNode; label: ReactNode; detail?: ReactNode; value?: ReactNode; expanded?: boolean; ariaLabel?: string; disabled?: boolean;
  onClick: (trigger: HTMLButtonElement) => void;
}) {
  return (
    <button type="button" data-ds-raw="full-width settings row" aria-label={ariaLabel} aria-expanded={expanded} disabled={disabled} onClick={(event) => onClick(event.currentTarget)}
      className={`settings-row group flex w-full items-center gap-3 rounded-ds-md px-4 py-3 text-left transition-colors hover:bg-[var(--surface-hover)] ${focus}`}>
      {media ?? <SettingsTile icon={icon} />}
      <span className="min-w-0 flex-1">
        <span className="block break-words text-body font-medium">{label}</span>
        {detail && <span className="block break-words text-body-sm text-[var(--ink-muted)]">{detail}</span>}
      </span>
      {value && <span className="shrink-0 text-body-sm text-[var(--ink-muted)]">{value}</span>}
      <ChevronRight size={16} aria-hidden className={`shrink-0 text-[var(--ink-muted)] transition-transform duration-200 ${expanded ? 'rotate-90' : expanded === undefined ? 'group-hover:translate-x-1' : ''}`} />
    </button>
  );
}

/** Keeps its content mounted while it folds, so it can animate both ways. */
export function Reveal({ open, children }: { open: boolean; children: ReactNode }) {
  return (
    <div inert={!open} aria-hidden={!open} className={`grid transition-[grid-template-rows,opacity] duration-200 ease-out ${open ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0'}`}>
      <div className={`min-h-0 ${open ? '' : 'overflow-hidden'}`}>{children}</div>
    </div>
  );
}

export function EmptyState({ icon: Icon, title, detail }: { icon: LucideIcon; title: string; detail: string }) {
  return (
    <div className="flex flex-col items-center gap-2 px-4 py-8 text-center">
      <span className="grid h-10 w-10 place-items-center rounded-ds-md bg-[var(--accent-tint)] text-[var(--accent)]"><Icon size={20} aria-hidden /></span>
      <p className="text-heading font-semibold">{title}</p>
      <p className="text-body-sm text-[var(--ink-muted)]">{detail}</p>
    </div>
  );
}
