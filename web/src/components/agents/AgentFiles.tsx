import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { BookOpen, Fingerprint, ListChecks } from 'lucide-react';
import { Button, DiffView, IconButton } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Page, type Schema } from '../../lib/client';
import { Markdown } from '../ui/Markdown';

export type AgentFileName = 'SOUL.md' | 'AGENTS.md';
export type AgentDocumentName = AgentFileName | `skills/${string}/SKILL.md`;
export type AgentFileTab = { kind: 'agentfile'; id: string; key: string; label: string; name: AgentDocumentName };
type Skill = Schema['AgentSkill'];

type IdentityFile = {
  name: AgentFileName;
  text: string;
  hash: string;
  folder: string;
  truncated: boolean;
};

type Draft = { base: IdentityFile; text: string; newer?: IdentityFile; role?: string };
type SkillDraft = { files: Record<string, string>; text: string; canEdit: boolean };
export const AGENT_FILES: AgentFileName[] = ['SOUL.md', 'AGENTS.md'];
const muted = 'text-body-sm text-[var(--ink-muted)]';

export const skillFileName = (skill: Skill): AgentDocumentName => `skills/${skill.slug}/SKILL.md`;

export function documentInfo(name: AgentDocumentName, skill?: Skill) {
  if (name === 'SOUL.md') return { label: 'Identity', detail: 'Who this agent is', icon: Fingerprint };
  if (name === 'AGENTS.md') return { label: 'Ways of working', detail: 'Rules it follows on every task', icon: ListChecks };
  return { label: skill?.name || name.split('/')[1], detail: skill?.private ? 'A skill only this agent has' : 'Shared skill', icon: BookOpen };
}

// Kept outside the views so an unsaved draft survives Escape, closing the popup and switching tabs.
const kept = new WeakMap<Client, Map<string, unknown>>();
const watchers = new Set<() => void>();
function watch(notify: () => void) {
  watchers.add(notify);
  return () => { watchers.delete(notify); };
}
function useKept<T>(api: Client, key: string) {
  const value = useSyncExternalStore(watch, () => kept.get(api)?.get(key) as T | undefined);
  const set = useCallback((next: (prior: T | undefined) => T) => {
    const map = kept.get(api) ?? new Map<string, unknown>();
    kept.set(api, map.set(key, next(map.get(key) as T | undefined)));
    watchers.forEach((notify) => notify());
  }, [api, key]);
  return [value, set] as const;
}

export function useAgentSkills(api: Client, id: string, refresh: number) {
  const [skills, setSkills] = useState<Skill[]>();
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    setError('');
    api.request<Page<Skill>>(`/agents/${id}/skills`).then(({ data }) => {
      // Skills only this agent has come first.
      if (active) setSkills([...(data.items ?? [])].sort((a, b) => Number(Boolean(b.private)) - Number(Boolean(a.private))));
    }).catch(err => { if (active) setError(errorText(err)); });
    return () => { active = false; };
  }, [api, id, refresh, attempt]);
  return { skills, error, reload: useCallback(() => setAttempt((value) => value + 1), []) };
}

function DocumentFrame({ label, file, detail, text, dirty, editing, saved, canEdit, saveDisabled, actions, footnote, children, onEdit, onStop, onCancel, onChange, onSave }: {
  label: string; file: string; detail: string; text?: string; dirty: boolean; editing: boolean; saved: boolean; canEdit: boolean; saveDisabled: boolean;
  actions?: ReactNode; footnote?: ReactNode; children?: ReactNode;
  onEdit: () => void; onStop: () => void; onCancel: () => void; onChange: (text: string) => void; onSave: () => void;
}) {
  const root = useRef<HTMLElement>(null);
  const wasEditing = useRef(editing);
  useEffect(() => {
    if (wasEditing.current && !editing) root.current?.querySelector<HTMLButtonElement>('[data-edit] button')?.focus();
    wasEditing.current = editing;
  }, [editing]);
  const state = editing ? 'Editing' : dirty ? 'Unsaved changes' : saved ? 'Saved' : detail;
  return <section ref={root} aria-label={label} className="space-y-3">
    <div className="flex min-h-control-md items-center justify-between gap-2">
      <span className={muted} title={file} role={saved && !editing ? 'status' : undefined}>{state}</span>
      {canEdit && !editing && <span className="flex items-center gap-1">
        {actions}
        <span data-edit><IconButton icon="pencil" label={`Edit ${label}`} reveal="Edit" onClick={onEdit} /></span>
      </span>}
    </div>
    {children}
    {text === undefined ? null : editing && canEdit ? <div className="animate-msg-rise space-y-3" onKeyDown={(event) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      onStop();
    }}>
      <textarea data-ds-raw="multiline document editor" autoFocus aria-label={`${label} text`} value={text} onChange={(event) => onChange(event.target.value)}
        className="block min-h-64 w-full resize-y rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-4 font-mono text-mono leading-6 text-[var(--ink)] focus-visible:outline-2 focus-visible:outline-[var(--accent)]" />
      {footnote}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <span className="mr-auto text-label text-[var(--ink-muted)]">Applies from the next message</span>
        <Button variant="quiet" size="sm" icon="x" onClick={onCancel}>Cancel</Button>
        <Button variant="accent" size="sm" icon="check" disabled={saveDisabled} onClick={onSave}>Save</Button>
      </div>
    </div> : text ? <Markdown document text={text.replace(/^---\n[\s\S]*?\n---\n/, '')} /> : <p className={muted}>{file.split('/').pop()} is empty.</p>}
  </section>;
}

function Failure({ message, onRetry }: { message: string; onRetry: () => void }) {
  return <div className="flex items-center justify-between gap-2 text-body-sm text-[var(--danger)]">
    <span role="alert">{message}</span><Button variant="quiet" size="sm" onClick={onRetry}>Retry</Button>
  </div>;
}

type DocumentProps = { api: Client; agentId: string; name: AgentDocumentName; archived: boolean; refresh: number; onSaved: () => Promise<void> };

/** One reader and editor for an agent's own files, used in the agent popup and as a tab. */
export function AgentDocument(props: DocumentProps) {
  return props.name === 'SOUL.md' || props.name === 'AGENTS.md'
    ? <IdentityDocument key={`${props.agentId}:${props.name}`} {...props} file={props.name} />
    : <SkillDocument key={`${props.agentId}:${props.name}`} {...props} />;
}

function IdentityDocument({ api, agentId: id, archived, file, refresh, onSaved }: DocumentProps & { file: AgentFileName }) {
  const path = `/agents/${id}/files/${file}`;
  const [draft, setDraft] = useKept<Draft>(api, path);
  const [editing, setEditing] = useState(false);
  const [failure, setFailure] = useState<{ message: string; save?: boolean }>();
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<'' | 'saved' | 'default'>('');
  const [attempt, setAttempt] = useState(0);
  const dirty = Boolean(draft && draft.text !== draft.base.text);

  useEffect(() => {
    let active = true;
    api.request<IdentityFile>(path).then(({ data }) => {
      if (!active) return;
      setFailure(undefined);
      setDraft(prior => prior && prior.text !== prior.base.text
        ? { ...prior, newer: prior.base.hash === data.hash ? undefined : data }
        : { base: data, text: data.text });
    }).catch(err => { if (active) setFailure({ message: errorText(err) }); });
    return () => { active = false; };
  }, [api, attempt, path, refresh, setDraft]);

  async function startFromRole() {
    if (!draft || saving) return;
    setSaving(true);
    setFailure(undefined);
    setStatus('');
    try {
      const { data } = await api.request<{ role: string; text: string }>(`/agents/${id}/soul-template`);
      if (data.text === draft.base.text) setStatus('default');
      else {
        setDraft(current => ({ ...current!, text: data.text, role: data.role }));
        setEditing(true);
      }
    } catch (err) { setFailure({ message: errorText(err) }); }
    finally { setSaving(false); }
  }

  async function save() {
    if (!draft || saving || draft.newer) return;
    setSaving(true);
    setFailure(undefined);
    setStatus('');
    const { text, role, base } = draft;
    try {
      if (role) {
        const { data: agent } = await api.request<Schema['Agent']>(`/agents/${id}`);
        if (agent.role !== role) throw new Error('Role changed. Cancel, then start from role defaults again.');
      }
      const { data } = await api.request<IdentityFile>(path, 'PUT', { text }, { 'If-Match': base.hash });
      setDraft(current => ({ base: data, text: current!.text === text ? data.text : current!.text }));
      setEditing(false);
      setStatus('saved');
      await onSaved();
    } catch (err) {
      const current = err instanceof ApiError && err.status === 409
        ? (err.problem as { current?: IdentityFile }).current : undefined;
      if (current?.hash) setDraft(previous => ({ ...previous!, newer: current }));
      else setFailure({ message: errorText(err), save: true });
    } finally { setSaving(false); }
  }

  const info = documentInfo(file);
  return <DocumentFrame label={info.label} file={file} detail={info.detail} text={draft?.text} dirty={dirty} editing={editing}
    saved={status === 'saved'} canEdit={Boolean(draft) && !archived} saveDisabled={saving || !dirty || Boolean(draft?.newer)}
    actions={file === 'SOUL.md' && !dirty && !draft?.newer
      && <IconButton icon="refresh" label="Start from role defaults" reveal disabled={saving} onClick={() => void startFromRole()} />}
    footnote={draft?.role && <p className={muted}>Applying the default for {draft.role} replaces the current SOUL.md.</p>}
    onEdit={() => { setEditing(true); setStatus(''); }} onStop={() => setEditing(false)}
    onCancel={() => { setEditing(false); setFailure(undefined); setDraft(current => ({ base: current!.newer ?? current!.base, text: (current!.newer ?? current!.base).text })); }}
    onChange={(text) => setDraft(current => ({ ...current!, text }))} onSave={() => void save()}>
    {status === 'default' && <p role="status" className={muted}>SOUL.md already uses the saved role default.</p>}
    {failure && <Failure message={failure.message} onRetry={() => failure.save ? void save() : setAttempt(count => count + 1)} />}
    {!draft && !failure && <p role="status" className={muted}>Loading {info.label}…</p>}
    {draft?.base.truncated && <p role="status" className="text-body-sm text-[var(--warn)]">Only the first {file === 'SOUL.md' ? '4,000' : '8,000'} characters reach the agent.</p>}
    {draft?.newer && <div role="status" className="space-y-2 rounded-ds-md bg-[var(--warn-tint)] p-3 text-body-sm text-[var(--warn)]">
      <p>{file} changed on disk. Your draft is still here.</p>
      <details><summary>View current file</summary>
        <pre className="max-h-40 overflow-auto whitespace-pre-wrap font-mono text-mono-sm">{draft.newer.text}</pre>
      </details>
      <div className="flex flex-wrap gap-2">
        <Button variant="quiet" size="sm" onClick={() => setDraft(current => ({ base: current!.newer!, text: current!.newer!.text }))}>Discard draft and reload</Button>
        <Button variant="quiet" size="sm" onClick={() => setDraft(current => ({ base: current!.newer!, text: current!.text, role: current!.role }))}>Keep draft for next save</Button>
      </div>
    </div>}
  </DocumentFrame>;
}

function SkillDocument({ api, agentId, name, archived, refresh }: DocumentProps) {
  const { skills, error, reload } = useAgentSkills(api, agentId, refresh);
  const skill = skills?.find((item) => skillFileName(item) === name);
  if (error) return <Failure message={error} onRetry={reload} />;
  if (!skills) return <p role="status" className={muted}>Loading skills…</p>;
  if (!skill) return <p role="status" className={muted}>This skill is no longer assigned.</p>;
  return <SkillText key={skill.hash} api={api} skill={skill} archived={archived} onSaved={reload} />;
}

function SkillText({ api, skill, archived, onSaved }: { api: Client; skill: Skill; archived: boolean; onSaved: () => void }) {
  const [draft, setDraft] = useKept<SkillDraft>(api, `skill:${skill.slug}@${skill.hash}`);
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<{ message: string; save?: boolean }>();
  const [attempt, setAttempt] = useState(0);
  const loaded = Boolean(draft);
  const saved = draft?.files['SKILL.md'] ?? '';
  const dirty = Boolean(draft && draft.text !== saved);

  useEffect(() => {
    if (loaded || !skill.slug || !skill.hash) return;
    let active = true;
    setFailure(undefined);
    api.request<{ files: Record<string, string>; skipped: string[] }>(`/skills/${encodeURIComponent(skill.slug)}/versions/${encodeURIComponent(skill.hash)}/files`)
      .then(({ data }) => {
        if (active) setDraft(() => ({ files: data.files, text: data.files['SKILL.md'] ?? '', canEdit: Boolean(skill.private) && !data.skipped.length }));
      }).catch((err) => { if (active) setFailure({ message: errorText(err) }); });
    return () => { active = false; };
  }, [api, attempt, loaded, skill.slug, skill.hash, skill.private, setDraft]);

  async function save() {
    if (!draft || saving) return;
    setSaving(true);
    setFailure(undefined);
    try {
      await api.request(`/skills/${encodeURIComponent(skill.slug!)}`, 'PUT', { files: { ...draft.files, 'SKILL.md': draft.text } });
      // This entry belongs to the old hash; the saved text is read back under its own.
      setDraft((current) => ({ ...current!, text: current!.files['SKILL.md'] ?? '' }));
      setEditing(false);
      onSaved();
    } catch (err) { setFailure({ message: errorText(err), save: true }); }
    finally { setSaving(false); }
  }

  const info = documentInfo(skillFileName(skill), skill);
  return <DocumentFrame label={info.label} file={skillFileName(skill)} detail={info.detail} text={draft?.text}
    dirty={dirty} editing={editing} saved={false} canEdit={Boolean(draft?.canEdit) && !archived} saveDisabled={saving || !dirty}
    onEdit={() => setEditing(true)} onStop={() => setEditing(false)}
    onCancel={() => { setEditing(false); setFailure(undefined); setDraft((current) => ({ ...current!, text: current!.files['SKILL.md'] ?? '' })); }}
    onChange={(text) => setDraft((current) => ({ ...current!, text }))} onSave={() => void save()}>
    {failure && <Failure message={failure.message} onRetry={() => failure.save ? void save() : setAttempt((count) => count + 1)} />}
    {!draft && !failure && <p role="status" className={muted}>Loading SKILL.md…</p>}
  </DocumentFrame>;
}

type Proposal = {
  id: string;
  before: string;
  text: string;
  reason: string;
  state: string;
};

export function useInstructionProposals(api: Client, id: string, refresh: number) {
  const [items, setItems] = useState<Proposal[]>();
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);
  const path = `/agents/${id}/instruction-proposals`;
  useEffect(() => {
    let active = true;
    api.request<Proposal[]>(path).then(({ data }) => {
      if (active) { setItems(data); setError(''); }
    }).catch((err) => { if (active) setError(errorText(err)); });
    return () => { active = false; };
  }, [api, attempt, path, refresh]);
  return { pending: items?.filter((proposal) => proposal.state === 'pending') ?? [], error, refresh: () => setAttempt((count) => count + 1) };
}

function diffLines(before: string, after: string) {
  const old = before.split('\n');
  const next = after.split('\n');
  let start = 0;
  let end = 0;
  while (start < Math.min(old.length, next.length) && old[start] === next[start]) start++;
  while (end < Math.min(old.length, next.length) - start && old.at(-end - 1) === next.at(-end - 1)) end++;
  return [
    ...old.slice(0, start).map((code, index) => ({ code, n: index + 1 })),
    ...old.slice(start, old.length - end).map((code, index) => ({ code, n: start + index + 1, t: '-' as const })),
    ...next.slice(start, next.length - end).map((code, index) => ({ code, n: start + index + 1, t: '+' as const })),
    ...next.slice(next.length - end).map((code, index) => ({ code, n: next.length - end + index + 1 })),
  ];
}

export function InstructionReview({ api, id, proposal, onResolved }: {
  api: Client;
  id: string;
  proposal: Proposal;
  onResolved: () => void;
}) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  async function resolve(action: 'approve' | 'reject') {
    setSaving(true);
    setError('');
    try {
      await api.request(`/agents/${id}/instruction-proposals/${proposal.id}/${action}`, 'POST');
      onResolved();
    } catch (err) { setError(errorText(err)); }
    finally { setSaving(false); }
  }

  return <details className="border-y border-[var(--border-subtle)] px-1 py-3">
    <summary className="cursor-pointer text-body text-[var(--ink)]">Review instructions change</summary>
    <div className="mt-2 space-y-2">
      <p className="whitespace-pre-wrap text-body-sm text-[var(--ink-muted)]">{proposal.reason}</p>
      <div className="max-h-60 overflow-auto"><DiffView path="AGENTS.md" lines={diffLines(proposal.before, proposal.text)} /></div>
      {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button variant="quiet" size="sm" disabled={saving} onClick={() => void resolve('reject')}>Reject</Button>
        <Button variant="accent" size="sm" disabled={saving} onClick={() => void resolve('approve')}>Approve</Button>
      </div>
    </div>
  </details>;
}
