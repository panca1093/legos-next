import { useEffect, useRef, useState } from 'react';
import { FolderGit2, Plus, X } from 'lucide-react';
import { Field } from 'virtual:legos-design-system';
import { readUsdLimit } from './BudgetEditor';
import { attachRepository, errorText, type Client, type Schema } from '../lib/client';
import type { Tree } from './WorkspaceSidebar';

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

  return <dialog ref={dialog} className="workspace-dialog" onCancel={(event) => {
    event.preventDefault();
    if (!saving) onClose();
  }} aria-labelledby="workspace-dialog-title">
    <form onSubmit={submit}>
      <header className="workspace-dialog-header">
        <h2 id="workspace-dialog-title">{mode === 'space' ? 'Create workspace space' : 'Connect git repository'}</h2>
        <button type="button" className="icon-button" aria-label="Close modal" disabled={saving} onClick={onClose}><X size={16} /></button>
      </header>
      <div className="workspace-dialog-fields">
        <div className="creation-mode" role="group" aria-label="Creation mode">
          <button type="button" aria-pressed={mode === 'space'} disabled={saving || !!created} onClick={() => setMode('space')}>
            <Plus size={14} aria-hidden /> New Space
          </button>
          <button type="button" aria-pressed={mode === 'repo'} disabled={saving || !!created || !trees.length}
            onClick={() => setMode('repo')}><FolderGit2 size={14} aria-hidden /> Add Repo to Space</button>
        </div>
        {mode === 'space' ? <>
          <label>Space name<input value={spaceName} maxLength={64} required readOnly={!!created}
            onChange={(event) => setSpaceName(event.target.value)} /></label>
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
        {mode === 'space' && !created && <label>Repository path (optional)
          <input className="font-mono" value={repoPath} placeholder="~/projects/my-repo" onChange={(event) => setRepoPath(event.target.value)} />
        </label>}
        {(mode === 'repo' || created) && <fieldset className="repository-fields">
          <div className="repository-heading"><FolderGit2 size={14} aria-hidden /> Repository configuration</div>
          <label>Repository name (optional)
            <input value={repoName} maxLength={128} onChange={(event) => setRepoName(event.target.value)} />
          </label>
          <label>Repository path on the daemon
            <input className="font-mono" value={repoPath} required placeholder="~/projects/my-repo"
              onChange={(event) => setRepoPath(event.target.value)} />
          </label>
        </fieldset>}
        {error && <p role="alert" className="form-error">{error}</p>}
      </div>
      <footer className="workspace-dialog-footer">
        <button type="button" className="secondary-button" disabled={saving} onClick={onClose}>Cancel</button>
        <button type="submit" className="primary-button" disabled={saving || ((mode === 'repo' || !!created) && !repoPath.trim())}>
          <Plus size={14} aria-hidden />{mode === 'repo' || created ? 'Connect repository' : 'Create space'}
        </button>
      </footer>
    </form>
  </dialog>;
}
