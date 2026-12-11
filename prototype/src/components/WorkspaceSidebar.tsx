import { useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  Trash2,
  AlertCircle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  FolderGit2,
  GitBranch,
  Home,
  Loader2,
  Plus,
  Search,
} from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { RowMenu } from './RowMenu';
import type { RowMenuItem } from './RowMenu';
import type { OverviewItem } from '../lib/overview';
import { ENGINES } from '../data/initialData';
import type {
  AgentProfile,
  HealthzWorkflowState,
  SessionRecord,
  WorkspaceSpace,
} from '../types/studio';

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
  onArchiveSession: (id: string) => void;
  onRestoreSession: (id: string) => void;
  onDeleteSession: (id: string) => void;
  needs: OverviewItem[];
  /** Worker sessions that are waiting on you. */
  needsSessionIds: Set<string>;
  onOpenSearch: () => void;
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
  onArchiveSession,
  onRestoreSession,
  onDeleteSession,
  needs,
  needsSessionIds,
  onOpenSearch,
}: WorkspaceSidebarProps) {
  const [collapsedSpaces, setCollapsedSpaces] = useState<Record<string, boolean>>({});
  const [openArchives, setOpenArchives] = useState<Record<string, boolean>>({});
  const [menuSignal, setMenuSignal] = useState<{ id: string; n: number }>({ id: '', n: 0 });
  const [collapsedRepos, setCollapsedRepos] = useState<Record<string, boolean>>({});
  // Orca-style branch/worktree card expansion: collapsed shows compact icon-only agent summary strip,
  // expanded shows full conversation list under that branch or worktree.
  const [expandedBranches, setExpandedBranches] = useState<Record<string, boolean>>({});

  const toggleSpace = (id: string) =>
    setCollapsedSpaces((prev) => ({ ...prev, [id]: !prev[id] }));

  const toggleRepo = (id: string) =>
    setCollapsedRepos((prev) => ({ ...prev, [id]: !prev[id] }));

  const toggleBranch = (key: string) =>
    setExpandedBranches((prev) => ({ ...prev, [key]: !prev[key] }));

  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];
  const needsApproval = healthzState.approval === 'pending';
  const sessionNeeds = (s: SessionRecord) => needsSessionIds.has(s.id);

  const isSessionRunning = (s: SessionRecord) =>
    (s.id === 'healthz' && (!!typingAgentId || needsApproval)) ||
    s.id === 'pricing' ||
    (s.id.startsWith('goal-') && !!s.goalActive);

  const sessionMenu = (s: SessionRecord): RowMenuItem[] => {
    const busy = isSessionRunning(s) || sessionNeeds(s) ? 'Stop it first: it is running or waiting on you' : undefined;
    if (s.archived) {
      return [
        { label: 'Restore', icon: ArchiveRestore, onSelect: () => onRestoreSession(s.id) },
        { label: 'Delete…', icon: Trash2, danger: true, onSelect: () => onDeleteSession(s.id), disabledReason: s.dirty ? `Uncommitted changes in ${s.branch ?? 'its worktree'}` : undefined },
      ];
    }
    return [
      { label: 'Archive', icon: Archive, onSelect: () => onArchiveSession(s.id), disabledReason: busy },
      { label: 'Delete…', icon: Trash2, danger: true, onSelect: () => onDeleteSession(s.id), disabledReason: busy ?? (s.dirty ? `Uncommitted changes in ${s.branch ?? 'its worktree'}` : undefined) },
    ];
  };

  const renderSessionRow = (s: SessionRecord, compact = false) => {
    const ag = agentById(s.leadAgentId);
    const eng = ENGINES[ag.engine];
    const active = activeTab === s.id;
    const running = isSessionRunning(s);
    const waiting = sessionNeeds(s);

    return (
      <div
        key={s.id}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenuSignal({ id: s.id, n: Date.now() });
        }}
        className={`group flex items-center gap-1 rounded-ds-md pr-1 transition-colors ${
          active ? 'bg-[var(--accent-soft)]' : 'hover:bg-[var(--surface-hover)]'
        }`}
      >
        <button
          type="button"
          onClick={() => onOpenSession(s.id)}
          title={`${s.title} · ${ag.name} (${eng.name})`}
          className={`flex min-w-0 flex-1 items-center gap-2 px-2 py-2 text-left text-body-sm ${
            active ? 'font-medium text-[var(--accent)]' : s.archived ? 'text-[var(--ink-muted)]' : 'text-[var(--ink-secondary)] hover:text-[var(--ink)]'
          }`}
        >
          {s.archived ? (
            <Archive className="h-3 w-3 shrink-0 text-[var(--ink-muted)]" />
          ) : waiting ? (
            <AlertCircle aria-label="Needs you" className="h-3 w-3 shrink-0 text-[var(--warn)]" />
          ) : running ? (
            <Loader2 className="h-3 w-3 shrink-0 animate-spin text-[var(--accent)]" />
          ) : (
            <CheckCircle2 className="h-3 w-3 shrink-0 text-[var(--ok)] opacity-80" />
          )}
          <AgentIcon agent={ag} size="xs" />
          <span className="min-w-0 flex-1 truncate">{s.title}</span>
          {!compact ? (
            <span className="shrink-0 font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
              {s.createdAt}
            </span>
          ) : null}
        </button>
        <RowMenu label={`More for ${s.title}`} items={sessionMenu(s)} openSignal={menuSignal.id === s.id ? menuSignal.n : 0} />
      </div>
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
    const isExpanded = !!expandedBranches[brKey];
    const hasRunning = branchSessions.some(isSessionRunning);
    const hasNeeds = branchSessions.some(sessionNeeds);
    const isHealthzBr = branch === 'job/kai-healthz';
    const latestTime = branchSessions[0]?.createdAt || '';
    const useGroupedCard = branchSessions.length >= 2 || (!isDefault && branchSessions.length > 0);

    // Single-chat default branch (Orca style: branch row + 1 compact chat row underneath)
    if (!useGroupedCard) {
      return (
        <div key={branch} className="space-y-1 px-1">
          <div className="group flex items-center gap-2 rounded-ds-sm px-2 py-1 text-label text-[var(--ink-muted)] hover:bg-[var(--surface-hover)]">
            <GitBranch className="h-3 w-3 shrink-0" />
            <span className="truncate font-mono">{branch}</span>
            {isDefault ? (
              <Home
                className="h-3 w-3 shrink-0 opacity-60"
                aria-label="Default branch"
              />
            ) : null}
            <button
              type="button"
              onClick={() =>
                onNewSession({
                  spaceId,
                  repoName,
                  branch,
                  attachExisting: true,
                })
              }
              title={`New chat on ${repoName} (${branch})`}
              aria-label={`New chat on ${branch}`}
              className="ml-auto rounded-ds-xs p-1 text-[var(--ink-muted)] opacity-0 transition-opacity hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] group-hover:opacity-100"
            >
              <Plus className="h-3 w-3" />
            </button>
          </div>
          {branchSessions.length > 0 ? (
            <div className="space-y-1 pl-1">
              {branchSessions.map((s) => renderSessionRow(s))}
            </div>
          ) : null}
        </div>
      );
    }

    return (
      <div
        key={branch}
        className={`rounded-ds-md border transition-colors ${
          hasActiveSession
            ? 'border-[var(--border-strong)] bg-[var(--surface-subtle)]'
            : 'border-transparent hover:border-[var(--border-subtle)] hover:bg-[var(--surface-subtle)]/60'
        }`}
      >
        {/* Branch / Worktree Header */}
        <div className="group flex items-center gap-2 px-2 py-2">
          <button
            type="button"
            onClick={() => toggleBranch(brKey)}
            className="flex min-w-0 flex-1 items-center gap-2 text-left"
          >
            {hasNeeds ? (
              <AlertCircle aria-label="Needs you" className="h-3.5 w-3.5 shrink-0 text-[var(--warn)]" />
            ) : hasRunning ? (
              <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--accent)]" />
            ) : (
              <GitBranch
                className={`h-3.5 w-3.5 shrink-0 ${
                  isDefault ? 'text-[var(--ink-muted)]' : 'text-[var(--accent)]'
                }`}
              />
            )}
            <span className="min-w-0 truncate font-mono text-mono-sm font-medium text-[var(--ink)]">
              {branch}
            </span>
            {isDefault ? (
              <Home
                className="h-3 w-3 shrink-0 text-[var(--ink-muted)] opacity-70"
                aria-label="Default branch"
              />
            ) : null}
          </button>
          {isHealthzBr && healthzState.merged ? (
            <span className="shrink-0 text-label font-medium text-[var(--ok)]">
              Merged
            </span>
          ) : latestTime ? (
            <span className="shrink-0 font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
              {latestTime}
            </span>
          ) : null}
          <button
            type="button"
            onClick={() =>
              onNewSession({
                spaceId,
                repoName,
                branch,
                attachExisting: true,
              })
            }
            title={`New chat on ${branch}`}
            aria-label={`New chat on ${branch}`}
            className="rounded-ds-xs p-1 text-[var(--ink-muted)] opacity-0 transition-opacity hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] group-hover:opacity-100"
          >
            <Plus className="h-3 w-3" />
          </button>
        </div>

        {/* Collapsed Orca Icon-Only Agent Summary Strip OR Expanded Chat List */}
        {!isExpanded ? (
          <button
            type="button"
            onClick={() => toggleBranch(brKey)}
            title={`Show ${branchSessions.length} chats in ${branch}`}
            className="mx-2 mb-2 flex w-[calc(100%-1rem)] items-center justify-between gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-1 text-left transition-colors hover:border-[var(--border-strong)]"
          >
            <div className="flex items-center gap-2 overflow-hidden">
              {branchSessions.slice(0, 3).map((s) => {
                const ag = agentById(s.leadAgentId);
                const run = isSessionRunning(s);
                const nd = sessionNeeds(s);
                const isAct = activeTab === s.id;
                return (
                  <span
                    key={s.id}
                    className={`inline-flex items-center gap-1 rounded-ds-sm px-1 py-1 ${
                      isAct
                        ? 'bg-[var(--accent-soft)] ring-1 ring-[var(--accent)]/30'
                        : 'bg-[var(--surface-subtle)]'
                    }`}
                    title={`${s.title} · ${ag.name}`}
                  >
                    {nd ? (
                      <AlertCircle className="h-2.5 w-2.5 text-[var(--warn)]" />
                    ) : run ? (
                      <Loader2 className="h-2.5 w-2.5 animate-spin text-[var(--accent)]" />
                    ) : (
                      <CheckCircle2 className="h-2.5 w-2.5 text-[var(--ok)]" />
                    )}
                    <AgentIcon agent={ag} size="xs" showTooltip={false} />
                  </span>
                );
              })}
              {branchSessions.length > 3 ? (
                <span className="font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                  +{branchSessions.length - 3}
                </span>
              ) : null}
            </div>
            <ChevronRight className="h-3 w-3 shrink-0 text-[var(--ink-muted)]" />
          </button>
        ) : (
          <div className="space-y-1 px-2 pb-2">
            <button
              type="button"
              onClick={() => toggleBranch(brKey)}
              className="flex w-full items-center justify-between px-2 py-1 text-label text-[var(--ink-muted)] hover:text-[var(--ink)]"
            >
              <span className="tabular-nums">
                {branchSessions.length}{' '}
                {branchSessions.length === 1 ? 'agent' : 'agents'}
              </span>
              <ChevronDown className="h-3 w-3" />
            </button>
            {branchSessions.map((s) => renderSessionRow(s))}
          </div>
        )}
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
      {/* Orca-clean Search & Quick Actions Header */}
      <div className="flex flex-col gap-2 border-b border-[var(--border-subtle)] p-3">
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onOpenSearch}
            className="flex flex-1 items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink-muted)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--ink)]"
          >
            <Search className="h-3.5 w-3.5 shrink-0" />
            <span className="flex-1 text-left">Search</span>
            <span className="font-mono text-mono-sm">⌘K</span>
          </button>
          <button
            type="button"
            onClick={() => onNewSession()}
            title="New session"
            aria-label="New session"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ds-md bg-[var(--primary)] text-[var(--on-primary)] transition-colors hover:opacity-90 dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
          >
            <Plus className="h-4 w-4" strokeWidth={2.2} />
          </button>
        </div>
      </div>

      {/* Direct Agents + Spaces & Repos Tree */}
      <div className="flex-1 overflow-y-auto px-3 py-3">
        {/* Direct agents, listed straight away (no section heading) */}
        <div className="mb-4 space-y-1 border-b border-[var(--border-subtle)] pb-3">
          {agents.map((ag) => {
            const directChats = sessions.filter(
              (s) => s.spaceId === 'direct' && s.leadAgentId === ag.id
            );
            const primaryChat = directChats[0];
            const isActive = directChats.some((c) => c.id === activeTab);

            return (
              <div key={ag.id} className="space-y-1">
                <div
                  data-tour={ag.id === 'rhea' ? 'home-chat' : undefined}
                  className={`group flex items-center gap-2 rounded-ds-md px-2 py-2 transition-colors ${
                    isActive
                      ? 'bg-[var(--accent-soft)]'
                      : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => onOpenDirectAgent(ag.id)}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  >
                    <AgentIcon agent={ag} size="sm" showTooltip={false} />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-1">
                        <span
                          className={`truncate text-body-sm font-medium ${
                            isActive ? 'text-[var(--accent)]' : 'text-[var(--ink)]'
                          }`}
                        >
                          {ag.name}
                        </span>
                        {primaryChat ? (
                          <span className="shrink-0 font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
                            {primaryChat.createdAt}
                          </span>
                        ) : null}
                      </div>
                      <div className="truncate text-label text-[var(--ink-muted)]">
                        {primaryChat ? primaryChat.title : ag.role}
                      </div>
                    </div>
                  </button>
                  <button
                    type="button"
                    onClick={() => onOpenDirectAgent(ag.id, true)}
                    title={`New direct chat with ${ag.name}`}
                    aria-label={`New direct chat with ${ag.name}`}
                    className="rounded-ds-xs p-1 text-[var(--ink-muted)] opacity-0 transition-opacity hover:bg-[var(--surface)] hover:text-[var(--accent)] group-hover:opacity-100"
                  >
                    <Plus className="h-3 w-3" />
                  </button>
                </div>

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
            Spaces & repos · {sessions.filter((s) => s.spaceId !== 'direct' && !s.archived).length}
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
          const collapsed = !!collapsedSpaces[sp.id];
          const looseSessions = sessions.filter(
            (s) => s.spaceId === sp.id && !s.repoName && !s.archived
          );
          const archived = sessions.filter((s) => s.spaceId === sp.id && s.archived);
          const spaceNeeds = needs.filter((n) => n.spaceId === sp.id).length;

          return (
            <div key={sp.id} className="mb-4">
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
                  className="rounded-ds-xs p-1 text-[var(--ink-muted)] opacity-0 transition-opacity hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] group-hover:opacity-100"
                >
                  <Plus className="h-3.5 w-3.5" />
                </button>
              </div>

              {!collapsed ? (
                <div className="mt-2 space-y-3 pl-1">
                  {sp.repos.map((rp) => {
                    const repoCollapsed = !!collapsedRepos[rp.id];
                    const repoSessions = sessions.filter(
                      (s) => s.spaceId === sp.id && s.repoName === rp.name && !s.archived
                    );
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
                      <div key={rp.id} className="space-y-2">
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
                            <span className="ml-auto font-mono text-mono-sm font-normal text-[var(--ink-muted)] tabular-nums">
                              {repoSessions.length}
                            </span>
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
                            className="rounded-ds-xs p-1 text-[var(--ink-muted)] opacity-0 transition-opacity hover:bg-[var(--accent-soft)] hover:text-[var(--accent)] group-hover:opacity-100"
                          >
                            <Plus className="h-3.5 w-3.5" />
                          </button>
                        </div>

                        {!repoCollapsed ? (
                          <div className="space-y-2 pl-2">
                            {/* Worktree Branches */}
                            {extraBranches.map((br) =>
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
                            {renderBranchCard({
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

                  {/* Research / Repo-less Space Chats */}
                  {looseSessions.length > 0 ? (
                    <div className="space-y-1 pl-1">
                      {looseSessions.map((s) => renderSessionRow(s))}
                    </div>
                  ) : null}

                  {archived.length > 0 ? (
                    <div className="pl-1">
                      <button
                        type="button"
                        aria-expanded={!!openArchives[sp.id]}
                        onClick={() => setOpenArchives((prev) => ({ ...prev, [sp.id]: !prev[sp.id] }))}
                        className="flex w-full items-center gap-2 rounded-ds-sm px-2 py-1 text-left text-label text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                      >
                        {openArchives[sp.id] ? <ChevronDown className="h-3 w-3" /> : <ChevronRight className="h-3 w-3" />}
                        Archived · {archived.length}
                      </button>
                      {openArchives[sp.id] ? <div className="space-y-1">{archived.map((s) => renderSessionRow(s))}</div> : null}
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>
          );
        })}
      </div>
    </aside>
  );
}
