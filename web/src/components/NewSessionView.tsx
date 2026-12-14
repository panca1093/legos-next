import { useEffect, useRef, useState } from 'react';
import { NewThreadLanding } from 'virtual:legos-design-system';
import { ArrowUp, FolderGit2, MessageSquare } from 'lucide-react';
import { errorText, type Client, type Schema } from '../lib/client';
import type { BranchList, SessionTarget, Tab } from '../lib/conversations';
import { sessionTab, type Tree } from './WorkspaceSidebar';

type Mode = 'branch' | 'existing' | 'reuse' | 'checkout';

export function NewSessionView({ api, trees, agents, target, onClose, onCreated }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; target: SessionTarget;
  onClose: () => void; onCreated: (tab: Tab) => void;
}) {
  const [spaceId, setSpaceId] = useState(target.spaceId);
  const [sourceId, setSourceId] = useState(target.sourceId || trees.find(({ space }) => space?.id === target.spaceId)?.repos[0]?.source?.id || '');
  const [catalog, setCatalog] = useState<BranchList>();
  const [mode, setMode] = useState<Mode>('branch');
  const [branch, setBranch] = useState('');
  const [leadId, setLeadId] = useState('');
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
  const submitDisabled = saving || (!created && (!lead || (!!sourceId && (!catalog || !branch || (mode === 'reuse' && !worktree)))));
  const presets = trees.flatMap(({ space, repos }) => repos.length
    ? repos.map(({ source }) => ({ key: `${space?.id}:${source?.id}`, spaceId: space?.id || '', sourceId: source?.id || '', label: source?.name || '', detail: space?.name || '', icon: FolderGit2 }))
    : [{ key: `${space?.id}:`, spaceId: space?.id || '', sourceId: '', label: space?.name || '', detail: 'No repository', icon: MessageSquare }]);
  const free = (item: { name?: string; worktree_id?: string | null }) => !item.worktree_id && item.name !== catalog?.current_branch;
  const options = branches.filter((item) => mode === 'branch' ? true
    : mode === 'existing' ? free(item) : mode === 'checkout' ? item.name === catalog?.current_branch : Boolean(item.worktree_id));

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
      setMode(selected?.worktree_id ? 'reuse' : selected?.name && selected.name === data.current_branch ? 'checkout' : selected?.name ? 'existing' : 'branch');
    }).catch((error) => { if (running) setError(errorText(error)); });
    return () => { running = false; };
  }, [api, sourceId, target.branch, target.sourceId]);

  function switchSource(id: string) {
    setSourceId(id);
    setCatalog(undefined);
    setBranch('');
    setMode('branch');
    setError('');
  }

  function switchMode(next: Mode) {
    setMode(next);
    setBranch(next === 'checkout' ? catalog?.current_branch || ''
      : next === 'reuse' ? branches.find((item) => item.worktree_id)?.name || ''
        : next === 'existing' ? branches.find(free)?.name || ''
        : catalog?.current_branch || branches[0]?.name || '');
  }

  async function submit(event?: React.FormEvent, first = prompt) {
    event?.preventDefault();
    if (saving) return;
    setSaving(true);
    setError('');
    try {
      let tab = created;
      if (!tab) {
        const { data } = await api.request<Schema['Session']>(`/spaces/${spaceId}/sessions`, 'POST', {
          title: first.trim().length > 42 ? `${first.trim().slice(0, 42).trim()}…` : first.trim(), lead_agent_id: lead,
          mode: sourceId ? mode : 'none', source_id: sourceId || undefined,
          branch: sourceId && (mode === 'checkout' || mode === 'existing') ? branch : undefined,
          from_branch: sourceId && mode === 'branch' ? branch : undefined,
          worktree_id: sourceId && mode === 'reuse' ? worktree : undefined,
        });
        tab = sessionTab(data) || undefined;
        if (!tab) throw new Error('The daemon did not return a session ID');
        setCreated(tab);
      }
      const text = first.trim();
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

  const locked = saving || !!created;
  const select = 'engine-picker-select';
  const repo = repos.find(({ source }) => source?.id === sourceId)?.source;
  const spaceName = tree?.space?.name || '';
  const flying = branches.filter((item) => item.worktree_id).length;
  const modes = [['branch', 'New worktree', false], ['existing', 'Existing branch', !branches.some(free)], ['reuse', 'Existing worktree', !branches.some((item) => item.worktree_id)], ['checkout', 'Active checkout', !catalog?.current_branch]] as const;
  const starters = repo
    ? [{ label: 'Audit this repo', sample: `Audit ${repo.name} and propose a focused goal with verification checks`, icon: 'search' as const },
      { label: 'Fix a bug', sample: 'Find and fix the most likely bug in the failing tests', icon: 'hammer' as const },
      { label: 'Plan a change', sample: `Plan the next change to ${repo.name}`, icon: 'target' as const }]
    : [{ label: 'Summarize what we know', sample: 'Synthesize the key open questions in this space', icon: 'search' as const },
      { label: 'Think together', sample: 'What would make us abandon this idea?', icon: 'brain' as const },
      { label: 'Make a plan', sample: 'Plan the next two weeks of research', icon: 'target' as const }];

  const composer = (
    <form className="composer" onSubmit={(event) => void submit(event)}>
      <div className="composer-toolbar flex-wrap" role="group" aria-label="Where this runs">
        <select data-ds-raw="native select in the composer context row" className={select} aria-label="Repository or space" disabled={locked}
          value={`${spaceId}:${sourceId}`}
          onChange={(event) => {
            const item = presets.find(({ key }) => key === event.target.value);
            if (!item) return;
            if (item.spaceId !== spaceId) { setSpaceId(item.spaceId); setLeadId(''); }
            switchSource(item.sourceId);
          }}>
          {presets.map((item) => <option key={item.key} value={item.key}>{item.label}{item.sourceId ? ` · ${item.detail}` : ''}</option>)}
        </select>
        {sourceId && catalog && <>
          <select data-ds-raw="native select in the composer context row" className={select} aria-label="Worktree mode" disabled={locked} value={mode} onChange={(event) => switchMode(event.target.value as Mode)}>
            {modes.map(([id, text, off]) => <option key={id} value={id} disabled={off}>{text}</option>)}
          </select>
          <select data-ds-raw="native select in the composer context row" className={select} aria-label={mode === 'branch' ? 'Base branch' : 'Branch'} disabled={locked} value={branch} onChange={(event) => setBranch(event.target.value)}>
            {options.map(({ name }) => <option key={name} value={name}>{name}</option>)}
          </select>
        </>}
      </div>
      <textarea data-ds-raw="multiline composer needing onKeyDown" autoFocus rows={2} value={prompt} maxLength={20_000} aria-label="First message" placeholder="What’s on your mind?"
        onChange={(event) => setPrompt(event.target.value)}
        onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); if (!submitDisabled) void submit(); } }} />
      <div className="composer-toolbar">
        <span className="flex-1" />
        <select data-ds-raw="native select in the composer toolbar" className={select} aria-label="Lead agent" disabled={locked || !leads.length} value={lead} onChange={(event) => setLeadId(event.target.value)}>
          {leads.map((agent) => <option key={agent.id} value={agent.id}>{agent.name}</option>)}
          {!leads.length && <option value="">Add a lead agent to this space</option>}
        </select>
        <button type="submit" className="send-button" aria-label={created ? 'Retry message' : 'Start session'} disabled={submitDisabled || (!created && !prompt.trim())}>
          <ArrowUp size={16} strokeWidth={2.2} aria-hidden />
        </button>
      </div>
    </form>
  );

  return (
    <div className="flex min-h-0 flex-1 overflow-y-auto px-5 py-8">
      <div className="mx-auto my-auto w-full min-w-0">
        <NewThreadLanding subject={repo ? 'repo' : 'space'}
          eyebrow={repo ? `${spaceName} · repo` : 'Space'}
          title={repo ? `What’s next for ${repo.name}?` : `What should we look into in ${spaceName}?`}
          sub={repo && catalog ? `Base ${catalog.current_branch || 'main'} · ${flying} worktrees in flight. The lead agent works in an isolated worktree and stops for your review.` : 'Share links or questions. The lead agent uses the space memory.'}
          avatar={undefined}
          composer={<>{composer}{error && <p role="alert" className="form-error">{error}</p>}
            {created && <div><button type="button" className="ghost-button" onClick={close}>Open session</button></div>}</>}
          starters={locked ? [] : starters.map(({ label, sample, icon }) => ({ label, sample, icon, onPick: () => { setPrompt(sample); void submit(undefined, sample); } }))}
          footer={<><span>Space memory, MCP servers and approval guardrails attach automatically.</span><button type="button" className="ghost-button" disabled={saving} onClick={close}>Cancel</button></>} />
      </div>
    </div>
  );
}
