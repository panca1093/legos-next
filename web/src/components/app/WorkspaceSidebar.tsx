import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Check, ChevronDown, Columns3, Ellipsis, EyeOff, FolderGit2, GitBranch, Home, LayoutDashboard, MessagesSquare, Plus, Search, Settings, Settings2, Trash2 } from 'lucide-react';
import { AgentMark, Button, Status } from 'virtual:legos-design-system';
import { characterFor } from '../agents/AgentIcon';
import { SpaceSettingsDialog } from '../spaces/SpaceSettingsDialog';
import { errorText, type Client, type Schema } from '../../lib/client';
import '../ui/library.css';
import { isVisibleAgent, type BranchList, type SessionTarget, type Tab } from '../../lib/conversations';

export type Tree = Schema['SpaceTree'];
type Repo = NonNullable<Tree['repos']>[number];
type Session = Schema['SessionSummary'];

export function agentTab(agent: Schema['Agent']): Tab | null {
  return agent.id ? { key: `agent:${agent.id}`, id: agent.id, label: `${agent.name} · Home Chat`, kind: 'agent', agentId: agent.id } : null;
}

export function sessionTab(session: Session): Tab | null {
  return session.id ? { key: `session:${session.id}`, id: session.id, label: session.title || 'Session', kind: 'session', agentId: session.lead_agent_id, spaceId: session.space_id } : null;
}

function SessionStatus({ waiting, busy }: { waiting: boolean; busy?: boolean }) {
  if (waiting) return <Status state="needs" compact />;
  if (busy) return <Status state="working" compact />;
  return null;
}

const Chevron = () => <ChevronDown size={11} className="row-chevron" aria-hidden />;

function RowMenu({ label, icon, className = '', children }: { label: string; icon: ReactNode; className?: string; children: ReactNode }) {
  const menu = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    function closeOutside(event: PointerEvent) {
      if (menu.current?.open && !menu.current.contains(event.target as Node)) menu.current.open = false;
    }
    document.addEventListener('pointerdown', closeOutside);
    return () => document.removeEventListener('pointerdown', closeOutside);
  }, []);
  return <details ref={menu} className={`library-view ${className}`}
    onToggle={(event) => { if (event.currentTarget.open) event.currentTarget.lastElementChild?.scrollIntoView({ block: 'nearest' }); }}
    onKeyDown={(event) => {
      if (event.key === 'Escape' && event.currentTarget.open) {
        event.stopPropagation();
        event.currentTarget.open = false;
        event.currentTarget.querySelector('summary')?.focus();
      }
    }}>
    <summary className="icon-button" aria-label={label} title={label}>{icon}</summary>
    <div className="library-view-options">{children}</div>
  </details>;
}

export function WorkspaceSidebar({ api, trees, agents, active, activeSpaceId, width, needs, visible, onOpen, onNew, onSpace, onRefresh, page, onDashboard, onBoard }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; active?: string; activeSpaceId?: string; width?: number; needs: ReadonlySet<string>; visible: boolean;
  onOpen: (tab: Tab | null) => void; onNew: (target: SessionTarget) => void; onSpace: (spaceId?: string) => void; onRefresh?: () => void;
  page?: 'home' | 'board';
  onDashboard: () => void; onBoard: () => void;
}) {
  const [search, setSearch] = useState('');
  const searchInput = useRef<HTMLInputElement>(null);
  const filter = search.trim().toLocaleLowerCase();
  const matches = (text = '') => text.toLocaleLowerCase().includes(filter);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [agentsCollapsed, setAgentsCollapsed] = useState(false);
  const [spacesCollapsed, setSpacesCollapsed] = useState(false);
  const [alphabetical, setAlphabetical] = useState(false);
  const [hideEmpty, setHideEmpty] = useState(false);
  const [hiddenSpaces, setHiddenSpaces] = useState<string[]>([]);
  const [branchNames, setBranchNames] = useState<Record<string, string[]>>({});
  const [editingSpace, setEditingSpace] = useState<(Schema['Space'] & { id: string }) | null>(null);
  // null is a failed fetch: keep what is known, and stop treating the repo as unknown.
  function rememberBranches(sourceId: string, names: string[] | null) {
    setBranchNames((previous) => {
      const next = names ?? previous[sourceId] ?? [];
      return previous[sourceId]?.join('\n') === next.join('\n') ? previous : { ...previous, [sourceId]: next };
    });
  }

  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (visible && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        searchInput.current?.focus();
      }
    }
    window.addEventListener('keydown', shortcut);
    return () => window.removeEventListener('keydown', shortcut);
  }, [visible]);

  function sessionRow(session: Session) {
    const tab = sessionTab(session);
    if (!tab) return null;
    return <button key={tab.key} type="button" className="tree-row library-session" aria-label={tab.label} aria-current={tab.key === active ? 'page' : undefined} onClick={() => onOpen(tab)}>
      <MessagesSquare size={13} aria-hidden />
      <span className="truncate">{tab.label}</span>
      <span className="library-session-meta">
        <SessionStatus waiting={needs.has(tab.id) || Boolean(session.needs)} busy={session.busy} />
        {!session.busy && !needs.has(tab.id) && !session.needs && (session.messages ? `${session.messages} msgs` : 'New')}
      </span>
    </button>;
  }

  const newSessionSpace = activeSpaceId || trees[0]?.space?.id;
  const visibleSession = (session: Session) => !session.in_history;
  const orderedTrees = alphabetical ? [...trees].sort((a, b) => (a.space?.name || '').localeCompare(b.space?.name || '')) : trees;

  return <aside className="workspace-sidebar studio-library" data-tour="sidebar" style={{ width }} aria-label="Workspace tree">
    <div className="sidebar-toolbar">
      <label className="tree-search">
        <Search size={14} aria-hidden />
        <input data-ds-raw="search box needing ref" ref={searchInput} type="search" aria-label="Filter workspace" placeholder="Find agent, repo or session" value={search}
          onChange={(event) => setSearch(event.target.value)} />
      </label>
      <Button size="sm" variant="accent" icon="plus" disabled={!newSessionSpace}
        onClick={() => newSessionSpace && onNew({ spaceId: newSessionSpace })}>New session</Button>
      <div className="library-shortcuts">
        <button type="button" className="tree-row" aria-current={page === 'home' ? 'page' : undefined} onClick={onDashboard}><LayoutDashboard size={16} aria-hidden />Agent Dashboard</button>
        <button type="button" className="tree-row" aria-current={page === 'board' ? 'page' : undefined} onClick={onBoard}><Columns3 size={16} aria-hidden />Work Items</button>
      </div>
    </div>
    <div className="sidebar-tree">
      {agents.some(isVisibleAgent) && <div className="direct-agents" aria-label="Direct agents">
        <button className="tree-row library-section-toggle" type="button" aria-expanded={!agentsCollapsed || !!filter}
          onClick={() => setAgentsCollapsed(!agentsCollapsed)}>
          Agents<Chevron />
        </button>
        {(!agentsCollapsed || filter) && agents.filter(isVisibleAgent).filter((agent) => matches(agent.name) || matches(agent.role) || matches('Home chat')).map((agent) => {
          const tab = agentTab(agent);
          if (!tab) return null;
          const home = trees.find(({ space }) => agent.id && space?.agent_ids?.includes(agent.id))?.space?.id;
          return <div key={agent.id} className="direct-agent">
            <div className="space-row">
              <button type="button" className="direct-agent-row" onClick={() => onOpen(tab)}>
                <AgentMark name={agent.name || 'Agent'} character={characterFor(agent)} size="md" iconOnly />
                <span className="min-w-0">
                  <strong className="block truncate">{agent.name}</strong>
                  <small className="block truncate">{agent.role}</small>
                </span>
              </button>
              {home && <button type="button" className="icon-button space-action" aria-label={'New chat with ' + agent.name} title={'New chat with ' + agent.name}
                onClick={() => onNew({ spaceId: home, agentId: agent.id })}><Plus size={14} aria-hidden /></button>}
            </div>
            <button type="button" className="tree-row library-home-chat" aria-label={agent.name + ' Home chat'}
              aria-current={tab.key === active ? 'page' : undefined} onClick={() => onOpen(tab)}>
              <Home size={13} aria-hidden />Home chat
            </button>
          </div>;
        })}
      </div>}
      <div className="sidebar-group-heading">
        <button className="tree-row library-section-toggle" type="button" aria-expanded={!spacesCollapsed || !!filter}
          onClick={() => setSpacesCollapsed(!spacesCollapsed)}>
          Workspace<Chevron />
        </button>
        <div className="library-tools">
          <RowMenu label="Workspace view" icon={<Settings2 size={14} aria-hidden />}>
            <button type="button" className="tree-row" aria-pressed={alphabetical} onClick={() => setAlphabetical(!alphabetical)}>Sort by name</button>
            <button type="button" className="tree-row" aria-pressed={hideEmpty} onClick={() => setHideEmpty(!hideEmpty)}>Hide empty branches</button>
            {hiddenSpaces.length > 0 && <button type="button" className="tree-row" onClick={() => setHiddenSpaces([])}>Show hidden workspaces</button>}
          </RowMenu>
          <button type="button" className="icon-button" aria-label="Add space or repository" onClick={() => onSpace()}><Plus size={14} aria-hidden /></button>
        </div>
      </div>
      {(!spacesCollapsed || filter) && orderedTrees.map(({ space, repos, loose_sessions }) => {
        if (!space?.id) return null;
        const id = space.id;
        if (hiddenSpaces.includes(id) && !filter) return null;
        const whole = matches(space.name);
        const loose = (loose_sessions || []).filter(visibleSession);
        const sessions = loose.filter((session) => whole || matches(session.title));
        const visibleRepos = (repos || []).filter(({ source, worktrees }) => whole || matches(source?.name)
          || (filter && !branchNames[source?.id || '']) || (branchNames[source?.id || ''] || []).some((name) => matches(name))
          || worktrees?.some(({ branch, sessions }) => matches(branch || '') || (sessions || []).filter(visibleSession).some((session) => matches(session.title))));
        if (!whole && !sessions.length && !visibleRepos.length) return null;
        const open = !collapsed[id] || !!filter;
        const spaceNeeds = loose.filter((session) => session.needs || (session.id && needs.has(session.id))).length
          + (repos || []).flatMap((repo) => repo.worktrees || []).flatMap((tree) => (tree.sessions || []).filter(visibleSession))
            .filter((session) => session.needs || (session.id && needs.has(session.id))).length;
        return <section key={id} className="sidebar-space">
          <div className="space-row">
            <button type="button" className="tree-row flex-1" aria-expanded={open} title={space.description || undefined}
              onClick={() => setCollapsed((previous) => ({ ...previous, [id]: !previous[id] }))}>
              <span className="space-mark" data-emblem={space.color} aria-hidden>{space.icon || space.name.trim().at(0)?.toUpperCase()}</span>
              <strong className="truncate">{space.name}</strong>
              {spaceNeeds > 0 && <span className="text-[var(--warn)]" aria-label={`${spaceNeeds} sessions need you`}>{spaceNeeds}</span>}
              <Chevron />
            </button>
            <RowMenu className="space-action" label={`More for ${space.name}`} icon={<Ellipsis size={14} aria-hidden />}>
              <button type="button" className="tree-row" onClick={(event) => {
                event.currentTarget.closest('details')!.open = false;
                setEditingSpace({ ...space, id });
              }}><Settings size={13} aria-hidden />Space settings</button>
              <button type="button" className="tree-row" onClick={() => setHiddenSpaces((ids) => [...new Set([...ids, id])])}><EyeOff size={13} aria-hidden />Hide from sidebar</button>
            </RowMenu>
            <button type="button" className="icon-button space-action"
              aria-label={repos?.length ? `Add repo to ${space.name}` : `New session in ${space.name}`}
              onClick={() => repos?.length ? onSpace(id) : onNew({ spaceId: id })}><Plus size={14} aria-hidden /></button>
          </div>
          {open && <div className="tree-indent">
            {sessions.map(sessionRow)}
            {visibleRepos.map((repo) => repo.source?.id && <RepositoryTree key={repo.source.id} api={api} repo={repo}
              sourceId={repo.source.id} spaceId={id} filter={filter} wholeSpace={whole} visible={visible} hideEmpty={hideEmpty}
              active={active} needs={needs} onNew={onNew} onRefresh={onRefresh} renderSession={sessionRow}
              onBranches={rememberBranches} />)}
          </div>}
        </section>;
      })}
    </div>
    {editingSpace && <SpaceSettingsDialog api={api} space={editingSpace} onClose={() => setEditingSpace(null)} onSaved={() => onRefresh?.()} />}
  </aside>;
}

function sameBranchCatalog(a?: BranchList, b?: BranchList) {
  if (!a || !b) return false;
  if (a.current_branch !== b.current_branch) return false;
  const itemsA = a.items || [];
  const itemsB = b.items || [];
  if (itemsA.length !== itemsB.length) return false;
  return itemsA.every((item, index) => item.name === itemsB[index]?.name
    && item.worktree_id === itemsB[index]?.worktree_id
    && Boolean(item.checked_out_elsewhere) === Boolean(itemsB[index]?.checked_out_elsewhere));
}

function RepositoryTree({ api, repo, sourceId, spaceId, filter, wholeSpace, active, needs, visible, hideEmpty, onNew, onRefresh, onBranches, renderSession }: {
  api: Client; repo: Repo; sourceId: string; spaceId: string; filter: string; wholeSpace: boolean; hideEmpty: boolean;
  active?: string; needs: ReadonlySet<string>; visible: boolean; onNew: (target: SessionTarget) => void; onRefresh?: () => void; onBranches: (sourceId: string, names: string[] | null) => void; renderSession: (session: Session) => React.ReactNode;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const [folded, setFolded] = useState<Record<string, boolean>>({});
  const [catalog, setCatalog] = useState<BranchList>();
  const [error, setError] = useState('');
  const [removing, setRemoving] = useState('');
  const [confirmRemove, setConfirmRemove] = useState('');
  const [refreshTick, setRefreshTick] = useState(0);
  const open = !collapsed || !!filter;
  const worktreeIds = (repo.worktrees || []).map((worktree) => worktree.id).join(',');

  async function removeWorktree(worktreeId: string) {
    if (removing) return;
    setConfirmRemove('');
    setRemoving(worktreeId);
    setError('');
    try {
      await api.request(`/worktrees/${worktreeId}`, 'DELETE');
      setRefreshTick((n) => n + 1);
      onRefresh?.();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setRemoving('');
    }
  }

  useEffect(() => {
    if (!open || !visible) return;
    let running = true;
    let pending = false;
    function refresh() {
      if (pending || document.visibilityState === 'hidden') return;
      pending = true;
      api.request<BranchList>(`/sources/${sourceId}/branches`).then(({ data }) => {
        if (!running) return;
        setCatalog((previous) => (sameBranchCatalog(previous, data) ? previous : data));
        onBranches(sourceId, (data.items || []).map(({ name }) => name));
        setError('');
      }).catch((error) => { if (running) { setError(errorText(error)); onBranches(sourceId, null); } }).finally(() => { pending = false; });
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
  }, [api, sourceId, open, visible, worktreeIds, refreshTick]);

  const worktrees = (repo.worktrees || []).map((worktree) => ({
    key: `worktree:${worktree.id}`,
    branch: worktree.branch || '',
    sessions: (worktree.sessions || []).filter((session) => !session.in_history),
    worktree,
  }));
  const catalogRows = (catalog?.items || []).filter(({ name }) => !worktrees.some(({ branch }) => branch === name))
    .map(({ name }) => ({ key: `branch:${name}`, branch: name, sessions: [], worktree: undefined }));
  const branches = [...worktrees, ...catalogRows];
  const pinned = (row: typeof branches[number]) => Boolean(row.worktree) || row.branch === repo.source?.base_branch || row.branch === catalog?.current_branch;
  const rows = branches.filter((row) => filter || ((!hideEmpty || row.sessions.length > 0) && pinned(row)));
  const count = worktrees.reduce((total, { sessions }) => total + sessions.length, 0);
  const matches = (text = '') => text.toLocaleLowerCase().includes(filter);
  const wholeRepo = wholeSpace || matches(repo.source?.name);
  const shown = filter && !wholeRepo ? rows.filter(({ branch, sessions }) => matches(branch) || sessions.some((item) => matches(item.title))) : rows;
  if (filter && !wholeRepo && !shown.length) return null;

  return <div>
    <div className="space-row">
      <button type="button" className="tree-row flex-1" aria-expanded={open} onClick={() => setCollapsed(!collapsed)}>
        <FolderGit2 size={14} aria-hidden /><span className="truncate font-mono">{repo.source?.name}</span>
        <Chevron />
        {!open && <span className="repo-count ml-auto font-mono" aria-label={`${count} sessions`}>{count}</span>}
      </button>
      <button type="button" className="icon-button space-action" aria-label={`New session in ${repo.source?.name}`}
        onClick={() => onNew({ spaceId, sourceId })}><Plus size={14} aria-hidden /></button>
    </div>
    {open && <div className="tree-indent">
      {error && <p className="branch-error" role="status">{error}</p>}
      {shown.map(({ key, branch, sessions: allSessions, worktree }) => {
        const sessions = allSessions.filter((item) => wholeRepo || matches(branch) || matches(item.title));
        if (!wholeRepo && !matches(branch) && !sessions.length) return null;
        const label = branch || 'Detached worktree';
        const defaultBranch = branch === repo.source?.base_branch;
        const canFold = sessions.length > 0;
        const expanded = !folded[key] || !!filter;
        const waiting = sessions.some(({ id, needs: approvals }) => approvals || (id && needs.has(id)));
        const running = sessions.filter(({ busy }) => busy).length;
        const containsActive = sessions.some((session) => sessionTab(session)?.key === active);
        const start = () => onNew({ spaceId, sourceId, branch: branch || undefined, worktreeId: worktree && !worktree.external ? worktree.id : undefined });
        const removableID = worktree?.id && !worktree.external && allSessions.length === 0 ? worktree.id : undefined;
        return <div className="branch-group library-branch" data-has-sessions={canFold} data-active={containsActive} key={key}>
          <div className="space-row">
            <button type="button" className="tree-row branch-title" aria-label={label} title={label}
              aria-expanded={canFold ? expanded : undefined} onClick={canFold
                ? () => setFolded((current) => ({ ...current, [key]: !current[key] }))
                : start}>
              {defaultBranch && <Home size={12} aria-label="Default branch" />}
              <GitBranch size={13} aria-hidden />
              <span className="truncate">{label}</span>
              {canFold && <Chevron />}
              {canFold && !expanded && <span className="repo-count ml-auto" title={`${allSessions.length} open · ${running} running`}>{allSessions.length}</span>}
              {canFold && !expanded && <SessionStatus waiting={waiting} busy={running > 0} />}
            </button>
            {removableID && (confirmRemove === removableID
              ? <button type="button" className="icon-button text-[var(--danger)]"
                  aria-label={`Confirm remove worktree ${label} in ${repo.source?.name}`} title="Click again to remove worktree"
                  disabled={removing === removableID}
                  onBlur={() => setConfirmRemove('')}
                  onClick={() => void removeWorktree(removableID)}><Check size={13} aria-hidden /></button>
              : <button type="button" className="icon-button space-action"
                  aria-label={`Remove worktree ${label} in ${repo.source?.name}`} title="Remove worktree"
                  disabled={removing === removableID}
                  onClick={() => setConfirmRemove(removableID)}><Trash2 size={13} aria-hidden /></button>)}
            <button type="button" className="icon-button space-action" aria-label={`New session on ${label} in ${repo.source?.name}`}
              onClick={start}><Plus size={13} aria-hidden /></button>
          </div>
          {canFold && expanded && <div className="branch-sessions">{sessions.map(renderSession)}</div>}
        </div>;
      })}
    </div>}
  </div>;
}
