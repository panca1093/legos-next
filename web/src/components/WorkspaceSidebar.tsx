import { useEffect, useRef, useState } from 'react';
import { AlertCircle, Archive, ArchiveRestore, ChevronDown, ChevronRight, Circle, FolderGit2, GitBranch, Home, Loader2, MessageSquare, Plus, Search, Target } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { errorText, type Client, type Schema } from '../lib/client';
import { isCustomAgent, type BranchList, type SessionTarget, type Tab } from '../lib/conversations';

export type Tree = Schema['SpaceTree'];
type Repo = NonNullable<Tree['repos']>[number];
type Session = Schema['SessionSummary'];

export function agentTab(agent: Schema['Agent']): Tab | null {
  return agent.id ? { key: `agent:${agent.id}`, id: agent.id, label: `${agent.name} · Home Chat`, kind: 'agent', agentId: agent.id } : null;
}

export function sessionTab(session: Session): Tab | null {
  return session.id ? { key: `session:${session.id}`, id: session.id, label: session.title || 'Session', kind: 'session', agentId: session.lead_agent_id } : null;
}

function SessionStatus({ waiting, busy }: { waiting: boolean; busy?: boolean }) {
  if (waiting) return <AlertCircle size={13} className="text-[var(--warn)]" aria-label="Needs you" />;
  if (busy) return <Loader2 size={13} className="animate-spin text-[var(--accent)]" aria-label="Working" />;
  return <Circle size={11} className="text-[var(--muted)]" aria-label="Idle" />;
}

export function WorkspaceSidebar({ api, trees, agents, active, width, needs, visible, onOpen, onNew, onSpace, onSessionArchive }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; active?: string; width?: number; needs: ReadonlySet<string>; visible: boolean;
  onOpen: (tab: Tab | null) => void; onNew: (target: SessionTarget) => void; onSpace: (spaceId?: string) => void;
  onSessionArchive: (id: string, archived: boolean) => void;
}) {
  const [search, setSearch] = useState('');
  const searchInput = useRef<HTMLInputElement>(null);
  const filter = search.trim().toLocaleLowerCase();
  const matches = (text = '') => text.toLocaleLowerCase().includes(filter);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [archivesOpen, setArchivesOpen] = useState<Record<string, boolean>>({});

  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        searchInput.current?.focus();
      }
    }
    window.addEventListener('keydown', shortcut);
    return () => window.removeEventListener('keydown', shortcut);
  }, []);

  function sessionRow(session: Session) {
    const tab = sessionTab(session);
    if (!tab) return null;
    const agent = agents.find((item) => item.id === session.lead_agent_id);
    const ActionIcon = session.archived ? ArchiveRestore : Archive;
    const action = session.archived ? 'Restore session' : 'Archive session';
    return <div key={tab.key} className="space-row">
      <button type="button" className="tree-row flex-1" aria-current={tab.key === active ? 'page' : undefined} onClick={() => onOpen(tab)}>
        <SessionStatus waiting={needs.has(tab.id)} busy={session.busy} />
        {agent ? <AgentIcon agent={agent} size="xs" /> : <MessageSquare size={13} aria-hidden />}
        <span className="truncate">{tab.label}</span>
      </button>
      <button type="button" className="icon-button" data-ds-raw="archive and restore icons are outside the design system icon catalog"
        title={action} aria-label={`${action} ${tab.label}`}
        onClick={() => onSessionArchive(tab.id, !session.archived)}>
        <ActionIcon size={14} aria-hidden />
      </button>
    </div>;
  }

  const firstSpace = trees[0]?.space?.id;
  const count = trees.reduce((total, tree) => total + (tree.loose_sessions?.length || 0)
    + (tree.repos || []).reduce((subtotal, repo) => subtotal
      + (repo.worktrees || []).reduce((number, worktree) => number + (worktree.sessions?.length || 0), 0), 0), 0);

  return <aside className="workspace-sidebar" style={{ width }} aria-label="Workspace tree">
    <div className="sidebar-toolbar">
      <label className="tree-search">
        <Search size={14} aria-hidden />
        <input data-ds-raw="search box needing ref" ref={searchInput} type="search" aria-label="Filter workspace" placeholder="Search" value={search}
          onChange={(event) => setSearch(event.target.value)} />
        {!search && <kbd className="font-mono text-overline" aria-hidden>⌘K</kbd>}
      </label>
      <button type="button" className="primary-button sidebar-new" aria-label="New session" disabled={!firstSpace}
        onClick={() => firstSpace && onNew({ spaceId: firstSpace })}><Plus size={16} aria-hidden /></button>
    </div>
    <div className="sidebar-tree">
      {agents.some(isCustomAgent) && <div className="direct-agents" aria-label="Direct agents">
        {agents.filter(isCustomAgent).filter((agent) => matches(agent.name) || matches(agent.role)).map((agent) => {
          const tab = agentTab(agent);
          if (!tab) return null;
          return <button key={agent.id} type="button" className="direct-agent-row"
            aria-current={tab.key === active ? 'page' : undefined} onClick={() => onOpen(tab)}>
            <AgentIcon agent={agent} size="sm" showTooltip={false} />
            <span className="min-w-0">
              <strong className="block truncate">{agent.name}</strong>
              <small className="block truncate">{tab.key === active ? 'Home Chat' : agent.role}</small>
            </span>
            {agent.status === 'working' && <Loader2 className="ml-auto animate-spin" size={13} aria-label="Working" />}
          </button>;
        })}
      </div>}
      <div className="sidebar-group-heading">
        <h2>Spaces &amp; repos{count > 0 && ` · ${count}`}</h2>
        <button type="button" className="icon-button" aria-label="Add space or repository" onClick={() => onSpace()}><Plus size={14} aria-hidden /></button>
      </div>
      {trees.map(({ space, repos, loose_sessions, archived_sessions }) => {
        if (!space?.id) return null;
        const id = space.id;
        const whole = matches(space.name);
        const sessions = (loose_sessions || []).filter((session) => whole || matches(session.title));
        const archived = (archived_sessions || []).filter((session) => whole || matches(session.title));
        const visibleRepos = (repos || []).filter(({ source, worktrees }) => whole || matches(source?.name)
          || worktrees?.some(({ branch, sessions }) => matches(branch || '') || sessions?.some((session) => matches(session.title))));
        if (!whole && !sessions.length && !archived.length && !visibleRepos.length) return null;
        const open = !collapsed[id] || !!filter;
        const archiveOpen = !!archivesOpen[id] || !!filter;
        const spaceNeeds = (loose_sessions || []).filter((session) => session.id && needs.has(session.id)).length
          + (repos || []).flatMap((repo) => repo.worktrees || []).flatMap((tree) => tree.sessions || [])
            .filter((session) => session.id && needs.has(session.id)).length;
        return <section key={id} className="sidebar-space">
          <div className="space-row">
            <button type="button" className="tree-row flex-1" aria-expanded={open}
              onClick={() => setCollapsed((previous) => ({ ...previous, [id]: !previous[id] }))}>
              <span className="space-mark" aria-hidden>{space.icon || space.name.trim().at(0)?.toUpperCase()}</span>
              <strong className="truncate">{space.name}</strong>
              {spaceNeeds > 0 && <span className="text-[var(--warn)]" aria-label={`${spaceNeeds} sessions need you`}>{spaceNeeds}</span>}
              <ChevronRight size={13} className={`ml-auto ${open ? 'rotate-90' : ''}`} aria-hidden />
            </button>
            <button type="button" className="icon-button space-action"
              aria-label={repos?.length ? `Add repo to ${space.name}` : `New session in ${space.name}`}
              onClick={() => repos?.length ? onSpace(id) : onNew({ spaceId: id })}><Plus size={14} aria-hidden /></button>
          </div>
          {open && <div className="tree-indent">
            <button type="button" className="tree-row" aria-current={`goals:${id}` === active ? 'page' : undefined}
              onClick={() => onOpen({ key: `goals:${id}`, id, kind: 'goals', label: 'Goals chat', agentId: space.lead_agent_id || undefined })}>
              <Target size={14} aria-hidden /><span className="truncate">Goals chat</span>
            </button>
            {visibleRepos.map((repo) => repo.source?.id && <RepositoryTree key={repo.source.id} api={api} repo={repo}
              sourceId={repo.source.id} spaceId={id} filter={filter} wholeSpace={whole} agents={agents} visible={visible}
              active={active} needs={needs} onNew={onNew} renderSession={sessionRow} />)}
            {sessions.map(sessionRow)}
            {archived.length > 0 && <>
              <button type="button" className="tree-row" data-ds-raw="workspace tree disclosure" aria-expanded={archiveOpen}
                onClick={() => setArchivesOpen((previous) => ({ ...previous, [id]: !previous[id] }))}>
                {archiveOpen ? <ChevronDown size={13} aria-hidden /> : <ChevronRight size={13} aria-hidden />}
                <Archive size={14} aria-hidden />
                <span>Archived sessions</span>
              </button>
              {archiveOpen && <div className="tree-indent">{archived.map(sessionRow)}</div>}
            </>}
          </div>}
        </section>;
      })}
    </div>
  </aside>;
}

function RepositoryTree({ api, repo, sourceId, spaceId, filter, wholeSpace, agents, active, needs, visible, onNew, renderSession }: {
  api: Client; repo: Repo; sourceId: string; spaceId: string; filter: string; wholeSpace: boolean; agents: Schema['Agent'][];
  active?: string; needs: ReadonlySet<string>; visible: boolean; onNew: (target: SessionTarget) => void; renderSession: (session: Session) => React.ReactNode;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [catalog, setCatalog] = useState<BranchList>();
  const [error, setError] = useState('');
  const [allBranches, setAllBranches] = useState(false);
  const open = !collapsed || !!filter;
  const worktreeIds = (repo.worktrees || []).map((worktree) => worktree.id).join(',');

  useEffect(() => {
    if (!open || !visible) return;
    let running = true;
    let pending = false;
    function refresh() {
      if (pending || document.visibilityState === 'hidden') return;
      pending = true;
      api.request<BranchList>(`/sources/${sourceId}/branches`).then(({ data }) => {
        if (running) { setCatalog(data); setError(''); }
      }).catch((error) => { if (running) setError(errorText(error)); }).finally(() => { pending = false; });
    }
    refresh();
    const timer = window.setInterval(refresh, 5_000);
    window.addEventListener('focus', refresh);
    document.addEventListener('visibilitychange', refresh);
    return () => {
      running = false;
      window.clearInterval(timer);
      window.removeEventListener('focus', refresh);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [api, sourceId, open, visible, worktreeIds]);

  const branches = new Map<string, Session[]>();
  for (const worktree of repo.worktrees || []) {
    if (worktree.branch) branches.set(worktree.branch, [...(branches.get(worktree.branch) || []), ...(worktree.sessions || [])]);
  }
  for (const branch of catalog?.items || []) {
    if (!branches.has(branch.name)) branches.set(branch.name, []);
  }
  const pinned = (name: string) => branches.get(name)!.length > 0 || name === repo.source?.base_branch || name === catalog?.current_branch
    || (repo.worktrees || []).some((worktree) => worktree.branch === name);
  const hidden = [...branches.keys()].filter((name) => !pinned(name));
  const names = [...branches.keys()].filter((name) => allBranches || !!filter || pinned(name)).sort((a, b) => Number(a === repo.source?.base_branch) - Number(b === repo.source?.base_branch));
  const count = [...branches.values()].reduce((total, sessions) => total + sessions.length, 0);
  const matches = (text = '') => text.toLocaleLowerCase().includes(filter);
  const wholeRepo = wholeSpace || matches(repo.source?.name);

  return <div>
    <div className="space-row">
      <button type="button" className="tree-row flex-1" aria-expanded={open} onClick={() => setCollapsed(!collapsed)}>
        {open ? <ChevronDown size={13} aria-hidden /> : <ChevronRight size={13} aria-hidden />}
        <FolderGit2 size={14} aria-hidden /><span className="truncate font-mono">{repo.source?.name}</span>
        <span className="repo-count ml-auto font-mono" aria-label={`${count} sessions`}>{count}</span>
      </button>
      <button type="button" className="icon-button space-action" aria-label={`New session in ${repo.source?.name}`}
        onClick={() => onNew({ spaceId, sourceId })}><Plus size={14} aria-hidden /></button>
    </div>
    {open && <div className="tree-indent">
      {error && <p className="branch-error" role="status">{error}</p>}
      {names.map((branch) => {
        const sessions = (branches.get(branch) || []).filter((item) => wholeRepo || matches(branch) || matches(item.title));
        if (!wholeRepo && !matches(branch) && !sessions.length) return null;
        const defaultBranch = branch === repo.source?.base_branch;
        const grouped = sessions.length > 1 || (!defaultBranch && sessions.length > 0);
        const visible = Boolean(expanded[branch] || filter);
        const waiting = sessions.some(({ id }) => id && needs.has(id));
        const running = sessions.some((session) => session.busy);
        const containsActive = sessions.some((session) => sessionTab(session)?.key === active);
        const toggle = () => setExpanded((current) => ({ ...current, [branch]: !current[branch] }));
        const summary = <>
          {waiting || running ? <SessionStatus waiting={waiting} busy={running} /> : <GitBranch size={13} aria-hidden />}
          <span className="truncate" title={branch} aria-hidden>{shortBranch(branch)}</span><span className="sr-only">{branch}</span>
          {defaultBranch && <Home size={12} aria-label="Default branch" />}
        </>;
        return <div className="branch-group" data-active={containsActive} key={branch}>
          <div className="space-row">
            {grouped ? <button type="button" className="tree-row branch-title" aria-expanded={visible} onClick={toggle}>{summary}</button>
              : <div className="tree-row branch-title">{summary}</div>}
            <button type="button" className="icon-button space-action" aria-label={`New session on ${branch} in ${repo.source?.name}`}
              onClick={() => onNew({ spaceId, sourceId, branch })}><Plus size={13} aria-hidden /></button>
          </div>
          {grouped && !visible ? <button type="button" className="branch-summary" aria-expanded={false}
            aria-label={`Expand conversations on ${branch}`} onClick={toggle}>
            {sessions.slice(0, 3).map((session) => {
              const agent = agents.find((item) => item.id === session.lead_agent_id);
              const selected = sessionTab(session)?.key === active;
              return <span key={session.id} className="branch-session-icon" data-active={selected}
                title={agent ? `${session.title} · ${agent.name}` : session.title}>
                <SessionStatus waiting={Boolean(session.id && needs.has(session.id))} busy={session.busy} />
                {agent ? <AgentIcon agent={agent} size="xs" showTooltip={false} /> : <MessageSquare size={13} aria-hidden />}
              </span>;
            })}
            {sessions.length > 3 && <span>+{sessions.length - 3}</span>}
            <ChevronRight size={13} className="ml-auto" aria-hidden />
          </button> : <div className="branch-sessions">{sessions.map(renderSession)}</div>}
        </div>;
      })}
      {!filter && hidden.length > 0 && <button type="button" className="tree-row branch-more" aria-expanded={allBranches} onClick={() => setAllBranches(!allBranches)}>
        {allBranches ? 'Hide other branches' : `${hidden.length} other ${hidden.length === 1 ? 'branch' : 'branches'}`}
      </button>}
    </div>}
  </div>;
}

const shortBranch = (name: string) => name.length > 22 ? `${name.slice(0, 12)}…${name.slice(-8)}` : name;
