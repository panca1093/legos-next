import { ArrowUp, Check, ChevronDown, Clock, Copy, CornerDownRight, Pencil, Split, Square } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { useLayoutEffect, useRef, useId, useState } from 'react';
import type { ButtonHTMLAttributes, MutableRefObject, ReactNode, Ref } from 'react';
import { FOCUS, MENU, MENU_ITEM, useMenu } from './OnboardingV3';
import { AgentIcon } from './AgentIcon';
import { ENGINES } from '../data/initialData';
import type { EngineId } from '../types/studio';
import { HARNESS_EFFORTS } from '../data/agentHome';
import type { AgentProfile } from '../types/studio';

// A function, not a const: OnboardingV3 imports this file through OrchestratorChat, so FOCUS is not ready at load.
const chip = () => `inline-flex h-[28px] min-w-0 max-w-full items-center gap-2 rounded-ds-sm px-2 text-body-sm text-[var(--ink-2)] transition-colors hover:bg-[var(--surface-3)] hover:text-[var(--ink)] aria-expanded:bg-[var(--surface-3)] ${FOCUS}`;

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
  const [down, setDown] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const listId = useId();
  const current = agents.find((agent) => agent.id === value);
  const member = (agent: AgentProfile) => !spaceName || agent.spaces.includes(spaceName);
  const ordered = [...agents.filter(member), ...agents.filter((agent) => !member(agent))];
  const shown = ordered.filter((agent) => agent.name.toLowerCase().includes(query.trim().toLowerCase()));
  const inside = shown.filter(member);
  const outside = shown.filter((agent) => !member(agent));
  const at = Math.min(active, shown.length - 1);
  const heading = 'px-3 py-1 text-label font-medium text-[var(--muted)]';
  const close = () => { setOpen(false); setTimeout(() => rootRef.current?.querySelector('button')?.focus()); };
  const pick = (id: string) => { onChange(id); close(); };
  const toggle = () => {
    if (open) return setOpen(false);
    setQuery('');
    setActive(Math.max(0, ordered.findIndex((agent) => agent.id === value)));
    setDown(window.innerHeight - (rootRef.current?.getBoundingClientRect().bottom ?? 0) > 320);
    setOpen(true);
  };
  const row = (agent: AgentProfile) => {
    const i = shown.indexOf(agent);
    return (
      <div key={agent.id} id={`${listId}${i}`} role="option" aria-selected={agent.id === value} className={`${MENU_ITEM} ${i === at ? 'bg-[var(--surface-3)]' : ''}`}
        onMouseDown={(e) => e.preventDefault()} onMouseMove={() => setActive(i)} onClick={() => pick(agent.id)}>
        <AgentIcon agent={agent} size="xs" showTooltip={false} />
        <span className="min-w-0 flex-1 truncate">{agent.name}</span>
        {agent.id === value ? <Check className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" aria-hidden /> : null}
      </div>
    );
  };
  return (
    <div ref={rootRef} className="relative min-w-0" onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); }}>
      <ComposerChip chevron={false} aria-label="Agent" aria-expanded={open} onClick={toggle}
        label={current
          ? <span className="flex items-center gap-1"><AgentIcon agent={current} size="xs" showTooltip={false} /><span className="font-medium text-[var(--ink)]">{current.name}</span></span>
          : 'Pick an agent'} />
      {open ? (
        <div className={`absolute left-0 z-30 w-60 rounded-ds-lg bg-[var(--surface)] p-2 shadow-[var(--shadow-pop)] ${down ? 'top-full mt-2' : 'bottom-full mb-2'}`}>
          <label className="mb-1 flex rounded-ds-sm bg-[var(--surface-2)] px-2 py-1">
            <input data-ds-raw="combobox search" type="text" role="combobox" aria-label="Search agents" aria-expanded aria-controls={listId}
              aria-activedescendant={shown.length ? `${listId}${at}` : undefined} autoFocus value={query} placeholder="Change agent…"
              className="min-w-0 flex-1 bg-transparent py-1 text-body-sm text-[var(--ink)] outline-none placeholder:text-[var(--muted)]"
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
          </label>
          <div id={listId} role="listbox" aria-label="Agents" className="overflow-y-auto" style={{ maxHeight: 'calc(var(--space-8) * 8)' }}>
            {spaceName && !query ? <div className={heading}>In this space</div> : null}
            {inside.map(row)}
            {spaceName && !query && !inside.length ? <p className="px-3 py-1 text-label text-[var(--muted)]">No agents yet</p> : null}
            {outside.length ? <>
              <div className={`${heading} mt-1 pt-2`}>Add to {spaceName}</div>
              {outside.map(row)}
            </> : null}
            {query && !shown.length ? <p className="px-3 py-1 text-label text-[var(--muted)]">No agent matches</p> : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}

/** One quiet word that opens sideways into the levels, and closes again on a pick. */
export function EffortPicker({ engine }: { engine: EngineId }) {
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState<Partial<Record<EngineId, string>>>({});
  const levels = HARNESS_EFFORTS[engine];
  const value = picked[engine] ?? 'Medium';
  if (!levels.length) return null;
  if (!open) return <ComposerChip chevron={false} aria-label="Effort" aria-expanded={false} onClick={() => setOpen(true)} label={levels.includes(value) ? value : 'Effort'} />;
  return (
    <div role="group" aria-label="Effort" tabIndex={-1} ref={(el) => { if (el && !el.contains(document.activeElement)) el.focus(); }} className="flex animate-[effort-in_.18s_ease-out] flex-wrap items-center justify-end gap-1 motion-reduce:animate-none"
      onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); }}
      onKeyDown={(e) => { if (e.key === 'Escape') setOpen(false); }}>
      {levels.map((level) => (
        <button key={level} type="button" aria-pressed={level === value} autoFocus={level === value}
          onClick={() => { setPicked((all) => ({ ...all, [engine]: level })); setOpen(false); }}
          className={`rounded-ds-pill px-2 py-1 text-body-sm ${FOCUS} ${level === value ? 'bg-[var(--surface-3)] text-[var(--ink)]' : 'text-[var(--muted)] hover:text-[var(--ink)]'}`}>
          {level}
        </button>
      ))}
    </div>
  );
}

/** Where the work runs, as quiet text beside the agent: not a control, so it has no chip styling. */
export function WorkContext({ icon: Icon, children }: { icon: LucideIcon; children: ReactNode }) {
  return (
    <span className="flex min-w-0 items-center gap-1 px-1 text-body-sm text-[var(--muted)]">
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

/** A message waiting for the running turn, at the end of the chat. Steer stops the turn and sends everything waiting. */
export function QueuedMessage({ text, onEdit, onSteer, steerLabel = 'Steer' }: { text: string; onEdit: () => void; onSteer?: () => void; steerLabel?: string }) {
  const act = (Icon: LucideIcon, label: string, title: string, run: () => void) => (
    <button type="button" onClick={run} title={title} className={`group inline-flex h-6 min-w-6 items-center justify-center rounded-ds-pill px-1 text-label font-medium text-[var(--muted)] transition duration-[160ms] ease-out hover:-translate-y-px hover:bg-[var(--surface)] hover:text-[var(--ink)] hover:shadow-[var(--shadow-frame)] active:translate-y-0 motion-reduce:transform-none motion-reduce:transition-none ${FOCUS}`}>
      <Icon className="h-3 w-3" aria-hidden />
      <span className="grid grid-cols-[0fr] opacity-0 transition-all duration-[160ms] ease-out group-hover:grid-cols-[1fr] group-hover:opacity-100 group-focus-visible:grid-cols-[1fr] group-focus-visible:opacity-100 motion-reduce:transition-none">
        <span className="min-w-0 overflow-hidden whitespace-nowrap"><span className="px-1">{label}</span></span>
      </span>
    </button>
  );
  return (
    <div className="group/msg relative grid justify-items-end gap-1" role="group" aria-label="Queued message">
      <div className="flex max-w-[78%] min-w-0 items-center justify-end gap-2">
        <span className="inline-flex shrink-0 items-center gap-1 text-label text-[var(--muted)]"><Clock className="h-3 w-3" aria-hidden />Queued</span>
        <div className="min-w-0 text-body text-[var(--ink-2)]">{text}</div>
      </div>
      <div className={`right-0 flex ${ON_MESSAGE_HOVER}`}>
        {act(Pencil, 'Edit', 'Take it back into the message box', onEdit)}
        {onSteer ? act(CornerDownRight, steerLabel, 'Stop this turn and send now', onSteer) : null}
      </div>
    </div>
  );
}

/** Shown while the pointer or keyboard is on the message (`group/msg relative`), in the gap below it; always on touch. */
const ON_MESSAGE_HOVER = '[@media(hover:hover)]:absolute [@media(hover:hover)]:top-full [@media(hover:hover)]:opacity-0 transition-opacity group-hover/msg:!opacity-100 group-has-[:focus-visible]/msg:!opacity-100';

/** When an agent finished, under its message. */
export function AgentMessageTime({ time }: { time: string }) {
  return <div className={`left-0 flex h-6 items-center text-label text-[var(--muted)] ${ON_MESSAGE_HOVER}`}>{messageTime(time)}</div>;
}

/** "5 minutes ago" within the hour, the clock time after that. */
export function messageTime(time: string) {
  const [hours, minutes] = time.split(':').map(Number);
  const now = new Date();
  const passed = now.getHours() * 60 + now.getMinutes() - (hours * 60 + minutes);
  if (!(passed >= 0 && passed < 60)) return time;
  return passed < 1 ? 'just now' : `${passed} minute${passed === 1 ? '' : 's'} ago`;
}

/** A message the user sent, with when it was sent and Fork, Edit and Copy under it. */
export function SentMessage({ text, time, onEdit, onFork }: { text: string; time?: string; onEdit: () => void; onFork: () => void }) {
  const [copied, setCopied] = useState(false);
  const act = (Icon: LucideIcon, label: string, hint: string | null, run: () => void, turn = '') => (
    <button type="button" onClick={run} aria-label={label} className={`group relative inline-flex h-6 w-6 items-center justify-center rounded-ds-sm hover:bg-[var(--surface-3)] hover:text-[var(--ink)] ${FOCUS}`}>
      <Icon className={`h-3.5 w-3.5 ${turn}`} aria-hidden />
      <span role="tooltip" className="pointer-events-none invisible absolute bottom-full right-0 z-30 mb-2 grid w-max max-w-[220px] gap-1 rounded-ds-sm bg-[var(--primary)] p-2 text-left text-label text-[var(--on-primary)] opacity-0 transition-opacity group-hover:visible group-hover:opacity-100 group-hover:delay-[250ms] group-focus-visible:visible group-focus-visible:opacity-100">
        <strong className="font-semibold">{label}</strong>
        {hint ? <span className="font-normal">{hint}</span> : null}
      </span>
    </button>
  );
  return (
    <div className="group/msg relative animate-msg-rise flex flex-col items-end gap-1">
      <div className="max-w-[78%] rounded-ds-lg bg-[var(--surface-3)] px-4 py-2 text-body leading-6 text-[var(--ink)]">{text}</div>
      <div className={`right-0 flex items-center text-[var(--muted)] ${ON_MESSAGE_HOVER}`}>
        {time ? <span className="mr-1 text-label">{messageTime(time)}</span> : null}
        {act(Split, 'Fork', 'Starts a new session with the chat up to here, in the same worktree.', onFork, 'rotate-90')}
        {act(Pencil, 'Edit', 'Puts the text in the message box to send as a new message.', onEdit)}
        {act(copied ? Check : Copy, copied ? 'Copied' : 'Copy', null, () => {
          navigator.clipboard?.writeText(text).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1600); }, () => {});
        })}
      </div>
    </div>
  );
}

export function Composer({ value, onChange, onSend, label, placeholder, context, attach, model, access, textareaRef, autoGrow, studio, sendLabel, onStop, onStartEmpty }: {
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
  /** Pass only while an agent works: an empty box then shows Stop instead of Send. */
  onStop?: () => void;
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
  const stop = value.trim() ? undefined : onStop;
  const send = (
    <button
      type="button"
      onClick={stop ? (e) => { if (e.detail < 2) stop(); } : onSend}
      disabled={!stop && !value.trim()}
      aria-label={stop ? 'Stop turn' : sendLabel || 'Send'}
      className={studio
        ? `relative flex h-control-md w-control-md shrink-0 items-center justify-center rounded-ds-md ${stop ? 'bg-[var(--danger-tint)] text-[var(--danger)]' : 'bg-[var(--accent)] text-[var(--on-accent)]'} transition duration-[180ms] ease-out hover:opacity-90 disabled:bg-[var(--surface-3)] disabled:text-[var(--muted)] ${FOCUS}`
        : `relative ml-1 flex h-control-md w-control-md shrink-0 items-center justify-center rounded-ds-pill ${stop ? 'bg-[var(--danger-tint)] text-[var(--danger)]' : 'bg-[var(--primary)] text-[var(--on-primary)]'} transition duration-[180ms] ease-out disabled:bg-[var(--surface-3)] disabled:text-[var(--muted)] ${FOCUS}`}
    >
      <ArrowUp className={`h-4 w-4 transition duration-[180ms] ease-out ${stop ? '-translate-y-2 scale-60 opacity-0' : ''}`} />
      <Square aria-hidden className={`absolute inset-0 m-auto h-3 w-3 fill-current transition duration-[180ms] ease-out ${stop ? '' : 'scale-x-20 scale-y-140 opacity-0'}`} />
    </button>
  );
  return (
    <div data-tour="composer" className={studio ? undefined : "rounded-ds-lg border border-[var(--line)] bg-[var(--surface-2)] p-2"}>
      {!studio && context ? <div className="flex flex-wrap items-center gap-1 px-1 pb-2">{context}</div> : null}
      <div className={studio
        ? "grid grid-cols-[var(--control-md)_minmax(0,1fr)_auto] items-center gap-1 rounded-ds-lg border border-[color-mix(in_srgb,var(--line-strong)_52%,var(--line))] bg-[var(--surface)] p-2 shadow-[var(--shadow-pop)] focus-within:border-[var(--accent)] focus-within:ring-4 focus-within:ring-[var(--accent-tint)]"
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
