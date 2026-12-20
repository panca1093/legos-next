import { useEffect, useRef, useState } from 'react';
import { Button, Field, Icon, IconButton, Segmented } from 'virtual:legos-design-system';
import { readUsdLimit } from './BudgetEditor';
import { attachRepository, errorText, type Client, type Schema } from '../lib/client';
import type { Tree } from './WorkspaceSidebar';
import './library.css';

type Listing = { path: string; parent: string | null; is_repo: boolean; entries: { name: string; is_repo: boolean }[] };

function FolderPicker({ api, start, onPick, disabled }: { api: Client; start: string; onPick: (path: string) => void; disabled: boolean }) {
  const [listing, setListing] = useState<Listing>();
  const [error, setError] = useState('');
  async function open(path: string) {
    try {
      const { data } = await api.request<Listing>(`/fs/dirs?path=${encodeURIComponent(path)}`);
      setListing(data);
      setError('');
    } catch (error) { setError(errorText(error)); }
  }
  useEffect(() => { void open(start); }, []);
  return <div className="folder-picker">
    <div className="folder-picker-head">
      <IconButton icon="arrowLeft" label="Parent folder" size="sm" onClick={() => listing?.parent && void open(listing.parent)} />
      <span className="folder-picker-path" title={listing?.path}>{listing?.path}</span>
      {listing?.is_repo && <Button size="sm" variant="accent" disabled={disabled} onClick={() => onPick(listing.path)}>Use this repository</Button>}
    </div>
    {error && <p role="alert" className="form-error">{error}</p>}
    <ul className="folder-picker-list">
      {listing?.entries.map((entry) => <li key={entry.name}>
        <button type="button" disabled={disabled} onClick={() => listing && void open(`${listing.path}/${entry.name}`)}>
          <Icon name={entry.is_repo ? 'branch' : 'folder'} size={14} />
          <span>{entry.name}</span>
          {entry.is_repo && <span className="folder-picker-tag">repo</span>}
        </button>
      </li>)}
      {listing && !listing.entries.length && <li className="folder-picker-empty">No sub-folders</li>}
    </ul>
  </div>;
}

const emblems = ['teal', 'blue', 'indigo', 'orange', 'slate'] as const;

type RepoSourceMode = 'local' | 'clone' | 'create';

const sources = [
  { id: 'local', icon: 'folder', title: 'Browse local', note: 'A folder on the daemon machine' },
  { id: 'clone', icon: 'link', title: 'Clone from URL', note: 'A Git SSH or HTTPS address' },
  { id: 'create', icon: 'plus', title: 'Create new repo', note: 'Start an empty repository' },
] as const;

function SourceCards({ value, onChange, disabled }: { value: RepoSourceMode; onChange: (next: RepoSourceMode) => void; disabled?: boolean }) {
  return <div className="source-cards" role="radiogroup" aria-label="Repository source">
    {sources.map(({ id, icon, title, note }) => <button data-ds-raw="selectable card with a radio role" key={id} type="button" role="radio"
      aria-checked={value === id} disabled={disabled} onClick={() => onChange(id)}>
      <Icon name={icon} size={16} />
      <span className="source-card-title">{title}</span>
      <span className="source-card-note">{note}</span>
    </button>)}
  </div>;
}

function repoNameFromUrl(raw: string): string {
  const cleaned = raw.trim().replace(/\/+$/, '').replace(/\.git$/i, '');
  const segment = cleaned.split(/[/:]/).filter(Boolean).at(-1) || '';
  return segment || 'repository';
}

export function AddSpaceModal({ api, trees, agents, defaultSpaceId, onClose, onSaved }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; defaultSpaceId?: string;
  onClose: () => void; onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [mode, setMode] = useState<'space' | 'repo'>(defaultSpaceId ? 'repo' : 'space');
  const [spaceId, setSpaceId] = useState(defaultSpaceId || trees[0]?.space?.id || '');
  const [spaceName, setSpaceName] = useState('');
  const [budget, setBudget] = useState('');
  const [description, setDescription] = useState('');
  const [color, setColor] = useState<(typeof emblems)[number]>('teal');
  const [withRepo, setWithRepo] = useState(true);
  const [sourceMode, setSourceMode] = useState<RepoSourceMode>('local');
  const [repoPath, setRepoPath] = useState('');
  const [cloneUrl, setCloneUrl] = useState('');
  const [cloneName, setCloneName] = useState('');
  const [clonePath, setClonePath] = useState('');
  const [createName, setCreateName] = useState('');
  const [createBranch, setCreateBranch] = useState('main');
  const [createPath, setCreatePath] = useState('');
  const [picked, setPicked] = useState<string[]>(() => agents.filter((agent) => agent.ready).map((agent) => agent.id || ''));
  const [created, setCreated] = useState('');
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const leadId = agents.find((agent) => agent.can_lead && agent.id && picked.includes(agent.id))?.id || '';

  useEffect(() => { dialog.current?.showModal(); }, []);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (saving) return;
    setSaving(true);
    setError('');
    try {
      let target = spaceId;
      if (mode === 'space') {
        target = created;
        if (!target) {
          const { data } = await api.request<Schema['Space'] & { id: string }>('/spaces', 'POST', {
            name: spaceName.trim(),
            description: description.trim(),
            color,
            budget_monthly_usd: readUsdLimit(budget),
            agent_ids: picked.filter(Boolean),
            lead_agent_id: leadId || undefined,
          });
          target = data.id;
          setCreated(target);
          onSaved();
        }
      }
      const hasRepoInput = sourceMode === 'local'
        ? Boolean(repoPath.trim())
        : sourceMode === 'clone'
          ? Boolean(cloneUrl.trim())
          : Boolean(createName.trim());
      if (hasRepoInput && (mode === 'repo' || withRepo)) {
        if (sourceMode === 'local') {
          await attachRepository(api, target, repoPath);
        } else if (sourceMode === 'clone') {
          await api.request(`/spaces/${target}/sources`, 'POST', {
            kind: 'repo',
            mode: 'clone',
            name: cloneName.trim() || repoNameFromUrl(cloneUrl),
            url: cloneUrl.trim(),
            ...(clonePath.trim() ? { path: clonePath.trim() } : {}),
          });
        } else {
          await api.request(`/spaces/${target}/sources`, 'POST', {
            kind: 'repo',
            mode: 'create',
            name: createName.trim(),
            base_branch: createBranch.trim() || 'main',
            ...(createPath.trim() ? { path: createPath.trim() } : {}),
          });
        }
        onSaved();
      }
      onClose();
    } catch (error) { setError(errorText(error)); }
    finally { setSaving(false); }
  }

  const showRepo = mode === 'repo' || withRepo || !!created;
  const repoReady = sourceMode === 'local'
    ? Boolean(repoPath.trim())
    : sourceMode === 'clone'
      ? Boolean(cloneUrl.trim())
      : Boolean(createName.trim());
  const locked = !!created || saving;

  return <dialog ref={dialog} className="workspace-dialog studio-workspace-dialog" onCancel={(event) => {
    event.preventDefault();
    if (!saving) onClose();
  }} aria-labelledby="workspace-dialog-title">
    <form onSubmit={submit}>
      <header className="workspace-dialog-header">
        <div>
          <h2 id="workspace-dialog-title" className="title">{mode === 'space' ? 'Create workspace' : 'Connect git repository'}</h2>
          <p className="workspace-dialog-sub">Spaces scope shared memory, repositories, agent access and monthly spend caps.</p>
        </div>
        <IconButton icon="x" label="Close modal" onClick={() => { if (!saving) onClose(); }} />
      </header>
      <div className="workspace-dialog-fields">
        <Segmented label="Creation mode" value={mode} onChange={(value: string) => { if (!saving && !created && (value === 'space' || trees.length)) setMode(value as 'space' | 'repo'); }}
          options={[{ value: 'space', label: 'New Space' }, { value: 'repo', label: 'Add Repo to Space' }]} />
        {mode === 'space' ? <>
          <fieldset className="dialog-row" disabled={locked}>
            <Field label="Space name" value={spaceName} maxLength={64} placeholder="e.g. Billing Core"
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => setSpaceName(event.target.value)} />
            <Field className="home-budget-field" label="Monthly cap (USD)" inputMode="decimal" value={budget} placeholder="No limit"
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => setBudget(event.target.value)} />
          </fieldset>
          <fieldset className="dialog-row" disabled={locked}>
            <Field label="Description" value={description} maxLength={280} placeholder="Scope of repos, docs, and memory"
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => setDescription(event.target.value)} />
            <div className="dialog-agents">
              <span className="dialog-label">Emblem color</span>
              <div className="emblem-swatches" role="radiogroup" aria-label="Emblem color">
                {emblems.map((name) => <button data-ds-raw="color swatch" key={name} type="button" role="radio" aria-checked={color === name} aria-label={name}
                  data-emblem={name} onClick={() => setColor(name)} />)}
              </div>
            </div>
          </fieldset>
          {!created && <label className="dialog-check">
            <input type="checkbox" checked={withRepo} onChange={(event) => setWithRepo(event.target.checked)} />
            Connect an initial git repository now
          </label>}
        </> : <label className="lx-field">
          <span className="lx-field-label">Target space</span>
          <span className="lx-input">
            <select data-ds-raw="native select inside the design-system field frame" value={spaceId} required onChange={(event) => setSpaceId(event.target.value)}>
              {trees.map(({ space }) => <option key={space?.id} value={space?.id}>{space?.name}</option>)}
            </select>
            <Icon name="chevronDown" size={14} />
          </span>
        </label>}
        {showRepo && <fieldset className="repository-fields" disabled={saving}>
          <div className="repository-heading"><Icon name="repo" size={14} /> Repository configuration</div>
          <SourceCards value={sourceMode} onChange={(next) => { setSourceMode(next); setError(''); }} disabled={saving} />
          {sourceMode === 'local' ? (
            repoPath
              ? <div className="picked-folder"><Icon name="folder" size={14} /><span className="mono truncate" title={repoPath}>{repoPath}</span>
                <Button size="sm" variant="ghost" onClick={() => setRepoPath('')}>Change</Button></div>
              : <FolderPicker api={api} start="" onPick={setRepoPath} disabled={saving} />
          ) : sourceMode === 'clone' ? (
            <div className="space-y-3">
              <Field label="Repository URL" value={cloneUrl} maxLength={4096} placeholder="https://github.com/org/repo.git or git@github.com:org/repo.git"
                onChange={(event: React.ChangeEvent<HTMLInputElement>) => setCloneUrl(event.target.value)} />
              <div className="dialog-row">
                <Field label="Name (optional)" value={cloneName} maxLength={128} placeholder={cloneUrl ? repoNameFromUrl(cloneUrl) : 'e.g. payments-api'}
                  onChange={(event: React.ChangeEvent<HTMLInputElement>) => setCloneName(event.target.value)} />
                <Field label="Destination path (optional)" value={clonePath} maxLength={4096} placeholder="Default daemon repos folder"
                  onChange={(event: React.ChangeEvent<HTMLInputElement>) => setClonePath(event.target.value)} />
              </div>
            </div>
          ) : (
            <div className="space-y-3">
              <div className="dialog-row">
                <Field label="Repository name" value={createName} maxLength={128} placeholder="e.g. billing-api"
                  onChange={(event: React.ChangeEvent<HTMLInputElement>) => setCreateName(event.target.value)} />
                <Field label="Default branch" value={createBranch} maxLength={128} placeholder="main"
                  onChange={(event: React.ChangeEvent<HTMLInputElement>) => setCreateBranch(event.target.value)} />
              </div>
              <Field label="Destination path (optional)" value={createPath} maxLength={4096} placeholder="Default daemon repos folder"
                onChange={(event: React.ChangeEvent<HTMLInputElement>) => setCreatePath(event.target.value)} />
            </div>
          )}
        </fieldset>}
        {mode === 'space' && !created && agents.length > 0 && <div className="dialog-agents">
          <span className="dialog-label">Assigned agents</span>
          <div className="dialog-chips" role="group" aria-label="Assigned agents">
            {agents.map((agent) => <button data-ds-raw="toggle chip" key={agent.id} type="button" aria-pressed={picked.includes(agent.id || '')}
              onClick={() => setPicked(picked.includes(agent.id || '') ? picked.filter((id) => id !== agent.id) : [...picked, agent.id || ''])}>{agent.name}</button>)}
          </div>
        </div>}
        {error && <p role="alert" className="form-error">{error}</p>}
      </div>
      <footer className="workspace-dialog-footer">
        <Button variant="ghost" disabled={saving} onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="accent" icon="plus" disabled={saving || (mode === 'space' && !created && !spaceName.trim()) || ((mode === 'repo' || !!created) && !repoReady)}>
          {saving
            ? (showRepo && sourceMode === 'clone' ? 'Cloning repository…' : showRepo && sourceMode === 'create' ? 'Creating repository…' : 'Saving…')
            : (mode === 'repo' || created ? 'Connect repository' : 'Create space')}
        </Button>
      </footer>
    </form>
  </dialog>;
}
