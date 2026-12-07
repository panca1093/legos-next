import { useEffect, useRef, useState } from 'react';
import { ArrowRight, GitBranch } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { errorText, type Client, type Schema } from '../lib/client';
import type { BranchList, SessionTarget, Tab } from '../lib/conversations';
import { sessionTab, type Tree } from './WorkspaceSidebar';

type Mode = 'branch' | 'reuse' | 'checkout';

export function NewSessionView({ api, trees, agents, target, onClose, onCreated }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; target: SessionTarget;
  onClose: () => void; onCreated: (tab: Tab) => void;
}) {
  const [full, setFull] = useState(false);
  const [spaceId, setSpaceId] = useState(target.spaceId);
  const [sourceId, setSourceId] = useState(target.sourceId || '');
  const [catalog, setCatalog] = useState<BranchList>();
  const [mode, setMode] = useState<Mode>('branch');
  const [branch, setBranch] = useState('');
  const [leadId, setLeadId] = useState('');
  const [title, setTitle] = useState('');
  const [prompt, setPrompt] = useState('');
  const [created, setCreated] = useState<Tab>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const sentPrompt = useRef<{ text: string; key: string } | null>(null);

  const tree = trees.find((tree) => tree.space?.id === spaceId);
  const repos = tree?.repos || [];
  const leads = agents.filter((agent) => agent.id && tree?.space?.agent_ids?.includes(agent.id));
  const lead = leadId || leads.find((agent) => agent.id === tree?.space?.lead_agent_id)?.id || leads[0]?.id || '';
  const branches = catalog?.items || [];
  const worktree = branches.find((item) => item.name === branch)?.worktree_id;
  const quick = !!target.branch && !full && !!catalog && mode !== 'branch';
  const submitDisabled = saving || (!created && (!lead || (!!sourceId && (!catalog || !branch || (mode === 'reuse' && !worktree)))));
  const options = branches.filter((item) => mode === 'branch'
    || (mode === 'checkout' ? item.name === catalog?.current_branch : Boolean(item.worktree_id)));

  useEffect(() => {
    if (!sourceId) return;
    let running = true;
    api.request<BranchList>(`/sources/${sourceId}/branches`).then(({ data }) => {
      if (!running) return;
      const preset = sourceId === target.sourceId ? target.branch : undefined;
      const selected = (data.items || []).find((item) => item.name === preset);
      if (preset && !selected) {
        setError('This branch is no longer available. Reopen it from the workspace tree.');
        return;
      }
      setCatalog(data);
      setBranch(selected?.name || data.current_branch || data.items?.[0]?.name || '');
      setMode(selected?.worktree_id ? 'reuse' : selected?.name && selected.name === data.current_branch ? 'checkout' : 'branch');
    }).catch((error) => { if (running) setError(errorText(error)); });
    return () => { running = false; };
  }, [api, sourceId, target.branch, target.sourceId]);

  function switchSource(id: string) {
    setSourceId(id);
    setCatalog(undefined);
    setBranch('');
    setMode('branch');
    setFull(true);
    setError('');
  }

  function switchMode(next: Mode) {
    setMode(next);
    setBranch(next === 'checkout' ? catalog?.current_branch || ''
      : next === 'reuse' ? branches.find((item) => item.worktree_id)?.name || ''
        : catalog?.current_branch || branches[0]?.name || '');
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (saving) return;
    setSaving(true);
    setError('');
    try {
      let tab = created;
      if (!tab) {
        const { data } = await api.request<Schema['Session']>(`/spaces/${spaceId}/sessions`, 'POST', {
          title: title.trim(), lead_agent_id: lead,
          mode: sourceId ? mode : 'none', source_id: sourceId || undefined,
          branch: sourceId && mode === 'checkout' ? branch : undefined,
          from_branch: sourceId && mode === 'branch' ? branch : undefined,
          worktree_id: sourceId && mode === 'reuse' ? worktree : undefined,
        });
        tab = sessionTab(data) || undefined;
        if (!tab) throw new Error('The daemon did not return a session ID');
        setCreated(tab);
      }
      const text = prompt.trim();
      if (text) {
        if (sentPrompt.current?.text !== text) sentPrompt.current = { text, key: crypto.randomUUID() };
        await api.request(`/sessions/${tab.id}/messages`, 'POST', { text }, { 'Idempotency-Key': sentPrompt.current.key });
      }
      onCreated(tab);
      onClose();
    } catch (error) { setError(errorText(error)); }
    finally { setSaving(false); }
  }

  function close() {
    if (saving) return;
    if (created) onCreated(created);
    onClose();
  }

  if (quick) return <section className="session-view" aria-labelledby="new-session-title">
    <form className="session-form session-form-quick" onSubmit={submit}>
      <header>
        <h1 id="new-session-title">New session</h1>
        <p className="session-target"><GitBranch size={14} aria-hidden />
          <span className="font-mono">{repos.find(({ source }) => source?.id === sourceId)?.source?.name} · {branch}</span>
          <button type="button" disabled={saving || !!created} onClick={() => setFull(true)}>Change</button>
        </p>
      </header>
      <fieldset>
        <legend>Lead agent</legend>
        <div className="session-leads">
          {leads.map((agent) => <button type="button" className="secondary-button" key={agent.id}
            aria-pressed={lead === agent.id} disabled={saving || !!created} onClick={() => setLeadId(agent.id || '')}>
            <AgentIcon agent={agent} size="xs" showTooltip={false} />{agent.name}
          </button>)}
        </div>
      </fieldset>
      <label>First message (optional)<textarea value={prompt} maxLength={20_000} rows={3}
        placeholder="Describe a goal, bug, or question…" onChange={(event) => setPrompt(event.target.value)} /></label>
      {error && <p role="alert" className="form-error">{error}</p>}
      <footer>
        <button type="button" className="secondary-button" disabled={saving} onClick={close}>{created ? 'Open session' : 'Cancel'}</button>
        <button type="submit" className="primary-button" disabled={submitDisabled}>
          {created ? 'Retry message' : 'Start session'}<ArrowRight size={14} aria-hidden />
        </button>
      </footer>
    </form>
  </section>;

  return <section className="session-view" aria-labelledby="new-session-title">
    <form className="session-form" onSubmit={submit}>
      <header>
        <h1 id="new-session-title">{target.branch ? `New session on ${target.branch}` : 'Start a new session'}</h1>
      </header>
      <div className="session-fields">
        <label>Space<select value={spaceId} required disabled={!!created} onChange={(event) => {
          setSpaceId(event.target.value); setLeadId(''); switchSource('');
        }}>
          {trees.map(({ space }) => <option value={space?.id} key={space?.id}>{space?.name}</option>)}
        </select></label>
        {(repos.length > 0 || sourceId) && <label>Repository
          <select value={sourceId} disabled={!!created} onChange={(event) => switchSource(event.target.value)}>
            <option value="">No repository</option>
            {repos.map(({ source }) => <option value={source?.id} key={source?.id}>{source?.name}</option>)}
          </select>
        </label>}
        {sourceId && !catalog && !error && <p role="status">Loading branches…</p>}
        {sourceId && catalog && <>
          <label>Checkout<select value={mode} disabled={!!created} onChange={(event) => switchMode(event.target.value as Mode)}>
            <option value="branch">New worktree</option>
            <option value="checkout" disabled={!catalog.current_branch}>Active checkout</option>
            <option value="reuse" disabled={!branches.some((item) => item.worktree_id)}>Reuse worktree</option>
          </select></label>
          <label>{mode === 'branch' ? 'Base branch' : 'Branch'}<select value={branch} required disabled={!!created}
            onChange={(event) => setBranch(event.target.value)}>
            {options.map(({ name }) => <option value={name} key={name}>{name}</option>)}
          </select></label>
        </>}
        <label>Lead agent<select value={lead} disabled={!!created} required onChange={(event) => setLeadId(event.target.value)}>
          {!leads.length && <option value="">Add a lead agent to this space</option>}
          {leads.map((agent) => <option value={agent.id} key={agent.id}>{agent.name}</option>)}
        </select></label>
        <label>Session title (optional)<input value={title} maxLength={120} readOnly={!!created} onChange={(event) => setTitle(event.target.value)} /></label>
        <label>First message (optional)<textarea value={prompt} maxLength={20_000} rows={3} onChange={(event) => setPrompt(event.target.value)} /></label>
        {error && <p role="alert" className="form-error">{error}</p>}
      </div>
      <footer>
        <button type="button" className="secondary-button" disabled={saving} onClick={close}>{created ? 'Open session' : 'Cancel'}</button>
        <button type="submit" className="primary-button" disabled={submitDisabled}>
          {created ? 'Retry message' : 'Create session'}
        </button>
      </footer>
    </form>
  </section>;
}
