import { useEffect, useState } from 'react';
import { Folder, FolderGit2, GitBranch, Link2, Plus, X } from 'lucide-react';
import type { AgentProfile, McpServer, WorkspaceSpace } from '../types/studio';

interface AddSpaceModalProps {
  open: boolean;
  defaultSpaceId?: string;
  spaces: WorkspaceSpace[];
  agents: AgentProfile[];
  mcpServers: McpServer[];
  onClose: () => void;
  onAddSpace: (space: WorkspaceSpace, initialRepo?: { name: string; remoteUrl: string; defaultBranch: string }) => void;
  onAddRepoToSpace: (
    spaceId: string,
    repo: { name: string; remoteUrl: string; defaultBranch: string }
  ) => void;
}

const REPO_SOURCES = [
  { id: 'local', title: 'Browse local', icon: Folder },
  { id: 'clone', title: 'Clone from URL', icon: Link2 },
  { id: 'create', title: 'Create new repo', icon: Plus },
] as const;

const SPACE_COLORS = ['#0f766e', '#0369a1', '#4338ca', '#b45309', '#334155'];

export function AddSpaceModal({
  open,
  defaultSpaceId,
  spaces,
  agents,
  mcpServers,
  onClose,
  onAddSpace,
  onAddRepoToSpace,
}: AddSpaceModalProps) {
  const [mode, setMode] = useState<'space' | 'repo'>('space');
  const [targetSpaceId, setTargetSpaceId] = useState(spaces[0]?.id || 'payments');

  // New space fields
  const [spaceName, setSpaceName] = useState('');
  const [spaceDesc, setSpaceDesc] = useState('');
  const [spaceColor, setSpaceColor] = useState(SPACE_COLORS[0]);
  const [budgetLimit, setBudgetLimit] = useState(150);

  // Repo fields
  const [attachRepo, setAttachRepo] = useState(true);
  const [sourceMode, setSourceMode] = useState<(typeof REPO_SOURCES)[number]['id']>('local');
  const [repoName, setRepoName] = useState('');
  const [remoteUrl, setRemoteUrl] = useState('');
  const [defaultBranch, setDefaultBranch] = useState('main');

  // Assignments
  const [selectedAgentIds, setSelectedAgentIds] = useState<string[]>(['rhea', 'kai', 'iris']);
  const [selectedMcpIds, setSelectedMcpIds] = useState<string[]>(['mcp-github']);

  useEffect(() => {
    if (open) {
      if (defaultSpaceId) {
        setMode('repo');
        setTargetSpaceId(defaultSpaceId);
      } else {
        setMode('space');
        setTargetSpaceId(spaces[0]?.id || 'payments');
      }
      setSpaceName('');
      setSpaceDesc('');
      setSourceMode('local');
      setRepoName('');
      setRemoteUrl('');
      setDefaultBranch('main');
    }
  }, [open, defaultSpaceId, spaces]);

  if (!open) return null;

  const location = remoteUrl.trim();
  const derivedName = location.replace(/\/+$/, '').replace(/\.git$/i, '').split(/[/:]/).filter(Boolean).at(-1) || '';
  const name = repoName.trim() || (sourceMode !== 'create' ? derivedName : '');
  const repository = name && (sourceMode === 'create' || location)
    ? { name, remoteUrl: sourceMode === 'create' ? '' : location, defaultBranch: defaultBranch.trim() || 'main' }
    : undefined;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (mode === 'repo') {
      if (!repository || !targetSpaceId) return;
      onAddRepoToSpace(targetSpaceId, repository);
      onClose();
      return;
    }

    const cleanSpaceName = spaceName.trim();
    if (!cleanSpaceName) return;

    const id = `space-${Date.now()}`;
    const initialRepo = attachRepo ? repository : undefined;

    const newSpace: WorkspaceSpace = {
      id,
      name: cleanSpaceName,
      icon: cleanSpaceName[0].toUpperCase(),
      color: spaceColor,
      description:
        spaceDesc.trim() ||
        'Isolated agent workspace with dedicated memory and git worktrees.',
      repos: initialRepo
        ? [
            {
              id: `repo-${Date.now()}`,
              name: initialRepo.name,
              remoteUrl: initialRepo.remoteUrl,
              defaultBranch: initialRepo.defaultBranch,
              activeWorktrees: [],
              mergedBranches: [],
            },
          ]
        : [],
      docCount: 0,
      linkCount: 0,
      budgetLimitUsd: budgetLimit,
      spentUsd: 0,
      active: true,
    };

    onAddSpace(newSpace, initialRepo);
    onClose();
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Add space or repository"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--scrim)] p-4 backdrop-blur-xs"
      onClick={onClose}
    >
      <form
        onClick={(e) => e.stopPropagation()}
        onSubmit={handleSubmit}
        className="flex max-h-[90dvh] w-full max-w-xl flex-col overflow-hidden rounded-ds-lg border border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
      >
        <div className="flex shrink-0 items-center justify-between border-b border-[var(--border-subtle)] px-6 py-3">
          <div>
            <h2 className="font-display text-title font-semibold text-[var(--ink)]">
              {mode === 'space' ? 'Create workspace' : 'Connect git repository'}
            </h2>
            <p className="text-label text-[var(--ink-muted)]">
              Spaces scope shared memory, repositories, agent access, and monthly spend caps.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="rounded-ds-md p-2 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="max-h-[72vh] space-y-5 overflow-y-auto px-6 py-5 text-body">
          {/* Mode Switch */}
          <div
            role="tablist"
            aria-label="Creation mode"
            className="grid grid-cols-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-1"
          >
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'space'}
              onClick={() => setMode('space')}
              className={`rounded-ds-md py-2 text-label font-medium transition-colors ${
                mode === 'space'
                  ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                  : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
              }`}
            >
              New Space
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'repo'}
              onClick={() => setMode('repo')}
              className={`rounded-ds-md py-2 text-label font-medium transition-colors ${
                mode === 'repo'
                  ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                  : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
              }`}
            >
              Add Repo to Space
            </button>
          </div>

          {mode === 'space' ? (
            <>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <label className="space-y-1 sm:col-span-2">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Space name
                  </span>
                  <input
                    type="text"
                    required
                    value={spaceName}
                    onChange={(e) => setSpaceName(e.target.value)}
                    placeholder="e.g. Billing Core"
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Monthly cap (USD)
                  </span>
                  <input
                    type="number"
                    min={20}
                    max={2000}
                    step={10}
                    value={budgetLimit}
                    onChange={(e) => setBudgetLimit(Number(e.target.value) || 100)}
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-body text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <label className="space-y-1 sm:col-span-2">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Description
                  </span>
                  <input
                    type="text"
                    value={spaceDesc}
                    onChange={(e) => setSpaceDesc(e.target.value)}
                    placeholder="Scope of repos, docs, and memory"
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <div className="space-y-2">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Emblem color
                  </span>
                  <div className="flex items-center gap-2 pt-1">
                    {SPACE_COLORS.map((c) => (
                      <button
                        key={c}
                        type="button"
                        onClick={() => setSpaceColor(c)}
                        aria-label={`Select color ${c}`}
                        className={`h-6 w-6 rounded-full transition-transform ${
                          spaceColor === c ? 'scale-110 ring-2 ring-offset-2 ring-[var(--accent)]' : ''
                        }`}
                        style={{ backgroundColor: c }}
                      />
                    ))}
                  </div>
                </div>
              </div>

              <label className="flex cursor-pointer items-center gap-3 text-label font-medium text-[var(--ink)]">
                <input
                  type="checkbox"
                  checked={attachRepo}
                  onChange={(e) => setAttachRepo(e.target.checked)}
                  className="h-4 w-4 accent-[var(--accent-bright)]"
                />
                Connect an initial git repository now
              </label>
            </>
          ) : (
            <label className="block space-y-1">
              <span className="text-label font-medium text-[var(--ink-muted)]">
                Target space
              </span>
              <select
                value={targetSpaceId}
                onChange={(e) => setTargetSpaceId(e.target.value)}
                className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
              >
                {spaces.map((sp) => (
                  <option key={sp.id} value={sp.id}>
                    {sp.name} ({sp.repos.length} repos)
                  </option>
                ))}
              </select>
            </label>
          )}

          {/* Repo Config Section */}
          {mode === 'repo' || attachRepo ? (
            <div className="space-y-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-4">
              <div className="flex items-center gap-2 text-label font-semibold text-[var(--ink)]">
                <FolderGit2 className="h-4 w-4 text-[var(--accent)]" />
                Repository configuration
              </div>

              <div className="grid gap-2 sm:grid-cols-3" role="radiogroup" aria-label="Repository source">
                {REPO_SOURCES.map(({ id, title, icon: Icon }) => (
                  <button key={id} type="button" role="radio" aria-checked={sourceMode === id}
                    className={`flex items-center gap-2 rounded-ds-md border p-2 text-label ${sourceMode === id ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border-subtle)] bg-[var(--surface)]'}`}
                    onClick={() => { setSourceMode(id); setRemoteUrl(''); }}>
                    <Icon size={16} aria-hidden />{title}
                  </button>
                ))}
              </div>
              {sourceMode !== 'create' && <label className="block space-y-1">
                <span className="text-label text-[var(--ink-muted)]">{sourceMode === 'local' ? 'Repository folder' : 'Repository URL'}</span>
                <input type="text" value={remoteUrl} onChange={(e) => setRemoteUrl(e.target.value)}
                  placeholder={sourceMode === 'local' ? '~/code/billing-worker' : 'https://github.com/team/project.git'}
                  className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
              </label>}
              {sourceMode !== 'local' && <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <label className="space-y-1 sm:col-span-2">
                  <span className="text-label text-[var(--ink-muted)]">{sourceMode === 'create' ? 'Repository name' : 'Name (optional)'}</span>
                  <input type="text" value={repoName} onChange={(e) => setRepoName(e.target.value)}
                    placeholder={derivedName || 'e.g. billing-worker'}
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
                </label>
                {sourceMode === 'create' && <label className="space-y-1">
                  <span className="text-label text-[var(--ink-muted)]">Default branch</span>
                  <div className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2">
                    <GitBranch size={14} className="text-[var(--ink-muted)]" aria-hidden />
                    <input type="text" value={defaultBranch} onChange={(e) => setDefaultBranch(e.target.value)}
                      className="w-full bg-transparent font-mono text-mono text-[var(--ink)] focus:outline-none" />
                  </div>
                </label>}
              </div>}
            </div>
          ) : null}

          {/* Agent & MCP Access for new Space */}
          {mode === 'space' ? (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <div className="space-y-2">
                <div className="text-label font-medium text-[var(--ink-muted)]">
                  Assigned agents
                </div>
                <div className="flex flex-wrap gap-2">
                  {agents.map((ag) => {
                    const active = selectedAgentIds.includes(ag.id);
                    return (
                      <button
                        key={ag.id}
                        type="button"
                        onClick={() =>
                          setSelectedAgentIds((prev) =>
                            active ? prev.filter((id) => id !== ag.id) : [...prev, ag.id]
                          )
                        }
                        className={`rounded-ds-md border px-3 py-1 text-label transition-colors ${
                          active
                            ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                            : 'border-[var(--border-subtle)] text-[var(--ink-secondary)]'
                        }`}
                      >
                        {ag.name}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="space-y-2">
                <div className="text-label font-medium text-[var(--ink-muted)]">
                  MCP tools in scope
                </div>
                <div className="flex flex-wrap gap-2">
                  {mcpServers.slice(0, 4).map((m) => {
                    const active = selectedMcpIds.includes(m.id);
                    return (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() =>
                          setSelectedMcpIds((prev) =>
                            active ? prev.filter((id) => id !== m.id) : [...prev, m.id]
                          )
                        }
                        className={`rounded-ds-md border px-3 py-1 text-label transition-colors ${
                          active
                            ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                            : 'border-[var(--border-subtle)] text-[var(--ink-secondary)]'
                        }`}
                      >
                        {m.name}
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>
          ) : null}
        </div>

        <div className="flex shrink-0 items-center justify-end gap-3 border-t border-[var(--border-subtle)] px-6 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-ds-md px-4 py-2 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={mode === 'repo' ? !repository || !targetSpaceId : !spaceName.trim()}
            className="flex items-center gap-2 rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] transition-colors hover:bg-[var(--accent-bright)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
          >
            <Plus className="h-3.5 w-3.5" />
            {mode === 'space' ? 'Create space' : 'Connect repository'}
          </button>
        </div>
      </form>
    </div>
  );
}
