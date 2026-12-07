import { useState } from 'react';
import { ChevronRight, FolderGit2, FolderPlus, GitBranch, MessageSquare, Plus, Search, Target } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import type { Schema } from '../lib/client';
import type { Tab } from '../lib/conversations';

export type Tree = Schema['SpaceTree'];

export function agentTab(agent: Schema['Agent']): Tab | null {
  return agent.id ? { key: `agent:${agent.id}`, id: agent.id, label: agent.name, kind: 'agent', agentId: agent.id } : null;
}

export function sessionTab(session: Schema['SessionSummary']): Tab | null {
  return session.id ? { key: `session:${session.id}`, id: session.id, label: session.title || 'Session', kind: 'session', agentId: session.lead_agent_id } : null;
}

export function WorkspaceSidebar({ trees, agents, active, width, onOpen, onNew, onSpace }: {
  trees: Tree[]; agents: Schema['Agent'][]; active?: string; width?: number;
  onOpen: (tab: Tab | null) => void; onNew: (spaceId: string) => void; onSpace: () => void;
}) {
  const [search, setSearch] = useState('');
  const filter = search.trim().toLocaleLowerCase();
  const matches = (text: string) => text.toLocaleLowerCase().includes(filter);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const row = (tab: Tab | null, glyph: React.ReactNode) => tab &&
    <button key={tab.key} type="button" className="tree-row" aria-current={tab.key === active ? 'page' : undefined} onClick={() => onOpen(tab)}>
      {glyph}<span className="truncate">{tab.label}</span>
    </button>;
  const toggle = (key: string) => setCollapsed((current) => ({ ...current, [key]: !current[key] }));
  return <aside className="workspace-sidebar" style={{ width }} aria-label="Workspace tree">
    <label className="tree-search">
      <Search size={14} aria-hidden /><input type="search" aria-label="Filter workspace" placeholder="Search" value={search}
        onChange={(event) => setSearch(event.target.value)} />
    </label>
    <div className="tree-group">
      <h2>Direct agents</h2>
      {agents.filter((agent) => matches(agent.name)).map((agent) => row(agentTab(agent), <AgentIcon agent={agent} />))}
    </div>
    <div className="tree-group">
      <div className="flex items-center justify-between"><h2>Spaces</h2>
        <button type="button" className="icon-button" aria-label="Add space" onClick={onSpace}><FolderPlus size={15} aria-hidden /></button>
      </div>
      {trees.map(({ space, repos, loose_sessions }) => {
        if (!space?.id) return null;
        const wholeSpace = matches(space.name);
        const sessions = (loose_sessions || []).filter((session) => wholeSpace || matches(session.title || ''));
        const visibleRepos = (repos || []).filter(({ source, worktrees }) => wholeSpace || matches(source?.name || '')
          || worktrees?.some(({ branch, sessions }) => matches(branch || '') || sessions?.some((session) => matches(session.title || ''))));
        if (!wholeSpace && !sessions.length && !visibleRepos.length) return null;
        const id = space.id;
        return <section key={id}>
          <div className="flex items-center">
            <button type="button" className="tree-row flex-1" aria-expanded={!collapsed[id]} onClick={() => toggle(id)}>
              <ChevronRight size={14} className={collapsed[id] ? '' : 'rotate-90'} aria-hidden /><strong className="truncate">{space.name}</strong>
            </button>
            <button type="button" className="icon-button" aria-label={`New session in ${space.name}`} onClick={() => onNew(id)}><Plus size={15} aria-hidden /></button>
          </div>
          {(!collapsed[id] || filter) && <div className="tree-indent">
            {row({ key: `goals:${id}`, id, kind: 'goals', label: 'Goals chat', agentId: space.lead_agent_id || undefined }, <Target size={14} aria-hidden />)}
            {visibleRepos.map(({ source, worktrees }) => source?.id && <div key={source.id}>
              <button type="button" className="tree-row" aria-expanded={!collapsed[source.id]} onClick={() => source.id && toggle(source.id)}>
                <FolderGit2 size={14} aria-hidden /><span className="truncate">{source.name}</span>
              </button>
              {!collapsed[source.id] && worktrees?.map((worktree) => <div className="tree-indent" key={worktree.id}>
                <span className="tree-row font-mono"><GitBranch size={13} aria-hidden />{worktree.branch}</span>
                {worktree.sessions?.map((session) => row(sessionTab(session), <MessageSquare size={14} aria-hidden />))}
              </div>)}
            </div>)}
            {sessions.map((session) => row(sessionTab(session), <MessageSquare size={14} aria-hidden />))}
          </div>}
        </section>;
      })}
    </div>
  </aside>;
}
