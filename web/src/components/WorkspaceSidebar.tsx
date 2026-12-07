import { useEffect, useRef, useState } from 'react';
import { AlertCircle, ChevronRight, FolderGit2, GitBranch, Loader2, MessageSquare, Plus, Search, Target } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import type { Schema } from '../lib/client';
import type { Tab } from '../lib/conversations';

export type Tree = Schema['SpaceTree'];

export function agentTab(agent: Schema['Agent']): Tab | null {
  return agent.id ? { key: `agent:${agent.id}`, id: agent.id, label: `${agent.name} · Home Chat`, kind: 'agent', agentId: agent.id } : null;
}

export function sessionTab(session: Schema['SessionSummary']): Tab | null {
  return session.id ? { key: `session:${session.id}`, id: session.id, label: session.title || 'Session', kind: 'session', agentId: session.lead_agent_id } : null;
}

export function WorkspaceSidebar({ trees, agents, active, width, needs, onOpen, onNew, onSpace }: {
  trees: Tree[]; agents: Schema['Agent'][]; active?: string; width?: number; needs: ReadonlySet<string>;
  onOpen: (tab: Tab | null) => void; onNew: (spaceId: string) => void; onSpace: () => void;
}) {
  const [search, setSearch] = useState('');
  const searchInput = useRef<HTMLInputElement>(null);
  const filter = search.trim().toLocaleLowerCase();
  const matches = (text = '') => text.toLocaleLowerCase().includes(filter);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [expandedBranches, setExpandedBranches] = useState<Record<string, boolean>>({});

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

  const toggle = (key: string) => setCollapsed((current) => ({ ...current, [key]: !current[key] }));
  const row = (tab: Tab | null, glyph: React.ReactNode) => tab &&
    <button key={tab.key} type="button" className="tree-row" aria-current={tab.key === active ? 'page' : undefined} onClick={() => onOpen(tab)}>
      {needs.has(tab.id) ? <AlertCircle className="text-[var(--warn)]" size={13} aria-label="Needs you" /> : glyph}
      <span className="truncate">{tab.label}</span>
    </button>;
  const sessionRow = (session: Schema['SessionSummary']) => {
    const agent = agents.find((item) => item.id === session.lead_agent_id);
    return row(sessionTab(session), session.busy ? <Loader2 size={13} className="animate-spin" aria-hidden />
      : agent ? <AgentIcon agent={agent} size="xs" /> : <MessageSquare size={13} aria-hidden />);
  };
  const firstSpace = trees[0]?.space?.id;
  const count = trees.reduce((total, tree) => total + (tree.loose_sessions?.length || 0)
    + (tree.repos || []).reduce((subtotal, repo) => subtotal
      + (repo.worktrees || []).reduce((number, worktree) => number + (worktree.sessions?.length || 0), 0), 0), 0);

  return <aside className="workspace-sidebar" style={{ width }} aria-label="Workspace tree">
    <div className="sidebar-toolbar">
      <label className="tree-search">
        <Search size={14} aria-hidden />
        <input ref={searchInput} type="search" aria-label="Filter workspace" placeholder="Search" value={search}
          onChange={(event) => setSearch(event.target.value)} />
        {!search && <kbd className="font-mono text-[10.5px]" aria-hidden>⌘K</kbd>}
      </label>
      <button type="button" className="primary-button sidebar-new" aria-label="New session" disabled={!firstSpace}
        onClick={() => firstSpace && onNew(firstSpace)}><Plus size={16} aria-hidden /></button>
    </div>
    <div className="sidebar-tree">
      {agents.length > 0 && <div className="direct-agents" aria-label="Direct agents">
        {agents.filter((agent) => matches(agent.name) || matches(agent.role)).map((agent) => {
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
        <button type="button" className="icon-button" aria-label="Add space" onClick={onSpace}><Plus size={14} aria-hidden /></button>
      </div>
      {trees.map(({ space, repos, loose_sessions }) => {
        if (!space?.id) return null;
        const id = space.id;
        const wholeSpace = matches(space.name);
        const sessions = (loose_sessions || []).filter((session) => wholeSpace || matches(session.title));
        const trees = (repos || []).filter(({ source, worktrees }) => wholeSpace || matches(source?.name)
          || worktrees?.some(({ branch, sessions }) => matches(branch || '') || sessions?.some((session) => matches(session.title))));
        if (!wholeSpace && !sessions.length && !trees.length) return null;
        return <section key={id} className="sidebar-space">
          <div className="space-row">
            <button type="button" className="tree-row flex-1" aria-expanded={!collapsed[id] || !!filter} onClick={() => toggle(id)}>
              <span className="space-mark" aria-hidden>{space.icon || space.name.trim().at(0)?.toUpperCase()}</span>
              <strong className="truncate">{space.name}</strong>
              <ChevronRight size={13} className={`ml-auto ${collapsed[id] && !filter ? '' : 'rotate-90'}`} aria-hidden />
            </button>
            <button type="button" className="icon-button space-action" aria-label={`New session in ${space.name}`}
              onClick={() => onNew(id)}><Plus size={14} aria-hidden /></button>
          </div>
          {(!collapsed[id] || filter) && <div className="tree-indent">
            {row({ key: `goals:${id}`, id, kind: 'goals', label: 'Goals chat', agentId: space.lead_agent_id || undefined }, <Target size={14} aria-hidden />)}
            {trees.map(({ source, worktrees }) => source?.id && <div key={source.id}>
              <button type="button" className="tree-row" aria-expanded={!collapsed[source.id]} onClick={() => source.id && toggle(source.id)}>
                <FolderGit2 size={14} aria-hidden /><span className="truncate">{source.name}</span>
              </button>
              {(!collapsed[source.id] || filter) && worktrees?.map((worktree) => {
                const sessions = worktree.sessions?.filter((session) => wholeSpace || matches(source.name)
                  || matches(worktree.branch || '') || matches(session.title)) || [];
                if (filter && !wholeSpace && !matches(source.name) && !matches(worktree.branch || '') && !sessions.length) return null;
                const worktreeId = worktree.id || worktree.branch || '';
                const visible = Boolean(expandedBranches[worktreeId] || filter);
                const waiting = sessions.some(({ id }) => id && needs.has(id));
                const containsActive = sessions.some((session) => sessionTab(session)?.key === active);
                if (worktree.external || !sessions.length) return <div className="tree-indent" key={worktree.id}>
                  <span className="tree-row font-mono"><GitBranch size={13} aria-hidden /><span className="truncate">{worktree.branch}</span></span>
                  {sessions.map(sessionRow)}
                </div>;
                return <div className="branch-group" data-active={containsActive} key={worktree.id}>
                  <button type="button" className="tree-row branch-title" aria-expanded={visible}
                    onClick={() => setExpandedBranches((current) => ({ ...current, [worktreeId]: !current[worktreeId] }))}>
                    {waiting ? <AlertCircle className="text-[var(--warn)]" size={13} aria-label="Needs you" /> : <GitBranch className="text-[var(--accent)]" size={13} aria-hidden />}
                    <span className="truncate">{worktree.branch}</span>
                  </button>
                  {visible ? <div className="branch-sessions">{sessions.map(sessionRow)}</div> :
                    <button type="button" className="branch-summary" aria-label={`Expand conversations on ${worktree.branch}`}
                      onClick={() => setExpandedBranches((current) => ({ ...current, [worktreeId]: true }))}>
                      {sessions.slice(0, 3).map((session) => {
                        const agent = agents.find((item) => item.id === session.lead_agent_id);
                        return agent && <AgentIcon key={session.id} agent={agent} size="xs" />;
                      })}
                      {sessions.length > 3 && <span>+{sessions.length - 3}</span>}
                      <ChevronRight size={13} className="ml-auto" aria-hidden />
                    </button>}
                </div>;
              })}
            </div>)}
            {sessions.map(sessionRow)}
          </div>}
        </section>;
      })}
    </div>
  </aside>;
}
