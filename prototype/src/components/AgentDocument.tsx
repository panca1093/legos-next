import { useState, type ReactNode } from 'react';
import { Check, Pencil, RotateCcw, X } from 'lucide-react';
import { HoverButton } from './SettingsControls';
import { BTN, FOCUS } from './OnboardingV3';

export const AGENT_DOCUMENTS = {
  'SOUL.md': { label: 'Identity', detail: 'Who this agent is' },
  'AGENTS.md': { label: 'Ways of working', detail: 'Rules it follows on every task' },
  'skills/review-checklist/SKILL.md': { label: 'review-checklist', detail: 'A skill only this agent has' },
} as const;
export type AgentDocumentName = keyof typeof AGENT_DOCUMENTS;

const inline = (text: string) => text.split(/(`[^`]+`)/).map((part, index) => part.startsWith('`')
  ? <code key={index} className="rounded-ds-xs bg-[var(--surface-hover)] px-1 font-mono text-mono">{part.slice(1, -1)}</code> : part);

function Rendered({ text }: { text: string }) {
  const body = text.replace(/^---\n[\s\S]*?\n---\n/, '').trim();
  return (
    <div className="space-y-3 text-body leading-6 text-[var(--ink-secondary)]">
      {body.split(/\n{2,}/).map((block, index): ReactNode => {
        const title = /^(#{1,3}) (.*)/.exec(block);
        if (title) return <p key={index} role="heading" aria-level={title[1].length + 3} className={`text-[var(--ink)] ${title[1].length === 1 ? 'text-title font-semibold' : 'pt-2 text-heading font-semibold'}`}>{title[2]}</p>;
        const lines = block.split('\n');
        if (lines.every((line) => /^(-|\d+\.) /.test(line))) {
          const items = lines.map((line) => <li key={line}>{inline(line.replace(/^(-|\d+\.) /, ''))}</li>);
          return lines[0].startsWith('-') ? <ul key={index} className="list-disc space-y-1 pl-5">{items}</ul> : <ol key={index} className="list-decimal space-y-1 pl-5">{items}</ol>;
        }
        return <p key={index}>{inline(block)}</p>;
      })}
    </div>
  );
}

/** One reader and editor for an agent's own files, used in the agent popup and as a tab. */
export function AgentDocument({ name, content, defaults, readOnly, onSave }: {
  name: AgentDocumentName; content: string; defaults?: string; readOnly?: boolean; onSave: (next: string) => void;
}) {
  const [draft, setDraft] = useState<string>();
  const [saved, setSaved] = useState(false);
  const editing = draft !== undefined;
  const { label } = AGENT_DOCUMENTS[name];
  return (
    <section aria-label={label} className="space-y-3">
      <div className="flex min-h-control-md items-center justify-between gap-2">
        <span className="text-body-sm text-[var(--ink-muted)]" role={saved ? 'status' : undefined}>{editing ? 'Editing' : saved ? 'Saved' : AGENT_DOCUMENTS[name].detail}</span>
        {!readOnly && !editing && (
          <span className="flex items-center gap-1">
            {defaults !== undefined && defaults !== content && <HoverButton icon={RotateCcw} label="Start from role defaults" onClick={() => setDraft(defaults)} />}
            <HoverButton icon={Pencil} label={`Edit ${label}`} text="Edit" onClick={() => { setDraft(content); setSaved(false); }} />
          </span>
        )}
      </div>
      {editing ? (
        <form className="animate-msg-rise space-y-3" onSubmit={(event) => { event.preventDefault(); onSave(draft); setDraft(undefined); setSaved(true); }}
          onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); setDraft(undefined); } }}>
          <textarea autoFocus aria-label={`${label} text`} value={draft} onChange={(event) => setDraft(event.target.value)}
            className={`min-h-64 w-full resize-y rounded-ds-md bg-[var(--surface-subtle)] p-4 font-mono text-mono leading-6 text-[var(--ink)] ${FOCUS}`} />
          <div className="flex flex-wrap items-center justify-end gap-2">
            <span className="mr-auto text-label text-[var(--ink-muted)]">Applies from the next message</span>
            <button type="button" className={BTN.quietSm} onClick={() => setDraft(undefined)}><X size={14} aria-hidden /> Cancel</button>
            <button className={BTN.accentSm} disabled={draft === content}><Check size={14} aria-hidden /> Save</button>
          </div>
        </form>
      ) : <Rendered text={content} />}
    </section>
  );
}
