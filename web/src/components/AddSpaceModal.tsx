import { useEffect, useRef, useState } from 'react';
import { Button, Field, Icon, IconButton, Segmented } from 'virtual:legos-design-system';
import { readUsdLimit } from './BudgetEditor';
import { attachRepository, errorText, type Client, type Schema } from '../lib/client';
import type { Tree } from './WorkspaceSidebar';

type Listing = { path: string; parent: string | null; is_repo: boolean; entries: { name: string; is_repo: boolean }[] };

function FolderPicker({ api, start, onPick }: { api: Client; start: string; onPick: (path: string) => void }) {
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
      {listing?.is_repo && <Button size="sm" variant="accent" onClick={() => onPick(listing.path)}>Use this repository</Button>}
    </div>
    {error && <p role="alert" className="form-error">{error}</p>}
    <ul className="folder-picker-list">
      {listing?.entries.map((entry) => <li key={entry.name}>
        <button type="button" onClick={() => listing && void open(`${listing.path}/${entry.name}`)}>
          <Icon name={entry.is_repo ? 'branch' : 'folder'} size={14} />
          <span>{entry.name}</span>
          {entry.is_repo && <span className="folder-picker-tag">repo</span>}
        </button>
      </li>)}
      {listing && !listing.entries.length && <li className="folder-picker-empty">No sub-folders</li>}
    </ul>
  </div>;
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
  const [repoPath, setRepoPath] = useState('');
  const [repoName, setRepoName] = useState('');
  const leads = agents.filter((agent) => agent.can_lead);
  const [leadId, setLeadId] = useState(leads.find((agent) => agent.ready)?.id || leads[0]?.id || '');
  const [created, setCreated] = useState('');
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const [browsing, setBrowsing] = useState(false);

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
            budget_monthly_usd: readUsdLimit(budget),
            agent_ids: leadId ? [leadId] : [],
            lead_agent_id: leadId || undefined,
          });
          target = data.id;
          setCreated(target);
          onSaved();
        }
      }
      if (repoPath.trim()) {
        await attachRepository(api, target, repoPath, repoName);
        onSaved();
      }
      onClose();
    } catch (error) { setError(errorText(error)); }
    finally { setSaving(false); }
  }

  const browse = <FieldBrowse browsing={browsing} onToggle={() => setBrowsing(!browsing)} />;
  const picker = browsing && <FolderPicker api={api} start={repoPath} onPick={(path) => { setRepoPath(path); setBrowsing(false); }} />;
  const repoField = (required: boolean) => <>
    <Field mono label={required ? 'Repository path on the daemon' : 'Repository path (optional)'} value={repoPath} placeholder="~/projects/my-repo"
      trailing={browse} onChange={(event: React.ChangeEvent<HTMLInputElement>) => setRepoPath(event.target.value)} />
    {picker}
  </>;

  return <dialog ref={dialog} className="workspace-dialog" onCancel={(event) => {
    event.preventDefault();
    if (!saving) onClose();
  }} aria-labelledby="workspace-dialog-title">
    <form onSubmit={submit}>
      <header className="workspace-dialog-header">
        <h2 id="workspace-dialog-title" className="title">{mode === 'space' ? 'Create workspace space' : 'Connect git repository'}</h2>
        <IconButton icon="x" label="Close modal" onClick={() => { if (!saving) onClose(); }} />
      </header>
      <div className="workspace-dialog-fields">
        <Segmented label="Creation mode" value={mode} onChange={(value: string) => { if (!saving && !created && (value === 'space' || trees.length)) setMode(value as 'space' | 'repo'); }}
          options={[{ value: 'space', label: 'New Space', icon: 'plus' }, { value: 'repo', label: 'Add Repo to Space', icon: 'branch' }]} />
        {mode === 'space' ? <>
          <fieldset disabled={!!created || saving}>
            <Field label="Space name" value={spaceName} maxLength={64}
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => setSpaceName(event.target.value)} />
          </fieldset>
          <fieldset disabled={!!created || saving}>
            <Field className="home-budget-field" label="Monthly cap (USD)" inputMode="decimal" value={budget} placeholder="No limit"
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => setBudget(event.target.value)} />
          </fieldset>
          {leads.length > 0 && <label>Lead agent<select value={leadId} disabled={!!created} onChange={(event) => setLeadId(event.target.value)}>
            <option value="">Assign later</option>
            {leads.map((agent) => <option key={agent.id} value={agent.id}>{agent.name}</option>)}
          </select></label>}
        </> : <label>Target space<select value={spaceId} required onChange={(event) => setSpaceId(event.target.value)}>
          {trees.map(({ space }) => <option key={space?.id} value={space?.id}>{space?.name}</option>)}
        </select></label>}
        {mode === 'space' && !created && repoField(false)}
        {(mode === 'repo' || created) && <fieldset className="repository-fields">
          <div className="repository-heading"><Icon name="branch" size={14} /> Repository configuration</div>
          <Field label="Repository name (optional)" value={repoName} maxLength={128}
            onChange={(event: React.ChangeEvent<HTMLInputElement>) => setRepoName(event.target.value)} />
          {repoField(true)}
        </fieldset>}
        {error && <p role="alert" className="form-error">{error}</p>}
      </div>
      <footer className="workspace-dialog-footer">
        <Button variant="ghost" disabled={saving} onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="primary" icon="plus" disabled={saving || (mode === 'space' && !created && !spaceName.trim()) || ((mode === 'repo' || !!created) && !repoPath.trim())}>
          {mode === 'repo' || created ? 'Connect repository' : 'Create space'}
        </Button>
      </footer>
    </form>
  </dialog>;
}

function FieldBrowse({ browsing, onToggle }: { browsing: boolean; onToggle: () => void }) {
  return <Button size="sm" variant="ghost" icon="folder" onClick={onToggle}>{browsing ? 'Close' : 'Browse'}</Button>;
}
