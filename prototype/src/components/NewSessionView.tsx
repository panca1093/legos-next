import { useEffect, useMemo, useState } from 'react';
import { ArrowRight, FolderGit2, GitBranch, MessageSquare, Plus } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import type { NewSessionTarget } from './WorkspaceSidebar';
import type { AgentProfile, WorkspaceSpace } from '../types/studio';

interface NewSessionViewProps {
  spaces: WorkspaceSpace[];
  agents: AgentProfile[];
  initialTarget?: NewSessionTarget | null;
  onOpenAddSpace: () => void;
  onCreateSession: (config: {
    title: string;
    spaceId: string;
    repoName?: string;
    branch?: string;
    leadAgentId: string;
    initialPrompt: string;
  }) => void;
}

export function NewSessionView({
  spaces,
  agents,
  initialTarget,
  onOpenAddSpace,
  onCreateSession,
}: NewSessionViewProps) {
  const presets = useMemo(() => {
    const list: {
      id: string;
      label: string;
      detail: string;
      spaceId: string;
      repoName?: string;
      defaultBranch?: string;
      icon: typeof GitBranch;
    }[] = [];

    for (const sp of spaces) {
      if (sp.repos.length > 0) {
        for (const rp of sp.repos) {
          list.push({
            id: `${sp.id}:${rp.name}`,
            label: rp.name,
            detail: `${sp.name} · base ${rp.defaultBranch}`,
            spaceId: sp.id,
            repoName: rp.name,
            defaultBranch: rp.defaultBranch,
            icon: FolderGit2,
          });
        }
      } else {
        list.push({
          id: `${sp.id}:talk`,
          label: `${sp.name} · research`,
          detail: `${sp.docCount} docs · ${sp.linkCount} links · no repo`,
          spaceId: sp.id,
          repoName: undefined,
          icon: MessageSquare,
        });
      }
    }
    return list;
  }, [spaces]);

  const computePresetId = (t?: NewSessionTarget | null) => {
    if (!t) return presets[0]?.id || '';
    if (t.repoName) {
      const match = presets.find(
        (p) => p.spaceId === t.spaceId && p.repoName === t.repoName
      );
      if (match) return match.id;
    }
    const spMatch = presets.find((p) => p.spaceId === t.spaceId);
    return spMatch?.id || presets[0]?.id || '';
  };

  const [selectedPresetId, setSelectedPresetId] = useState<string>(() =>
    computePresetId(initialTarget)
  );
  const [branchMode, setBranchMode] = useState<'new' | 'existing'>(
    initialTarget?.attachExisting && initialTarget.branch ? 'existing' : 'new'
  );
  const [existingBranch, setExistingBranch] = useState<string>(
    initialTarget?.branch || 'main'
  );
  const [branchSlug, setBranchSlug] = useState('idempotency-audit');
  const [leadAgentId, setLeadAgentId] = useState(agents[0]?.id || 'rhea');
  const [prompt, setPrompt] = useState('');
  const [showFull, setShowFull] = useState(false);

  useEffect(() => {
    if (initialTarget) {
      setSelectedPresetId(computePresetId(initialTarget));
      if (initialTarget.attachExisting && initialTarget.branch) {
        setBranchMode('existing');
        setExistingBranch(initialTarget.branch);
      } else {
        setBranchMode('new');
        setExistingBranch(initialTarget.branch || 'main');
      }
    }
  }, [initialTarget, presets]);

  const preset =
    presets.find((p) => p.id === selectedPresetId) || presets[0];

  const availableBranches = useMemo(() => {
    if (!preset?.repoName) return [];
    const sp = spaces.find((s) => s.id === preset.spaceId);
    const rp = sp?.repos.find((r) => r.name === preset.repoName);
    if (!rp) return ['main'];
    return Array.from(
      new Set([
        rp.defaultBranch,
        ...rp.activeWorktrees,
        ...(initialTarget?.branch ? [initialTarget.branch] : []),
      ])
    );
  }, [preset, spaces, initialTarget?.branch]);

  const quick = !showFull && !!initialTarget?.attachExisting && !!initialTarget.branch && !!initialTarget.repoName;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!preset) return;
    const cleanPrompt =
      prompt.trim() ||
      (preset.repoName
        ? `Audit ${preset.repoName} and propose a focused goal with verification checks.`
        : 'Synthesize the key open questions in this space.');
    const shortTitle =
      cleanPrompt.length > 42 ? `${cleanPrompt.slice(0, 42).trim()}…` : cleanPrompt;

    const finalBranch = !preset.repoName
      ? undefined
      : branchMode === 'existing'
        ? existingBranch || preset.defaultBranch || 'main'
        : `job/${branchSlug.trim().replace(/[^a-z0-9-_]/gi, '-') || 'task'}`;

    onCreateSession({
      title: shortTitle,
      spaceId: preset.spaceId,
      repoName: preset.repoName,
      branch: finalBranch,
      leadAgentId,
      initialPrompt: cleanPrompt,
    });
  };

  const agentPicker = (
    <div className="flex flex-wrap gap-2">
      {agents.map((ag) => {
        const active = ag.id === leadAgentId;
        return (
          <button
            key={ag.id}
            type="button"
            onClick={() => setLeadAgentId(ag.id)}
            className={`flex items-center gap-2 rounded-ds-md border px-3 py-2 text-label font-medium transition-colors whitespace-nowrap ${
              active
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
            }`}
          >
            <AgentIcon agent={ag} size="xs" showTooltip={false} />
            {ag.name}
          </button>
        );
      })}
    </div>
  );

  if (quick) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto p-8">
        <form onSubmit={handleSubmit} className="w-full max-w-xl space-y-4">
          <div>
            <h1 className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">New session</h1>
            <p className="mt-1 flex flex-wrap items-center gap-2 text-label text-[var(--ink-muted)]">
              <GitBranch className="h-3.5 w-3.5 text-[var(--accent)]" />
              <span className="font-mono text-[var(--ink)]">{initialTarget?.repoName}</span>
              <span>·</span>
              <span className="font-mono text-[var(--ink)]">{initialTarget?.branch}</span>
              <button type="button" onClick={() => setShowFull(true)} className="ml-1 text-[var(--accent)] hover:underline">
                Change
              </button>
            </p>
          </div>
          <div className="space-y-2">
            <span className="text-label font-medium text-[var(--ink-muted)]">Agent · leads this session and brings in the others when needed</span>
            {agentPicker}
          </div>
          <div className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] focus-within:border-[var(--accent)]">
            <textarea
              rows={3}
              autoFocus
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) handleSubmit(e as unknown as React.FormEvent);
              }}
              placeholder="Describe a goal, bug, or question…"
              className="w-full resize-none rounded-ds-md bg-transparent p-4 text-body text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
            />
            <div className="flex items-center justify-between px-3 pb-3">
              <span className="text-label text-[var(--ink-muted)]">⌘↵ to start</span>
              <button
                type="submit"
                aria-label="Start session"
                className="flex h-8 w-8 items-center justify-center rounded-full bg-[var(--primary)] text-[var(--on-primary)] transition-colors hover:bg-[var(--primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
              >
                <ArrowRight className="h-4 w-4" />
              </button>
            </div>
          </div>
        </form>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto p-8">
      <form onSubmit={handleSubmit} className="w-full max-w-2xl space-y-6">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <div className="space-y-1">
            <h1 className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">
              {initialTarget?.branch
                ? `New session on ${initialTarget.branch}`
                : initialTarget?.repoName
                  ? `New session in ${initialTarget.repoName}`
                  : 'Start a new session'}
            </h1>
            <p className="text-body text-[var(--ink-secondary)]">
              Attach to an existing branch/worktree or spin up an isolated git worktree so agents never collide.
            </p>
          </div>
          <button
            type="button"
            onClick={onOpenAddSpace}
            className="flex items-center gap-1 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--accent)] hover:bg-[var(--accent-soft)] whitespace-nowrap"
          >
            <Plus className="h-3.5 w-3.5" />
            Add space / repo
          </button>
        </div>

        {/* Target Repository / Space */}
        <div className="space-y-2">
          <div className="text-label font-medium text-[var(--ink-muted)]">
            Repository or space
          </div>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            {presets.map((item) => {
              const Icon = item.icon;
              const active = item.id === preset?.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setSelectedPresetId(item.id)}
                  className={`flex items-start gap-3 rounded-ds-md border p-3 text-left transition-colors ${
                    active
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                      : 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'
                  }`}
                >
                  <Icon
                    className={`mt-1 h-4 w-4 shrink-0 ${
                      active ? 'text-[var(--accent)]' : 'text-[var(--ink-muted)]'
                    }`}
                  />
                  <div className="min-w-0">
                    <div className="truncate text-body font-semibold text-[var(--ink)]">
                      {item.label}
                    </div>
                    <div className="mt-1 text-label text-[var(--ink-muted)]">
                      {item.detail}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        {/* Branch / Worktree Mode */}
        {preset?.repoName ? (
          <div className="space-y-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-label font-medium text-[var(--ink)]">
                <GitBranch className="h-3.5 w-3.5 text-[var(--accent)]" />
                Branch / worktree
              </span>
              <div
                role="tablist"
                aria-label="Worktree mode"
                className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1"
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={branchMode === 'existing'}
                  onClick={() => setBranchMode('existing')}
                  className={`rounded-ds-sm px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                    branchMode === 'existing'
                      ? 'bg-[var(--primary)] text-[var(--on-primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]'
                      : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                  }`}
                >
                  Existing branch / worktree
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={branchMode === 'new'}
                  onClick={() => setBranchMode('new')}
                  className={`rounded-ds-sm px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                    branchMode === 'new'
                      ? 'bg-[var(--primary)] text-[var(--on-primary)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]'
                      : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                  }`}
                >
                  New isolated worktree
                </button>
              </div>
            </div>

            {branchMode === 'existing' ? (
              <div className="flex flex-wrap gap-2">
                {availableBranches.map((br) => {
                  const active = existingBranch === br;
                  return (
                    <button
                      key={br}
                      type="button"
                      onClick={() => setExistingBranch(br)}
                      className={`rounded-ds-md border px-3 py-2 font-mono text-label transition-colors ${
                        active
                          ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                          : 'border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                      }`}
                    >
                      {br}
                    </button>
                  );
                })}
              </div>
            ) : (
              <div className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 font-mono text-label focus-within:border-[var(--accent)]">
                <span className="text-[var(--ink-muted)]">job/</span>
                <input
                  type="text"
                  value={branchSlug}
                  onChange={(e) => setBranchSlug(e.target.value)}
                  className="min-w-0 flex-1 bg-transparent text-[var(--ink)] focus:outline-none"
                />
              </div>
            )}
          </div>
        ) : null}

        {/* Lead Agent */}
        <div className="space-y-2">
          <span className="text-label font-medium text-[var(--ink-muted)]">
            Lead agent
          </span>
          <div className="flex flex-wrap gap-2">
            {agents.map((ag) => {
              const active = ag.id === leadAgentId;
              return (
                <button
                  key={ag.id}
                  type="button"
                  onClick={() => setLeadAgentId(ag.id)}
                  className={`flex items-center gap-2 rounded-ds-md border px-3 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                    active
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                  }`}
                >
                  <AgentIcon agent={ag} size="xs" showTooltip={false} />
                  {ag.name}
                </button>
              );
            })}
          </div>
        </div>

        {/* Prompt */}
        <label className="block space-y-2">
          <span className="text-label font-medium text-[var(--ink-muted)]">
            What should the team accomplish?
          </span>
          <textarea
            rows={3}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="Describe a goal, bug, or question…"
            className="w-full resize-none rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-4 text-body text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none"
          />
        </label>

        <div className="flex items-center justify-between pt-1">
          <span className="text-label text-[var(--ink-muted)]">
            Space memory, MCP servers, and approval guardrails attach automatically.
          </span>
          <button
            type="submit"
            className="flex items-center gap-2 rounded-ds-md bg-[var(--primary)] px-4 py-2 text-label font-medium text-[var(--on-primary)] transition-colors hover:bg-[var(--primary)] whitespace-nowrap dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
          >
            Start session
            <ArrowRight className="h-3.5 w-3.5" />
          </button>
        </div>
      </form>
    </div>
  );
}
