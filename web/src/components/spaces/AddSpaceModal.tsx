import { useEffect, useRef, useState } from 'react';
import { Button, Field, Icon, IconButton } from 'virtual:legos-design-system';
import { readUsdLimit } from '../../lib/budgetLimits';
import { attachRepository, errorText, type Client, type Schema } from '../../lib/client';
import type { Tree } from '../app/WorkspaceSidebar';
import '../ui/library.css';

type Listing = { path: string; parent: string | null; is_repo: boolean; entries: { name: string; is_repo: boolean }[] };

function listFolders(api: Client, path: string) {
  return api.request<Listing>(`/fs/dirs?path=${encodeURIComponent(path)}`);
}

function FolderPicker({ api, start, onPick }: { api: Client; start: string; onPick: (path: string) => void }) {
  const [listing, setListing] = useState<Listing>();
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  async function open(path: string) {
    setLoading(true);
    try {
      const { data } = await listFolders(api, path);
      setListing(data);
      setError('');
    } catch (error) { setError(errorText(error)); }
    finally { setLoading(false); }
  }
  useEffect(() => { void open(start); }, []);
  return <div className="folder-picker">
    <div className="folder-picker-head">
      <Button variant="ghost" icon="arrowLeft" size="sm" disabled={loading || !listing?.parent} onClick={() => listing?.parent && void open(listing.parent)}>Parent folder</Button>
      <span className="folder-picker-path" title={listing?.path}>{listing?.path}</span>
      {listing?.is_repo && <Button size="sm" variant="accent" disabled={loading} onClick={() => onPick(listing.path)}>Use this repository</Button>}
    </div>
    {error && <p role="alert" className="form-error">{error}</p>}
    <ul className="folder-picker-list">
      {listing?.entries.map((entry) => <li key={entry.name}>
        <button data-ds-raw="folder list row" type="button" disabled={loading} onClick={() => listing && void open(`${listing.path}/${entry.name}`)}>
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
  { id: 'local', icon: 'folder', title: 'Local folder' },
  { id: 'clone', icon: 'link', title: 'Clone URL' },
  { id: 'create', icon: 'plus', title: 'New repo' },
] as const;

function SourceCards({ value, onChange, disabled }: { value: RepoSourceMode; onChange: (next: RepoSourceMode) => void; disabled?: boolean }) {
  return <div className="source-cards" role="radiogroup" aria-label="Repository source">
    {sources.map(({ id, icon, title }) => <button data-ds-raw="selectable card with a radio role" key={id} type="button" role="radio"
      aria-checked={value === id} disabled={disabled} onClick={() => onChange(id)}>
      <Icon name={icon} size={18} />
      <span className="source-card-title">{title}</span>
    </button>)}
  </div>;
}

export function spaceInitials(name: string): string {
  return name.trim().slice(0, 2).toUpperCase() || 'SP';
}

function repoNameFromUrl(raw: string): string {
  const cleaned = raw.trim().replace(/\/+$/, '').replace(/\.git$/i, '');
  const segment = cleaned.split(/[/:]/).filter(Boolean).at(-1) || '';
  return segment || 'repository';
}

function RepositoryFolderDialog({ api, start, onPick, onClose }: {
  api: Client; start: string; onPick: (path: string) => void; onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  function close() {
    dialog.current?.close();
    onClose();
  }

  return <dialog ref={dialog} className="workspace-dialog studio-workspace-dialog"
    aria-labelledby="repository-folder-title" onCancel={(event) => {
      event.preventDefault();
      close();
    }}>
    <div className="flex max-h-[90dvh] flex-col">
      <header className="workspace-dialog-header">
        <h2 id="repository-folder-title" className="title">Choose repository folder</h2>
      </header>
      <div className="workspace-dialog-fields">
        <FolderPicker api={api} start={start} onPick={(path) => {
          dialog.current?.close();
          onPick(path);
        }} />
      </div>
      <footer className="workspace-dialog-footer">
        <Button variant="ghost" onClick={close}>Cancel</Button>
      </footer>
    </div>
  </dialog>;
}

export function SpaceIdentityFields({ disabled, badge, name, onName, color, onColor, description, onDescription }: {
  disabled?: boolean;
  badge: string;
  name: string;
  onName: (name: string) => void;
  color: (typeof emblems)[number];
  onColor: (color: (typeof emblems)[number]) => void;
  description: string;
  onDescription: (description: string) => void;
}) {
  return <>
    <fieldset className="space-title-row" disabled={disabled}>
      <span className="space-mark space-emblem-preview" data-emblem={color} aria-hidden>{badge}</span>
      <Field label="Space name" value={name} maxLength={64} placeholder="e.g. Studio launch"
        onChange={(event: React.ChangeEvent<HTMLInputElement>) => onName(event.target.value)} />
    </fieldset>
    <fieldset className="space-color-row" disabled={disabled}>
      <span className="dialog-label">Color</span>
      <div className="emblem-swatches" role="radiogroup" aria-label="Color">
        {emblems.map((item) => <button data-ds-raw="color swatch" key={item} type="button" role="radio" aria-checked={color === item} aria-label={item}
          data-emblem={item} onClick={() => onColor(item)}>
          {color === item && <Icon name="check" size={12} stroke={2.6} />}
        </button>)}
      </div>
    </fieldset>
    <fieldset disabled={disabled}>
      <Field label="Description (optional)" value={description} maxLength={280} placeholder="Website and launch checklist"
        onChange={(event: React.ChangeEvent<HTMLInputElement>) => onDescription(event.target.value)} />
    </fieldset>
  </>;
}

export function AddSpaceModal({ api, trees, agents, defaultSpaceId, chooseFolder, onClose, onSaved }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; defaultSpaceId?: string;
  chooseFolder?: () => Promise<string | null>;
  onClose: () => void; onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [mode, setMode] = useState<'space' | 'repo'>(defaultSpaceId ? 'repo' : 'space');
  const [spaceId, setSpaceId] = useState(defaultSpaceId || trees[0]?.space?.id || '');
  const [spaceName, setSpaceName] = useState('');
  const [budget, setBudget] = useState('');
  const [description, setDescription] = useState('');
  const [color, setColor] = useState<(typeof emblems)[number]>('teal');
  const [withRepo, setWithRepo] = useState(false);
  const [sourceMode, setSourceMode] = useState<RepoSourceMode>('local');
  const [repoPath, setRepoPath] = useState('');
  const [browsing, setBrowsing] = useState(false);
  const [choosingNative, setChoosingNative] = useState(false);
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

  async function openFolder() {
    setError('');
    if (!chooseFolder) {
      setBrowsing(true);
      return;
    }
    setChoosingNative(true);
    try {
      const folder = await chooseFolder();
      if (!folder) return;
      const { data } = await listFolders(api, folder);
      if (!data.is_repo) throw new Error('Choose a Git repository folder.');
      setRepoPath(data.path);
    } catch (error) { setError(errorText(error)); }
    finally { setChoosingNative(false); }
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (saving || browsing || choosingNative) return;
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

  return <><dialog ref={dialog} className="workspace-dialog studio-workspace-dialog" onCancel={(event) => {
    event.preventDefault();
    if (!saving) onClose();
  }} aria-labelledby="workspace-dialog-title">
    <form onSubmit={submit}>
      <header className="workspace-dialog-header">
        <div className="workspace-dialog-title-row">
          <Icon name={mode === 'space' ? 'spaces' : 'repo'} size={18} />
          <h2 id="workspace-dialog-title" className="title">{mode === 'space' ? 'New space' : 'Add repository'}</h2>
        </div>
        <IconButton icon="x" label="Close modal" onClick={() => { if (!saving) onClose(); }} />
      </header>
      <div className="workspace-dialog-fields">
        {mode === 'space' ? <>
          <SpaceIdentityFields disabled={locked} badge={spaceInitials(spaceName)} name={spaceName} onName={setSpaceName}
            color={color} onColor={setColor} description={description} onDescription={setDescription} />
          {!created && agents.length > 0 && <div className="space-agents-row">
            <span className="dialog-label">{agents.length === 1 ? 'Assigned agent' : 'Assigned agents'}</span>
            <div className="dialog-chips" role="group" aria-label="Assigned agents">
              {agents.map((agent) => <button data-ds-raw="toggle chip" key={agent.id} type="button" aria-pressed={picked.includes(agent.id || '')}
                onClick={() => setPicked(picked.includes(agent.id || '') ? picked.filter((id) => id !== agent.id) : [...picked, agent.id || ''])}>
                <Icon name="user" size={14} />
                <span>{agent.name}</span>
              </button>)}
            </div>
          </div>}
          <details className="space-budget-details">
            <summary>Monthly budget · {budget.trim() ? `$${budget.trim()}` : 'No limit'}</summary>
            <fieldset disabled={locked}>
              <Field className="home-budget-field" label="Monthly cap (USD)" inputMode="decimal" value={budget} placeholder="No limit"
                onChange={(event: React.ChangeEvent<HTMLInputElement>) => setBudget(event.target.value)} />
            </fieldset>
          </details>
          {!created && <label className="space-attach-row">
            <input type="checkbox" checked={withRepo} onChange={(event) => setWithRepo(event.target.checked)} />
            <Icon name="repo" size={15} />
            <span>Add a repository</span>
            <span className="space-attach-optional">Optional</span>
          </label>}
        </> : <label className="lx-field">
          <span className="lx-field-label">Space</span>
          <span className="lx-input">
            <select data-ds-raw="native select inside the design-system field frame" value={spaceId} required onChange={(event) => setSpaceId(event.target.value)}>
              {trees.map(({ space }) => <option key={space?.id} value={space?.id}>{space?.name}</option>)}
            </select>
            <Icon name="chevronDown" size={14} />
          </span>
        </label>}
        {showRepo && <fieldset className="repository-fields" disabled={saving || choosingNative}>
          <SourceCards value={sourceMode} onChange={(next) => { setSourceMode(next); setError(''); }} disabled={saving} />
          {sourceMode === 'local' ? (
            <div className="lx-field">
              <span className="lx-field-label" id="repo-folder-label">Repository folder</span>
              <button data-ds-raw="path box that opens the folder chooser" type="button" className="lx-input folder-box" aria-labelledby="repo-folder-label"
                title={repoPath || undefined} onClick={() => void openFolder()}>
                <Icon name="folder" size={14} />
                <span className={repoPath ? 'mono truncate' : 'truncate folder-box-empty'}>{repoPath || 'Choose a folder…'}</span>
                <span className="folder-box-browse">Browse</span>
              </button>
            </div>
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
        {error && <p role="alert" className="form-error">{error}</p>}
      </div>
      <footer className="workspace-dialog-footer">
        {!created && mode === 'space' && trees.length > 0 && (
          <button type="button" className="workspace-mode-switch" onClick={() => setMode('repo')}>Add repository instead</button>
        )}
        {!created && mode === 'repo' && !defaultSpaceId && (
          <button type="button" className="workspace-mode-switch" onClick={() => setMode('space')}>New space instead</button>
        )}
        <div className="workspace-footer-actions">
          <Button variant="ghost" disabled={saving} onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="accent" className="workspace-submit" disabled={saving || choosingNative || (mode === 'space' && !created && !spaceName.trim()) || ((mode === 'repo' || !!created) && !repoReady)}>
            {saving
              ? (showRepo && sourceMode === 'clone' ? 'Cloning repository…' : showRepo && sourceMode === 'create' ? 'Creating repository…' : 'Saving…')
              : (mode === 'repo' || created ? 'Add repository' : 'Create space')}
          </Button>
        </div>
      </footer>
    </form>
  </dialog>
  {browsing && <RepositoryFolderDialog api={api} start={repoPath}
    onClose={() => setBrowsing(false)} onPick={(path) => {
      setRepoPath(path);
      setBrowsing(false);
    }} />}
  </>;
}
