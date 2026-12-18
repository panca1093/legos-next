import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Button, DiffView, Icon, IconButton } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Schema } from '../lib/client';
import { ExplorerFileRow } from './Explorer';

export type AgentFileName = 'SOUL.md' | 'AGENTS.md';

type IdentityFile = {
  name: AgentFileName;
  text: string;
  hash: string;
  folder: string;
  truncated: boolean;
};

type Draft = { base: IdentityFile; text: string; newer?: IdentityFile };
const FILES: AgentFileName[] = ['SOUL.md', 'AGENTS.md'];

export function AgentFiles({ api, id, folder, local, archived, file, refresh, onOpen, onSaved }: {
  api: Client;
  id: string;
  folder?: string;
  local: boolean;
  archived: boolean;
  file: AgentFileName;
  refresh: string;
  onOpen: (file: AgentFileName) => void;
  onSaved: () => Promise<void>;
}) {
  const [drafts, setDrafts] = useState<Partial<Record<AgentFileName, Draft>>>({});
  const [errors, setErrors] = useState<Partial<Record<AgentFileName, string>>>({});
  const [saving, setSaving] = useState<AgentFileName>();
  const [attempt, setAttempt] = useState(0);
  const [folderStatus, setFolderStatus] = useState('');
  const path = `/agents/${id}/files/${file}`;
  const draft = drafts[file];
  const folderPath = folder ?? draft?.base.folder;

  useEffect(() => {
    let active = true;
    api.request<IdentityFile>(path).then(({ data }) => {
      if (!active) return;
      setErrors((current) => ({ ...current, [file]: undefined }));
      setDrafts((current) => {
        const prior = current[file];
        const next = prior && prior.text !== prior.base.text
          ? { ...prior, newer: prior.base.hash === data.hash ? undefined : data }
          : { base: data, text: data.text };
        return { ...current, [file]: next };
      });
    }).catch((err) => { if (active) setErrors((current) => ({ ...current, [file]: errorText(err) })); });
    return () => { active = false; };
  }, [api, attempt, file, path, refresh]);

  async function save() {
    if (!draft || saving) return;
    setSaving(file);
    setErrors((current) => ({ ...current, [file]: undefined }));
    try {
      const { data } = await api.request<IdentityFile>(path, 'PUT', { text: draft.text }, { 'If-Match': draft.base.hash });
      setDrafts((current) => ({ ...current, [file]: { base: data, text: data.text } }));
      await onSaved();
    } catch (err) {
      const current = err instanceof ApiError && err.status === 409
        ? (err.problem as { current?: IdentityFile }).current : undefined;
      if (current?.hash) setDrafts((drafts) => ({ ...drafts, [file]: { ...draft, newer: current } }));
      else setErrors((errors) => ({ ...errors, [file]: errorText(err) }));
    } finally { setSaving(undefined); }
  }

  async function folderAction() {
    try {
      if (local) await invoke('reveal_agent_folder', { id });
      else if (folderPath) await navigator.clipboard.writeText(folderPath);
      setFolderStatus(local ? '' : 'Path copied');
    } catch (err) { setFolderStatus(errorText(err)); }
  }

  return <section className="space-y-2" aria-label="Agent files">
    {folderPath && <div className="flex items-center justify-between gap-2 text-label text-[var(--ink-muted)]">
      <span className="min-w-0 truncate font-mono" title={folderPath}>{folderPath}</span>
      {local ? <Button variant="quiet" size="sm" onClick={() => void folderAction()}>Show in Finder</Button>
        : <IconButton icon="copy" label="Copy agent folder path" size="sm" onClick={() => void folderAction()} />}
    </div>}
    {folderStatus && <p role="status" className="text-label text-[var(--ink-muted)]">{folderStatus}</p>}
    <ul className="explorer-list" aria-label="Agent folder">
      {FILES.map((name) => <ExplorerFileRow key={name} name={name} path={name} selected={file} onOpen={() => onOpen(name)} />)}
      <li className="explorer-row"><Icon name="folder" size={14} /><span>skills/</span>
        <span className="ml-auto text-label text-[var(--ink-muted)]">Managed in Skills</span></li>
    </ul>
    {errors[file] && <div className="flex items-center justify-between gap-2 text-label text-[var(--danger)]">
      <span role="alert">{errors[file]}</span><Button variant="quiet" size="sm" onClick={() => setAttempt((count) => count + 1)}>Retry</Button>
    </div>}
    {!draft ? !errors[file] && <p role="status" className="text-label text-[var(--ink-muted)]">Loading {file}…</p> : <>
      {draft.base.truncated && <p role="status" className="text-label text-[var(--warn)]">Only the first {file === 'SOUL.md' ? '4,000' : '8,000'} characters reach the agent.</p>}
      {draft.newer && <div role="status" className="space-y-2 rounded-ds-md bg-[var(--warn-tint)] p-2 text-label text-[var(--warn)]">
        <p>{file} changed on disk. Your draft is still here.</p>
        <details><summary>View current file</summary>
          <pre className="max-h-40 overflow-auto whitespace-pre-wrap font-mono text-mono-sm">{draft.newer.text}</pre>
        </details>
        <div className="flex flex-wrap gap-2">
          <Button variant="quiet" size="sm" onClick={() => setDrafts((current) => ({
            ...current, [file]: { base: draft.newer!, text: draft.newer!.text },
          }))}>Discard draft and reload</Button>
          <Button variant="quiet" size="sm" onClick={() => setDrafts((current) => ({
            ...current, [file]: { base: draft.newer!, text: draft.text },
          }))}>Keep draft for next save</Button>
        </div>
      </div>}
      <textarea data-ds-raw="multiline identity file editor" aria-label={file} value={draft.text} rows={8}
        readOnly={archived || saving === file}
        onChange={(e) => setDrafts((current) => ({ ...current, [file]: { ...draft, text: e.target.value } }))}
        className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 font-mono text-mono-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
      {!archived && <div className="flex justify-end">
        <Button variant="accent" size="sm" disabled={Boolean(saving || draft.newer || draft.text === draft.base.text)}
          onClick={() => void save()}>Save</Button>
      </div>}
    </>}
  </section>;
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
      <p className="whitespace-pre-wrap text-label text-[var(--ink-muted)]">{proposal.reason}</p>
      <div className="max-h-60 overflow-auto"><DiffView path="AGENTS.md" lines={diffLines(proposal.before, proposal.text)} /></div>
      {error && <p role="alert" className="text-label text-[var(--danger)]">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button variant="quiet" size="sm" disabled={saving} onClick={() => void resolve('reject')}>Reject</Button>
        <Button variant="accent" size="sm" disabled={saving} onClick={() => void resolve('approve')}>Approve</Button>
      </div>
    </div>
  </details>;
}
