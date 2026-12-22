import { useEffect, useRef, useState } from 'react';
import { Button, DiffView } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Page, type Schema } from '../lib/client';
import { CodeEditor } from './CodeEditor';
import { Markdown } from './Markdown';

export type AgentFileName = 'SOUL.md' | 'AGENTS.md';

type IdentityFile = {
  name: AgentFileName;
  text: string;
  hash: string;
  folder: string;
  truncated: boolean;
};

type Draft = { base: IdentityFile; text: string; newer?: IdentityFile };
export const AGENT_FILES: AgentFileName[] = ['SOUL.md', 'AGENTS.md'];


export function AgentFileEditor({ api, id, archived, file, refresh, onSaved, reviewChanges = false, roleDefaults = false }: {
  api: Client;
  id: string;
  archived: boolean;
  file: AgentFileName;
  refresh: string;
  onSaved: () => Promise<void>;
  reviewChanges?: boolean;
  roleDefaults?: boolean;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<Draft>();
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const [review, setReview] = useState<{ base: IdentityFile; text: string; role?: string }>();
  const [status, setStatus] = useState('');
  const [attempt, setAttempt] = useState(0);
  const path = `/agents/${id}/files/${file}`;
  const staleReview = Boolean(review && draft && review.base.hash !== draft.base.hash);

  useEffect(() => {
    if (!refresh) return;
    let active = true;
    api.request<IdentityFile>(path).then(({ data }) => {
      if (!active) return;
      setError('');
      setDraft(prior => prior && prior.text !== prior.base.text
        ? { ...prior, newer: prior.base.hash === data.hash ? undefined : data }
        : { base: data, text: data.text });
    }).catch(err => { if (active) setError(errorText(err)); });
    return () => { active = false; };
  }, [api, attempt, path, refresh]);

  async function previewRole() {
    if (!draft || saving) return;
    setSaving(true);
    setError('');
    setStatus('');
    try {
      const { data } = await api.request<{ role: string; text: string }>(`/agents/${id}/soul-template`);
      if (data.text === draft.base.text) setStatus('SOUL.md already uses the saved role default.');
      else setReview({ ...data, base: draft.base });
    } catch (err) { setError(errorText(err)); }
    finally { setSaving(false); }
  }

  async function save() {
    if (!draft || saving || staleReview || draft.newer) return;
    setSaving(true);
    setError('');
    setStatus('');
    const text = review?.text ?? draft.text;
    try {
      if (review?.role) {
        const { data: agent } = await api.request<Schema['Agent']>(`/agents/${id}`);
        if (agent.role !== review.role) {
          setReview(undefined);
          throw new Error('Role changed. Preview the new default before applying it.');
        }
      }
      const { data } = await api.request<IdentityFile>(path, 'PUT', { text }, { 'If-Match': review?.base.hash ?? draft.base.hash });
      setDraft(current => ({ base: data, text: current?.text === draft.text ? data.text : current!.text }));
      setReview(undefined);
      await onSaved();
      setStatus(`${file} saved`);
    } catch (err) {
      const current = err instanceof ApiError && err.status === 409
        ? (err.problem as { current?: IdentityFile }).current : undefined;
      if (current?.hash) {
        setDraft(previous => ({ ...previous!, newer: current }));
        setReview(undefined);
      }
      else setError(errorText(err));
    } finally { setSaving(false); }
  }

  return <section className="code-viewer" aria-label={file}>
    <div className="code-toolbar">
      <div className="flex w-full items-center justify-between gap-2">
        <span className="flex min-w-0 flex-wrap items-baseline gap-2">
          <span className="truncate font-mono text-mono">{file}</span>
          {draft && draft.text !== draft.base.text && <span className="text-body-sm text-[var(--ink-muted)]">Unsaved</span>}
        </span>
        <div className="flex flex-wrap justify-end gap-1">
          <Button variant={editing ? 'quiet' : 'primary'} size="sm" disabled={saving} onClick={() => { setEditing(false); setReview(undefined); }}>Read</Button>
          {!archived && <Button variant={editing ? 'primary' : 'quiet'} size="sm" disabled={saving} onClick={() => setEditing(true)}>Edit</Button>}
          {!archived && editing && !review && <Button variant="accent" size="sm" disabled={!draft || Boolean(saving || draft.newer || draft.text === draft.base.text)}
          onClick={() => { if (reviewChanges && draft) setReview({ text: draft.text, base: draft.base }); else void save(); }}>{reviewChanges ? 'Review changes' : 'Save'}</Button>}
        </div>
      </div>
    </div>
    {!archived && roleDefaults && file === 'SOUL.md' && !review && <div className="px-3">
      <Button variant="quiet" size="sm" disabled={!draft || saving || Boolean(draft.newer) || draft.text !== draft.base.text}
        onClick={() => void previewRole()}>Preview role defaults</Button>
    </div>}
    {roleDefaults && status && <p className="px-3 text-body-sm text-[var(--ink-secondary)]" role="status">{status}</p>}
    {draft && review && !archived && <section aria-label="Review instruction changes" className="space-y-2 p-3">
      <h4 className="text-heading">Review {file}</h4>
      {review.role && <p className="text-body-sm text-[var(--ink-secondary)]">Applying the default for {review.role} replaces the current SOUL.md.</p>}
      {staleReview && <p role="alert" className="text-body-sm text-[var(--danger)]">The file changed. Cancel and review the latest version.</p>}
      <div className="max-h-60 overflow-auto"><DiffView path={file} lines={diffLines(review.base.text, review.text)} /></div>
      <div className="flex flex-wrap gap-2">
        <Button variant="accent" size="sm" disabled={saving || staleReview || Boolean(draft.newer)} onClick={() => void save()}>Apply to file</Button>
        <Button variant="quiet" size="sm" disabled={saving} onClick={() => setReview(undefined)}>Cancel review</Button>
      </div>
    </section>}
    {error && <div className="flex items-center justify-between gap-2 text-body-sm text-[var(--danger)]">
      <span role="alert">{error}</span><Button variant="quiet" size="sm" onClick={() => setAttempt(count => count + 1)}>Retry</Button>
    </div>}
    {!draft ? !error && <p role="status" className="text-body-sm text-[var(--ink-muted)]">Loading {file}…</p> : <>
      {draft.base.truncated && <p role="status" className="text-body-sm text-[var(--warn)]">Only the first {file === 'SOUL.md' ? '4,000' : '8,000'} characters reach the agent.</p>}
      {draft.newer && <div role="status" className="space-y-2 rounded-ds-md bg-[var(--warn-tint)] p-2 text-body-sm text-[var(--warn)]">
        <p>{file} changed on disk. Your draft is still here.</p>
        <details><summary>View current file</summary>
          <pre className="max-h-40 overflow-auto whitespace-pre-wrap font-mono text-mono-sm">{draft.newer.text}</pre>
        </details>
        <div className="flex flex-wrap gap-2">
          <Button variant="quiet" size="sm" onClick={() => setDraft({ base: draft.newer!, text: draft.newer!.text })}>Discard draft and reload</Button>
          <Button variant="quiet" size="sm" onClick={() => setDraft({ base: draft.newer!, text: draft.text })}>Keep draft for next save</Button>
        </div>
      </div>}
      {!review && (editing && !archived ? <div className="flex min-h-40 flex-1 flex-col"><CodeEditor label={file} content={draft.text} language="markdown"
          onChange={archived ? undefined : text => setDraft(current => ({ ...current!, text }))} /></div>
        : <div className="min-h-0 flex-1 overflow-auto p-3"><Markdown document text={draft.text} /></div>)}
    </>}
  </section>;
}

export function AgentSkillFiles({ api, id, refresh, readOnly }: { api: Client; id: string; refresh: number; readOnly?: boolean }) {
  const [skills, setSkills] = useState<Schema['AgentSkill'][]>();
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    setError('');
    api.request<Page<Schema['AgentSkill']>>(`/agents/${id}/skills`).then(({ data }) => {
      if (active) setSkills(data.items ?? []);
    }).catch(err => { if (active) setError(errorText(err)); });
    return () => { active = false; };
  }, [api, id, refresh, attempt]);

  if (error) return <div className="flex items-center justify-between gap-2 text-label">
    <span role="alert">{error}</span><Button variant="quiet" size="sm" onClick={() => setAttempt(value => value + 1)}>Retry</Button>
  </div>;
  if (!skills) return <p role="status" className="text-body-sm text-[var(--ink-muted)]">Loading skills…</p>;
  if (!skills.length) return <p className="text-body-sm text-[var(--ink-muted)]">No skills assigned.</p>;
  return <ul className="space-y-2">{skills.map(skill => <li key={skill.slug}>
    <SkillFile key={skill.hash} api={api} skill={skill} readOnly={readOnly} onSaved={() => setAttempt(value => value + 1)} />
  </li>)}</ul>;
}

function SkillFile({ api, skill, onSaved, readOnly }: { api: Client; skill: Schema['AgentSkill']; onSaved: () => void; readOnly?: boolean }) {
  const [files, setFiles] = useState<Record<string, string>>();
  const [draft, setDraft] = useState('');
  const [canEdit, setCanEdit] = useState(false);
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const requested = useRef(false);
  const text = files?.['SKILL.md'] ?? '';
  async function load() {
    if (!skill.slug || !skill.hash || requested.current) return;
    requested.current = true;
    setError('');
    try {
      const path = `/skills/${encodeURIComponent(skill.slug)}/versions/${encodeURIComponent(skill.hash)}/files`;
      const { data } = await api.request<{ files: Record<string, string>; skipped: string[] }>(path);
      setFiles(data.files);
      setDraft(data.files['SKILL.md'] ?? '');
      setCanEdit(Boolean(skill.private) && !data.skipped.length);
    } catch (err) {
      setError(errorText(err));
      requested.current = false;
    }
  }
  async function save() {
    if (!files || saving) return;
    setSaving(true);
    setError('');
    try {
      await api.request(`/skills/${encodeURIComponent(skill.slug!)}`, 'PUT', { files: { ...files, 'SKILL.md': draft } });
      setEditing(false);
      onSaved();
    } catch (err) {
      setError(errorText(err));
    } finally { setSaving(false); }
  }
  return <details className="rounded-ds-md border border-[var(--border-subtle)] p-2" onToggle={event => {
    if (event.currentTarget.open) void load();
  }}>
    <summary className="cursor-pointer text-body">{skill.name ?? skill.slug}</summary>
    <div className="mt-2 space-y-2">
      {files && <div className="flex items-center justify-end gap-1">
        <Button variant={editing ? 'quiet' : 'primary'} size="sm" onClick={() => setEditing(false)}>Read</Button>
        {!readOnly && canEdit && <Button variant={editing ? 'primary' : 'quiet'} size="sm" onClick={() => setEditing(true)}>Edit</Button>}
        {!readOnly && editing && <Button variant="accent" size="sm" disabled={saving || draft === text} onClick={() => void save()}>Save</Button>}
      </div>}
      {error && <><p role="alert">{error}</p>{!files && <Button variant="quiet" size="sm" onClick={() => void load()}>Retry</Button>}</>}
      {!files ? !error && <p role="status" className="text-body-sm text-[var(--ink-muted)]">Loading SKILL.md…</p>
        : editing && !readOnly ? <div className="flex min-h-40 flex-col"><CodeEditor label="SKILL.md" content={draft} language="markdown" onChange={setDraft} /></div>
        : text ? <Markdown document text={text} />
        : <p className="text-body-sm text-[var(--ink-muted)]">SKILL.md unavailable.</p>}
    </div>
  </details>;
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

  return <details className="rounded-ds-md border border-[var(--border-subtle)] p-3">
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
