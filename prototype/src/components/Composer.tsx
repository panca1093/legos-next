import { ArrowUp, Check, ChevronDown } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { useLayoutEffect, useRef, useId, useState } from 'react';
import type { ButtonHTMLAttributes, MutableRefObject, ReactNode, Ref } from 'react';
import { FOCUS, MENU, MENU_ITEM, useMenu } from './OnboardingV3';
import { AgentIcon } from './AgentIcon';
import { ENGINES } from '../data/initialData';
import { HARNESS_MODELS } from '../data/agentHome';
import type { AgentProfile } from '../types/studio';

// A function, not a const: OnboardingV3 imports this file through OrchestratorChat, so FOCUS is not ready at load.
const chip = () => `inline-flex h-control-sm min-w-0 max-w-full items-center gap-2 rounded-ds-sm px-2 text-body-sm text-[var(--ink-2)] transition-colors hover:bg-[var(--surface-3)] hover:text-[var(--ink)] aria-expanded:bg-[var(--surface-3)] ${FOCUS}`;

/** A quiet composer control: icon, label, optional muted detail and a chevron when it opens something. */
export function ComposerChip({ icon: Icon, label, detail, chevron = true, className = '', ...rest }: { icon?: LucideIcon; label: ReactNode; detail?: string; chevron?: boolean } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button type="button" className={`${chip()} ${className}`} {...rest}>
      {Icon ? <Icon className="h-4 w-4 shrink-0 text-[var(--muted)]" /> : null}
      <span className="truncate">{label}</span>
      {detail ? <span className="truncate text-[var(--muted)]">{detail}</span> : null}
      {chevron ? <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[var(--muted)]" /> : null}
    </button>
  );
}

/** A ComposerChip that opens a single-choice menu. */
export function ComposerMenu<T extends string>({ icon, label, detail, title, options, value, onChange, align = 'left', className }: {
  icon?: LucideIcon;
  label: ReactNode;
  detail?: string;
  title: string;
  options: { id: T; label: string; note?: string }[];
  value: T;
  onChange: (id: T) => void;
  align?: 'left' | 'right';
  className?: string;
}) {
  const { open, setOpen, rootRef } = useMenu();
  return (
    <div ref={rootRef} className="relative min-w-0">
      <ComposerChip className={className} icon={icon} label={label} detail={detail} aria-haspopup="menu" aria-expanded={open} aria-label={title} onClick={() => setOpen((v) => !v)} />
      {open ? (
        <div role="menu" aria-label={title} className={`${MENU} bottom-full mb-2 w-64 ${align === 'right' ? 'right-0' : 'left-0'}`}>
          {options.map((o) => (
            <button key={o.id} type="button" role="menuitemradio" aria-checked={value === o.id} className={MENU_ITEM} onClick={() => { onChange(o.id); setOpen(false); }}>
              <span className="min-w-0 flex-1">
                <span className="block">{o.label}</span>
                {o.note ? <span className="block text-label font-normal text-[var(--muted)]">{o.note}</span> : null}
              </span>
              {value === o.id ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" /> : null}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/**
 * The one place to say who does the work: chip "agent · model", card with the agents and that agent's model.
 * With `spaceName`, agents outside the space are listed apart and join it when the session starts.
 */
export function AgentPicker({ agents, value, onChange, spaceName }: {
  agents: AgentProfile[];
  value: string;
  onChange: (id: string) => void;
  spaceName?: string;
}) {
  const { open, setOpen, rootRef } = useMenu();
  const [models, setModels] = useState<Record<string, string>>({});
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const listId = useId();
  const current = agents.find((agent) => agent.id === value);
  const model = current ? models[current.id] || HARNESS_MODELS[current.engine][0] : '';
  const member = (agent: AgentProfile) => !spaceName || agent.spaces.includes(spaceName);
  const ordered = [...agents.filter(member), ...agents.filter((agent) => !member(agent))];
  const shown = ordered.filter((agent) => `${agent.name} ${agent.role} ${ENGINES[agent.engine].name}`.toLowerCase().includes(query.trim().toLowerCase()));
  const inside = shown.filter(member);
  const outside = shown.filter((agent) => !member(agent));
  const at = Math.min(active, shown.length - 1);
  const heading = 'px-3 py-1 text-label font-medium text-[var(--muted)]';
  const close = () => { setOpen(false); setTimeout(() => rootRef.current?.querySelector('button')?.focus()); };
  const pick = (id: string) => { onChange(id); close(); };
  const show = () => { setQuery(''); setActive(Math.max(0, ordered.findIndex((agent) => agent.id === value))); setOpen(true); };
  const row = (agent: AgentProfile) => {
    const i = shown.indexOf(agent);
    return (
      <div key={agent.id} id={`${listId}${i}`} role="option" aria-selected={agent.id === value} className={`${MENU_ITEM} ${i === at ? 'bg-[var(--surface-3)]' : ''}`}
        onMouseMove={() => setActive(i)} onClick={() => pick(agent.id)}>
        <AgentIcon agent={agent} size="sm" showTooltip={false} />
        <span className="min-w-0 flex-1">
          <span className="block truncate font-medium">{agent.name}</span>
          <span className="block truncate text-label text-[var(--muted)]">{agent.role} · {ENGINES[agent.engine].name}</span>
        </span>
        {agent.id === value ? <Check className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" aria-hidden /> : null}
      </div>
    );
  };
  return (
    <>
      <div ref={rootRef} className="relative min-w-0" onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); }}>
        {!open ? (
          <ComposerChip aria-label="Agent" aria-expanded={false} onClick={show}
            label={current
              ? <span className="flex items-center gap-1"><AgentIcon agent={current} size="sm" showTooltip={false} /><span className="font-medium text-[var(--ink)]">{current.name}</span></span>
              : 'Pick an agent'} />
        ) : (
          <>
            <input data-ds-raw="combobox chip" type="text" role="combobox" aria-label="Agent" aria-expanded aria-controls={listId}
              aria-activedescendant={shown.length ? `${listId}${at}` : undefined} autoFocus value={query} placeholder="Search agents…"
              className="w-48 rounded-ds-sm bg-[var(--surface-2)] px-2 py-1 text-body-sm text-[var(--ink)] outline-none ring-1 ring-[var(--accent)] placeholder:text-[var(--muted)]"
              onChange={(e) => { setQuery(e.target.value); setActive(0); }}
              onKeyDown={(e) => {
                if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                  e.preventDefault();
                  if (shown.length) setActive((at + (e.key === 'ArrowDown' ? 1 : shown.length - 1)) % shown.length);
                } else if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  if (shown[at]) pick(shown[at].id);
                } else if (e.key === 'Escape') close();
              }} />
            <div className={`${MENU} bottom-full left-0 mb-2 w-80`} onMouseDown={(e) => e.preventDefault()}>
              <div id={listId} role="listbox" aria-label="Agents" className="overflow-y-auto" style={{ maxHeight: 'calc(var(--space-8) * 8)' }}>
                {spaceName && !query ? <div className={heading}>In this space</div> : null}
                {inside.map(row)}
                {spaceName && !query && !inside.length ? <p className="px-3 py-1 text-label text-[var(--muted)]">No agents yet</p> : null}
                {outside.length ? <>
                  <div className={`${heading} mt-1 border-t border-[var(--line)] pt-2`}>Add to {spaceName}</div>
                  {outside.map(row)}
                </> : null}
                {query && !shown.length ? <p className="px-3 py-1 text-label text-[var(--muted)]">No agent matches</p> : null}
              </div>
            </div>
          </>
        )}
      </div>
      {current ? (
        <div role="group" aria-label="Model" className="flex flex-wrap gap-1 rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] p-1">
          {HARNESS_MODELS[current.engine].map((name) => (
            <button key={name} type="button" aria-pressed={name === model} onClick={() => setModels((all) => ({ ...all, [current.id]: name }))}
              className={`rounded-ds-sm px-3 py-1 text-label font-medium ${FOCUS} ${name === model ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]' : 'text-[var(--muted)] hover:text-[var(--ink)]'}`}>
              {name}
            </button>
          ))}
        </div>
      ) : null}
    </>
  );
}

/** Where the work runs, as quiet text beside the agent: not a control, so it has no chip styling. */
export function WorkContext({ icon: Icon, children }: { icon: LucideIcon; children: ReactNode }) {
  return (
    <span className="flex min-w-0 items-center gap-1 px-1 font-mono text-mono-sm text-[var(--muted)]">
      <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden />
      <span className="truncate">{children}</span>
    </span>
  );
}

/**
 * The message box: a context row (where the work runs) above a card holding the text, then
 * attach and model on the left, access level and send on the right. Enter sends, Shift+Enter breaks a line.
 */
export function QuickReplies({ options }: { options: { label: string; onClick: () => void }[] }) {
  if (!options.length) return null;
  return (
    <div className="flex flex-wrap gap-2" aria-label="Suggested replies">
      {options.map((o) => (
        <button
          key={o.label}
          type="button"
          onClick={o.onClick}
          className={`rounded-ds-pill border border-[var(--border-subtle)] px-3 py-1 text-label text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] ${FOCUS}`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Composer({ value, onChange, onSend, label, placeholder, context, attach, model, access, textareaRef, autoGrow, studio, sendLabel, onStartEmpty }: {
  value: string;
  onChange: (v: string) => void;
  onSend: () => void;
  label: string;
  placeholder: string;
  context?: ReactNode;
  attach?: ReactNode;
  model?: ReactNode;
  access?: ReactNode;
  textareaRef?: Ref<HTMLTextAreaElement>;
  autoGrow?: boolean;
  studio?: boolean;
  sendLabel?: string;
  onStartEmpty?: () => void;
}) {
  const area = useRef<HTMLTextAreaElement | null>(null);
  useLayoutEffect(() => {
    const el = area.current;
    if ((autoGrow || studio) && el) {
      el.style.height = 'auto';
      el.style.height = `${el.scrollHeight}px`;
    }
  }, [value, autoGrow, studio]);
  const metadata = studio && (context || model || access) ? (
    <div className="mt-1 flex flex-wrap items-center justify-between gap-1">
      <div className="flex min-w-0 flex-wrap items-center gap-1">{context}</div>
      <div className="ml-auto flex min-w-0 flex-wrap items-center gap-1">{model}{access}</div>
    </div>
  ) : null;
  const send = (
    <button
      type="button"
      onClick={onSend}
      disabled={!value.trim()}
      aria-label={sendLabel || 'Send'}
      className={studio
        ? `flex h-control-md w-control-md shrink-0 items-center justify-center rounded-ds-md bg-[var(--accent)] text-[var(--on-accent)] transition-opacity hover:opacity-90 disabled:bg-[var(--surface-3)] disabled:text-[var(--muted)] ${FOCUS}`
        : `ml-1 flex h-control-md w-control-md shrink-0 items-center justify-center rounded-ds-pill bg-[var(--primary)] text-[var(--on-primary)] transition-opacity disabled:bg-[var(--surface-3)] disabled:text-[var(--muted)] ${FOCUS}`}
    >
      <ArrowUp className="h-4 w-4" />
    </button>
  );
  return (
    <div data-tour="composer" className={studio ? undefined : "rounded-ds-lg border border-[var(--line)] bg-[var(--surface-2)] p-2"}>
      {!studio && context ? <div className="flex flex-wrap items-center gap-1 px-1 pb-2">{context}</div> : null}
      <div className={studio
        ? "grid grid-cols-[var(--control-md)_minmax(0,1fr)_auto] items-center gap-1 rounded-ds-lg border border-[color-mix(in_srgb,var(--line-strong)_52%,var(--line))] bg-[var(--surface)] p-2 shadow-[var(--shadow-frame)] focus-within:border-[var(--accent)] focus-within:ring-4 focus-within:ring-[var(--accent-tint)]"
        : "rounded-ds-lg border border-[var(--line)] bg-[var(--surface)] px-2 pb-2 pt-3 shadow-[var(--shadow-frame)] focus-within:border-[var(--accent)] focus-within:ring-4 focus-within:ring-[var(--accent-tint)]"}>
        {studio && <div>{attach}</div>}
        <label className={studio ? "flex min-w-0 flex-1 self-center" : undefined}>
          <span className="sr-only">{label}</span>
          <textarea
            ref={(node) => {
              area.current = node;
              if (typeof textareaRef === 'function') textareaRef(node);
              else if (textareaRef) (textareaRef as MutableRefObject<HTMLTextAreaElement | null>).current = node;
            }}
            rows={autoGrow || studio ? 1 : 2}
            style={studio ? { maxHeight: 'min(30dvh, calc(var(--space-8) * 8))' } : autoGrow ? { maxHeight: 'calc(var(--space-6) * 7)' } : undefined}
            value={value}
            onChange={(e) => onChange(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                if (value.trim()) onSend();
              }
            }}
            placeholder={placeholder}
            className="w-full resize-none bg-transparent px-1 text-body text-[var(--ink)] placeholder:text-[var(--muted)] focus:outline-none"
          />
        </label>
        {studio ? send : <div className="flex items-center gap-1">
          {attach ? <div className="flex shrink-0">{attach}</div> : null}
          <div className="flex min-w-0 flex-1 items-center">{model}</div>
          {access ? <div className="flex min-w-0 shrink items-center">{access}</div> : null}
          {send}
        </div>}
      </div>
      {metadata}
      {onStartEmpty && !value.trim() && <button type="button" onClick={onStartEmpty}
        className={`rounded-ds-sm px-2 py-1 text-body-sm text-[var(--ink-2)] hover:bg-[var(--surface-3)] ${FOCUS}`}>Start empty session</button>}
    </div>
  );
}
