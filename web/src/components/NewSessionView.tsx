import { useEffect, useRef, useState } from 'react';
import { ArrowRight, FolderGit2, GitBranch, MessageSquare } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { errorText, type Client, type Schema } from '../lib/client';
import type { BranchList, SessionTarget, Tab } from '../lib/conversations';
import { sessionTab, type Tree } from './WorkspaceSidebar';

type Mode = 'branch' | 'existing' | 'reuse' | 'checkout';

export function NewSessionView({ api, trees, agents, target, onClose, onCreated }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; target: SessionTarget;
  onClose: () => void; onCreated: (tab: Tab) => void;
}) {
  const [full, setFull] = useState(false);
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
  const quick = !!target.branch && !full && !!catalog && mode !== 'branch';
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
    setFull(true);
    setError('');
  }

  function switchMode(next: Mode) {
    setMode(next);
    setBranch(next === 'checkout' ? catalog?.current_branch || ''
      : next === 'reuse' ? branches.find((item) => item.worktree_id)?.name || ''
        : next === 'existing' ? branches.find(free)?.name || ''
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
          title: prompt.trim().length > 42 ? `${prompt.trim().slice(0, 42).trim()}…` : prompt.trim(), lead_agent_id: lead,
          mode: sourceId ? mode : 'none', source_id: sourceId || undefined,
          branch: sourceId && (mode === 'checkout' || mode === 'existing') ? branch : undefined,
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

  const chip = (on: boolean, mono = false) => `rounded-ds-md border px-3 py-2 text-label transition-colors disabled:opacity-60 ${mono ? 'font-mono' : 'font-medium'} ${on ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]' : 'border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'}`;
  const locked = saving || !!created;
  const agentPicker = (
    <div className="flex flex-wrap gap-2">
      {leads.map((agent) => (
        <button type="button" key={agent.id} aria-pressed={lead === agent.id} disabled={locked} onClick={() => setLeadId(agent.id || '')}
          className={`flex items-center gap-2 whitespace-nowrap ${chip(lead === agent.id)}`}>
          <AgentIcon agent={agent} size="xs" showTooltip={false} />{agent.name}
        </button>
      ))}
      {!leads.length && <span className="text-label text-[var(--ink-muted)]">Add a lead agent to this space</span>}
    </div>
  );
  const errorLine = error && <p role="alert" className="text-body text-[var(--danger)]">{error}</p>;
  const primary = 'flex items-center gap-2 rounded-ds-md bg-[var(--primary)] px-4 py-2 text-label font-medium text-[var(--on-primary)] transition-colors hover:bg-[var(--primary)] whitespace-nowrap disabled:opacity-40 dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]';
  const secondary = 'rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] disabled:opacity-60';

  if (quick) return (
    <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto p-8">
      <form onSubmit={submit} className="w-full max-w-xl space-y-4" aria-labelledby="new-session-title">
        <div>
          <h1 id="new-session-title" className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">New session</h1>
          <p className="mt-1 flex flex-wrap items-center gap-2 text-label text-[var(--ink-muted)]">
            <GitBranch className="h-3.5 w-3.5 text-[var(--accent)]" />
            <span className="font-mono text-[var(--ink)]">{repos.find(({ source }) => source?.id === sourceId)?.source?.name}</span>
            <span>·</span>
            <span className="font-mono text-[var(--ink)]">{branch}</span>
            <button type="button" disabled={locked} onClick={() => setFull(true)} className="ml-1 text-[var(--accent)] hover:underline">Change</button>
          </p>
        </div>
        <div className="space-y-2">
          <span className="text-label font-medium text-[var(--ink-muted)]">Agent · leads this session and brings in the others when needed</span>
          {agentPicker}
        </div>
        <div className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] focus-within:border-[var(--accent)]">
          <textarea data-ds-raw="multiline" rows={3} autoFocus value={prompt} maxLength={20_000} aria-label="First message" onChange={(event) => setPrompt(event.target.value)}
            onKeyDown={(event) => { if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) void submit(event as unknown as React.FormEvent); }}
            placeholder="Describe a goal, bug, or question…"
            className="w-full resize-none rounded-ds-md bg-transparent p-4 text-body text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none" />
          <div className="flex items-center justify-between px-3 pb-3">
            <span className="text-label text-[var(--ink-muted)]">⌘↵ to start</span>
            <button data-ds-raw="round icon button with aria-label" type="submit" aria-label={created ? 'Retry message' : 'Start session'} disabled={submitDisabled}
              className="flex h-8 w-8 items-center justify-center rounded-full bg-[var(--primary)] text-[var(--on-primary)] transition-colors hover:bg-[var(--primary)] disabled:opacity-40 dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]">
              <ArrowRight className="h-4 w-4" />
            </button>
          </div>
        </div>
        {errorLine}
        {created && <button type="button" className={secondary} onClick={close}>Open session</button>}
      </form>
    </div>
  );

  return (
    <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto p-8">
      <form onSubmit={submit} className="w-full max-w-2xl space-y-6" aria-labelledby="new-session-title">
        <div className="space-y-1">
          <h1 id="new-session-title" className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">
            {target.branch ? `New session on ${target.branch}` : 'Start a new session'}
          </h1>
          <p className="text-body text-[var(--ink-secondary)]">Attach to an existing branch/worktree or spin up an isolated git worktree so agents never collide.</p>
        </div>
        <div className="space-y-2">
          <div className="text-label font-medium text-[var(--ink-muted)]">Repository or space</div>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            {presets.map((item) => {
              const Icon = item.icon;
              const active = item.spaceId === spaceId && item.sourceId === sourceId;
              return (
                <button key={item.key} type="button" disabled={locked} aria-pressed={active}
                  onClick={() => { if (item.spaceId !== spaceId) { setSpaceId(item.spaceId); setLeadId(''); } switchSource(item.sourceId); }}
                  className={`flex items-start gap-3 rounded-ds-md border p-3 text-left transition-colors disabled:opacity-60 ${active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'}`}>
                  <Icon className={`mt-1 h-4 w-4 shrink-0 ${active ? 'text-[var(--accent)]' : 'text-[var(--ink-muted)]'}`} />
                  <div className="min-w-0">
                    <div className="truncate text-body font-semibold text-[var(--ink)]">{item.label}</div>
                    <div className="mt-1 text-label text-[var(--ink-muted)]">{item.detail}</div>
                  </div>
                </button>
              );
            })}
          </div>
        </div>
        {sourceId && !catalog && !error && <p role="status" className="text-label text-[var(--ink-muted)]">Loading branches…</p>}
        {sourceId && catalog && (
          <div className="space-y-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-label font-medium text-[var(--ink)]"><GitBranch className="h-3.5 w-3.5 text-[var(--accent)]" />Branch / worktree</span>
              <div role="tablist" aria-label="Worktree mode" className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1">
                {([['branch', 'New isolated worktree', false], ['existing', 'Existing branch', !branches.some(free)], ['reuse', 'Existing worktree', !branches.some((item) => item.worktree_id)], ['checkout', 'Active checkout', !catalog.current_branch]] as const).map(([id, text, off]) => (
                  <button data-ds-raw="tab role" key={id} type="button" role="tab" aria-selected={mode === id} disabled={locked || off} onClick={() => switchMode(id)}
                    className={`whitespace-nowrap rounded-ds-sm px-3 py-1 text-label font-medium transition-colors disabled:opacity-40 ${mode === id ? 'bg-[var(--primary)] text-[var(--on-primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]' : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
                    {text}
                  </button>
                ))}
              </div>
            </div>
            <div className="text-label text-[var(--ink-muted)]">{mode === 'branch' ? 'Base branch' : 'Branch'}</div>
            <div className="flex flex-wrap gap-2">
              {options.map(({ name }) => <button key={name} type="button" disabled={locked} aria-pressed={branch === name} onClick={() => setBranch(name || '')} className={chip(branch === name, true)}>{name}</button>)}
            </div>
          </div>
        )}
        <div className="space-y-2">
          <span className="text-label font-medium text-[var(--ink-muted)]">Lead agent</span>
          {agentPicker}
        </div>
        <label className="block space-y-2">
          <span className="text-label font-medium text-[var(--ink-muted)]">What should the team accomplish?</span>
          <textarea data-ds-raw="multiline" rows={3} value={prompt} maxLength={20_000} onChange={(event) => setPrompt(event.target.value)} placeholder="Describe a goal, bug, or question…"
            className="w-full resize-none rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-4 text-body text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none" />
        </label>
        {errorLine}
        <div className="flex items-center justify-between pt-1">
          <span className="text-label text-[var(--ink-muted)]">Space memory, MCP servers, and approval guardrails attach automatically.</span>
          <div className="flex items-center gap-2">
            <button type="button" className={secondary} disabled={saving} onClick={close}>{created ? 'Open session' : 'Cancel'}</button>
            <button type="submit" className={primary} disabled={submitDisabled}>{created ? 'Retry message' : 'Start session'}<ArrowRight className="h-3.5 w-3.5" /></button>
          </div>
        </div>
      </form>
    </div>
  );
}
