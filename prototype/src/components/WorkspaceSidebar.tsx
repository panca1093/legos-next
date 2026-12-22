import { useState } from 'react';
import {
  AlertCircle,
  Columns3,
  LayoutDashboard,
  MessageSquareText,
  ChevronDown,
  ChevronRight,
  FolderGit2,
  GitBranch,
  Home,
  Loader2,
  Plus,
  Settings,
  Search,
} from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import type { OverviewItem } from '../lib/overview';
import { ENGINES } from '../data/initialData';
import type {
  AgentProfile,
  HealthzWorkflowState,
  SessionRecord,
  WorkspaceSpace,
} from '../types/studio';

/** A session that is working right now; it stays in the sidebar even when its tab is closed. */
export const sessionRunning = (s: SessionRecord, typingAgentId: string | null, healthzWaiting: boolean) =>
  (s.id === 'healthz' && (!!typingAgentId || healthzWaiting)) || s.id === 'pricing' || (s.id.startsWith('goal-') && !!s.goalActive);

export interface NewSessionTarget {
  spaceId: string;
  repoName?: string;
  branch?: string;
  attachExisting?: boolean;
}

interface WorkspaceSidebarProps {
  width: number;
  spaces: WorkspaceSpace[];
  sessions: SessionRecord[];
  agents: AgentProfile[];
  activeTab: string;
  healthzState: HealthzWorkflowState;
  typingAgentId: string | null;
  onOpenSession: (id: string) => void;
  onOpenDirectAgent: (agentId: string, forceNew?: boolean) => void;
  onNewSession: (target?: NewSessionTarget) => void;
  onOpenAddSpace: (spaceId?: string) => void;
  onOpenSpaceSettings: (spaceId: string) => void;
  needs: OverviewItem[];
  /** Worker sessions that are waiting on you. */
  needsSessionIds: Set<string>;
  onOpenSearch: () => void;
  page?: 'home' | 'board';
  onDashboard?: () => void;
  onBoard?: () => void;
}

export function WorkspaceSidebar({
  width,
  spaces,
  sessions,
  agents,
  activeTab,
  healthzState,
  typingAgentId,
  onOpenSession,
  onOpenDirectAgent,
  onNewSession,
  onOpenAddSpace,
  onOpenSpaceSettings,
  needs,
  needsSessionIds,
  onOpenSearch,
  page,
  onDashboard,
  onBoard,
}: WorkspaceSidebarProps) {
  const [collapsedSpaces, setCollapsedSpaces] = useState<Record<string, boolean>>({});
  const [collapsedRepos, setCollapsedRepos] = useState<Record<string, boolean>>({});
  const [agentsCollapsed, setAgentsCollapsed] = useState(false);
  const [filterText, setFilterText] = useState('');
  const filter = filterText.trim().toLocaleLowerCase();
  const matches = (...texts: (string | undefined)[]) => texts.some((text) => text?.toLocaleLowerCase().includes(filter));
  const [foldedBranches, setFoldedBranches] = useState<Record<string, boolean>>({});

  const toggleSpace = (id: string) =>
    setCollapsedSpaces((prev) => ({ ...prev, [id]: !prev[id] }));

  const toggleRepo = (id: string) =>
    setCollapsedRepos((prev) => ({ ...prev, [id]: !prev[id] }));

  const toggleBranch = (key: string) =>
    setFoldedBranches((prev) => ({ ...prev, [key]: !prev[key] }));

  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];
  const needsApproval = healthzState.approval === 'pending';
  const sessionNeeds = (s: SessionRecord) => needsSessionIds.has(s.id);

  const isSessionRunning = (s: SessionRecord) => sessionRunning(s, typingAgentId, needsApproval);

  const renderSessionRow = (s: SessionRecord) => {
    const ag = agentById(s.leadAgentId);
    const eng = ENGINES[ag.engine];
    const active = activeTab === s.id;
    const running = isSessionRunning(s);
    const waiting = sessionNeeds(s);

    return (
      <button
        key={s.id}
        type="button"
        onClick={() => onOpenSession(s.id)}
        title={`${s.title} · ${ag.name} (${eng.name})`}
        className={`group flex w-full items-center gap-2 min-h-control-md rounded-ds-sm px-2 py-1 text-left text-body-sm transition-colors ${
          active
            ? 'bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
            : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
        }`}
      >
        <MessageSquareText size={13} aria-hidden />
        <span className="min-w-0 flex-1 truncate">{s.title}</span>
        {waiting ? (
          <AlertCircle aria-label="Needs you" className="h-3 w-3 shrink-0 text-[var(--warn)]" />
        ) : running ? (
          <Loader2 aria-label="Running" className="h-3 w-3 shrink-0 animate-spin text-[var(--accent)]" />
        ) : (
          <span className="shrink-0 text-label text-[var(--ink-muted)] tabular-nums">
            {s.messages.length ? `${s.messages.length} msgs` : 'New'}
          </span>
        )}
      </button>
    );
  };

  const renderBranchCard = ({
    spaceId,
    repoId,
    repoName,
    branch,
    branchSessions,
    isDefault,
  }: {
    spaceId: string;
    repoId: string;
    repoName: string;
    branch: string;
    branchSessions: SessionRecord[];
    isDefault: boolean;
  }) => {
    const brKey = `${repoId}::${branch}`;
    const hasActiveSession = branchSessions.some((s) => s.id === activeTab);
    const isExpanded = !foldedBranches[brKey] || !!filter;
    const hasSessions = branchSessions.length > 0;
    const begin = () => onNewSession({ spaceId, repoName, branch, attachExisting: true });

    return (
      <div key={branch} className={`rounded-ds-md border ${hasSessions ? 'border-[var(--border-subtle)] bg-[var(--surface)]' : 'border-transparent'}`}>
        <div className="group flex min-h-control-md items-center gap-1 px-2">
          <button type="button" aria-expanded={hasSessions ? isExpanded : undefined} title={branch}
            onClick={hasSessions ? () => toggleBranch(brKey) : begin}
            className={`flex min-h-control-md min-w-0 flex-1 items-center gap-2 text-left font-mono text-mono-sm ${hasActiveSession ? 'text-[var(--accent)]' : 'text-[var(--ink-secondary)]'}`}>
            {isDefault && <Home size={12} aria-label="Default branch" />}
            <GitBranch size={13} aria-hidden />
            <span className="truncate">{branch}</span>
            {!isExpanded && <span className="ml-auto text-[var(--ink-muted)]" aria-label={`${branchSessions.length} open`}>{branchSessions.length}</span>}
          </button>
          <button type="button" onClick={begin} title={`New chat on ${repoName} (${branch})`} aria-label={`New chat on ${branch}`}
            className="rounded-ds-xs p-1 text-[var(--ink-muted)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100">
            <Plus size={13} aria-hidden />
          </button>
        </div>
        {isExpanded && hasSessions && <div className="px-1 pb-1 pl-3">{branchSessions.map(renderSessionRow)}</div>}
      </div>
    );
  };

  return (
    <aside
      data-tour="sidebar"
      aria-label="Spaces and worktrees"
      style={{ width }}
      className="flex h-full shrink-0 flex-col bg-[var(--surface-subtle)]"
    >
      <div className="flex flex-col gap-1 px-3 pt-2">
        <label className="flex min-h-control-md items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2 text-body-sm text-[var(--ink-muted)] focus-within:border-[var(--accent)]">
          <Search size={14} aria-hidden />
          <input type="search" aria-label="Filter workspace" placeholder="Find agent, repo or session" value={filterText}
            onChange={(event) => setFilterText(event.target.value)}
            className="min-w-0 flex-1 bg-transparent text-[var(--ink)] outline-none" />
          <button type="button" onClick={onOpenSearch} aria-label="Search all" className="font-mono text-mono-sm">⌘K</button>
        </label>
        <button type="button" onClick={() => onNewSession()} aria-label="New session"
          className="flex min-h-control-md items-center justify-center gap-2 rounded-ds-sm bg-[var(--accent)] text-label font-semibold text-[var(--on-accent)] hover:opacity-90">
          <Plus size={14} aria-hidden /> New session
        </button>
        <div className="mt-1">
          {onDashboard && <button type="button" onClick={onDashboard} aria-current={page === 'home' ? 'page' : undefined} className="flex min-h-control-md w-full items-center gap-2 rounded-ds-sm px-2 text-body-sm hover:bg-[var(--surface-hover)] aria-[current=page]:bg-[var(--accent-soft)] aria-[current=page]:text-[var(--accent)]"><LayoutDashboard size={16} aria-hidden />Agent Dashboard</button>}
          {onBoard && <button type="button" onClick={onBoard} aria-current={page === 'board' ? 'page' : undefined} className="flex min-h-control-md w-full items-center gap-2 rounded-ds-sm px-2 text-body-sm hover:bg-[var(--surface-hover)] aria-[current=page]:bg-[var(--accent-soft)] aria-[current=page]:text-[var(--accent)]"><Columns3 size={16} aria-hidden />Work Items</button>}
        </div>
      </div>
      <div className="flex-1 overflow-y-auto px-2 py-3">
        <div className="mb-2 space-y-1 border-b border-[var(--border-subtle)] pb-2">
          <button type="button" onClick={() => setAgentsCollapsed(!agentsCollapsed)} aria-expanded={!agentsCollapsed || !!filter}
            className="flex min-h-control-md w-full items-center gap-2 rounded-ds-sm px-2 text-body-sm text-[var(--ink-muted)] hover:bg-[var(--surface-hover)]">
            {agentsCollapsed && !filter ? <ChevronRight size={13} aria-hidden /> : <ChevronDown size={13} aria-hidden />} Agents
          </button>
          {(!agentsCollapsed || filter) && agents.filter((agent) => !filter || matches(agent.name, agent.role, 'Home chat')
            || sessions.some((session) => session.spaceId === 'direct' && session.leadAgentId === agent.id && matches(session.title))).map((ag) => {
            const directChats = sessions.filter(
              (s) => s.spaceId === 'direct' && s.leadAgentId === ag.id
            );
            const primaryChat = directChats[0];

            return (
              <div key={ag.id} className="space-y-1">
                <div
                  data-tour={ag.id === 'rhea' ? 'home-chat' : undefined}
                  className="group flex items-center gap-2 rounded-ds-md p-2 hover:bg-[var(--surface-hover)]"
                >
                  <button
                    type="button"
                    onClick={() => onOpenDirectAgent(ag.id)}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  >
                    <AgentIcon agent={ag} size="sm" showTooltip={false} />
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-body-sm font-medium text-[var(--ink)]">{ag.name}</div>
                      <div className="truncate text-label text-[var(--ink-muted)]">{ag.role}</div>
                    </div>
                  </button>
                  <button
                    type="button"
                    onClick={() => onOpenDirectAgent(ag.id, true)}
                    title={`New direct chat with ${ag.name}`}
                    aria-label={`New direct chat with ${ag.name}`}
                    className="rounded-ds-xs p-1 text-[var(--ink-muted)] pointer-fine:opacity-0 focus-visible:opacity-100 transition-opacity hover:bg-[var(--surface)] hover:text-[var(--accent)] group-hover:opacity-100"
                  >
                    <Plus className="h-3 w-3" />
                  </button>
                </div>

                <button type="button" onClick={() => onOpenDirectAgent(ag.id)}
                  aria-label={ag.name + ' Home chat'} aria-current={primaryChat?.id === activeTab ? 'page' : undefined}
                  className="flex min-h-control-md w-full items-center gap-2 rounded-ds-sm px-6 text-body-sm hover:bg-[var(--surface-hover)] aria-[current=page]:bg-[var(--accent-soft)] aria-[current=page]:text-[var(--accent)]">
                  <Home size={13} aria-hidden />Home chat
                </button>
                {directChats.length > 1 ? (
                  <div className="space-y-1 pl-6">
                    {directChats.slice(1).map((c) => (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() => onOpenSession(c.id)}
                        className={`flex w-full items-center gap-2 rounded-ds-sm px-2 py-1 text-left text-label transition-colors ${
                          activeTab === c.id
                            ? 'bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                            : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                        }`}
                      >
                        <Home className="h-3 w-3 shrink-0 opacity-70" />
                        <span className="min-w-0 flex-1 truncate">{c.title}</span>
                        <span className="font-mono text-mono-sm tabular-nums">
                          {c.createdAt}
                        </span>
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>

        <div className="mb-2 flex items-center justify-between px-2">
          <span className="text-label font-medium text-[var(--ink-muted)]">
            Workspace
          </span>
          <button
            type="button"
            onClick={() => onOpenAddSpace()}
            title="Add space or repository"
            aria-label="Add space or repository"
            className="flex h-6 w-6 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        {spaces.map((sp) => {
          const collapsed = !!collapsedSpaces[sp.id] && !filter;
          const whole = !filter || matches(sp.name);
          const live = sessions.filter((session) => session.spaceId === sp.id && !session.inHistory);
          if (!whole && !sp.repos.some((repo) => matches(repo.name, repo.defaultBranch, ...repo.activeWorktrees))
            && !live.some((session) => matches(session.title, session.branch))) return null;
          const looseSessions = sessions.filter(
            (s) => s.spaceId === sp.id && !s.repoName && !s.inHistory && (whole || matches(s.title))
          );
          const spaceNeeds = needs.filter((n) => n.spaceId === sp.id).length;

          return (
            <div key={sp.id} className="mb-1">
              {/* Space Row */}
              <div className="group flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => toggleSpace(sp.id)}
                  className="flex min-w-0 flex-1 items-center gap-2 rounded-ds-sm px-2 py-1 text-left hover:bg-[var(--surface-hover)]"
                >
                  <span
                    className="font-display flex h-5 w-5 shrink-0 items-center justify-center rounded-ds-xs text-label font-semibold text-[var(--on-accent)]"
                    style={{ backgroundColor: sp.color }}
                  >
                    {sp.icon}
                  </span>
                  <span className="truncate text-body font-semibold text-[var(--ink)]">
                    {sp.name}
                  </span>
                  {collapsed && spaceNeeds > 0 ? (
                    <span aria-label="Needs you" className="ml-auto h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--warn)]" />
                  ) : null}
                  {collapsed ? (
                    <ChevronRight className={`${spaceNeeds > 0 ? '' : 'ml-auto '}h-3.5 w-3.5 shrink-0 text-[var(--ink-muted)]`} />
                  ) : null}
                </button>
                <button
                  type="button"
                  onClick={() => onOpenSpaceSettings(sp.id)}
                  title={`Settings for ${sp.name}`}
                  aria-label={`Settings for ${sp.name}`}
                  className="rounded-ds-xs p-1 text-[var(--ink-muted)] pointer-fine:opacity-0 focus-visible:opacity-100 transition-opacity hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] group-hover:opacity-100"
                >
                  <Settings className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() =>
                    sp.repos.length === 0
                      ? onNewSession({ spaceId: sp.id })
                      : onOpenAddSpace(sp.id)
                  }
                  title={
                    sp.repos.length === 0
                      ? `New session in ${sp.name}`
                      : `Add repo to ${sp.name}`
                  }
                  aria-label={
                    sp.repos.length === 0
                      ? `New session in ${sp.name}`
                      : `Add repo to ${sp.name}`
                  }
                  className="rounded-ds-xs p-1 text-[var(--ink-muted)] pointer-fine:opacity-0 focus-visible:opacity-100 transition-opacity hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] group-hover:opacity-100"
                >
                  <Plus className="h-3.5 w-3.5" />
                </button>
              </div>

              {!collapsed ? (
                <div className="space-y-1">
                  {looseSessions.map(renderSessionRow)}
                  {sp.repos.map((rp) => {
                    const repoCollapsed = !!collapsedRepos[rp.id] && !filter;
                    const wholeRepo = whole || matches(rp.name);
                    const repoSessions = sessions.filter(
                      (s) => s.spaceId === sp.id && s.repoName === rp.name && !s.inHistory && (wholeRepo || matches(s.title, s.branch))
                    );
                    if (!wholeRepo && !matches(rp.defaultBranch, ...rp.activeWorktrees) && !repoSessions.length) return null;
                    const mainSessions = repoSessions.filter(
                      (s) => s.branch === rp.defaultBranch
                    );
                    const extraBranches = Array.from(
                      new Set([
                        ...rp.activeWorktrees,
                        ...repoSessions
                          .map((s) => s.branch)
                          .filter(
                            (b): b is string => !!b && b !== rp.defaultBranch
                          ),
                      ])
                    );

                    return (
                      <div key={rp.id} className="space-y-1">
                        {/* Repo Header Row */}
                        <div className="group flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() => toggleRepo(rp.id)}
                            className="flex min-w-0 flex-1 items-center gap-2 rounded-ds-sm px-2 py-1 text-left text-label font-semibold text-[var(--ink)] hover:bg-[var(--surface-hover)]"
                          >
                            {repoCollapsed ? (
                              <ChevronRight className="h-3 w-3 shrink-0 text-[var(--ink-muted)]" />
                            ) : (
                              <ChevronDown className="h-3 w-3 shrink-0 text-[var(--ink-muted)]" />
                            )}
                            <FolderGit2 className="h-3.5 w-3.5 shrink-0 text-[var(--ink-muted)]" />
                            <span className="truncate font-mono text-mono">
                              {rp.name}
                            </span>
                            {repoCollapsed && <span className="ml-auto font-mono text-mono-sm font-normal text-[var(--ink-muted)] tabular-nums">
                              {repoSessions.length}
                            </span>}
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              onNewSession({
                                spaceId: sp.id,
                                repoName: rp.name,
                                attachExisting: false,
                              })
                            }
                            title={`New worktree session in ${rp.name}`}
                            aria-label={`New session in ${rp.name}`}
                            className="rounded-ds-xs p-1 text-[var(--ink-muted)] pointer-fine:opacity-0 focus-visible:opacity-100 transition-opacity hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] group-hover:opacity-100"
                          >
                            <Plus className="h-3.5 w-3.5" />
                          </button>
                        </div>

                        {!repoCollapsed ? (
                          <div className="space-y-1">
                            {/* Worktree Branches */}
                            {extraBranches.filter((branch) => wholeRepo || matches(branch) || repoSessions.some((session) => session.branch === branch)).map((br) =>
                              renderBranchCard({
                                spaceId: sp.id,
                                repoId: rp.id,
                                repoName: rp.name,
                                branch: br,
                                branchSessions: repoSessions.filter(
                                  (s) => s.branch === br
                                ),
                                isDefault: false,
                              })
                            )}

                            {/* Default Branch (main) — also collapses into Orca card when >=2 sessions */}
                            {(wholeRepo || matches(rp.defaultBranch) || mainSessions.length > 0) && renderBranchCard({
                              spaceId: sp.id,
                              repoId: rp.id,
                              repoName: rp.name,
                              branch: rp.defaultBranch,
                              branchSessions: mainSessions,
                              isDefault: true,
                            })}

                            {/* Merged Archive Branches */}
                            {rp.mergedBranches.map((mb) => (
                              <div
                                key={mb}
                                className="flex items-center justify-between gap-2 px-3 py-1 text-label text-[var(--ink-muted)] opacity-65"
                              >
                                <div className="flex min-w-0 items-center gap-2">
                                  <GitBranch className="h-3 w-3 shrink-0" />
                                  <span className="truncate font-mono">{mb}</span>
                                </div>
                                <span className="shrink-0 text-label text-[var(--ok)]">
                                  Merged
                                </span>
                              </div>
                            ))}
                          </div>
                        ) : null}
                      </div>
                    );
                  })}


                </div>
              ) : null}
            </div>
          );
        })}
      </div>
    </aside>
  );
}
