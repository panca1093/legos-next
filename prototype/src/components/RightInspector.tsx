import { useMemo, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FileCode2,
  Folder,
  GitBranch,
  Loader2,
  Pencil,
  Plus,
  Search,
  Trash2,
} from 'lucide-react';
import { ENGINES, HISTORY_ARCHIVES } from '../data/initialData';
import { AgentIcon } from './AgentIcon';
import { OverviewList } from './OverviewList';
import type { OverviewItem } from '../lib/overview';
import type {
  AgentProfile,
  CodeFile,
  ContextSource,
  HealthzWorkflowState,
  InspectorTab,
  MemoryItem,
  SessionRecord,
} from '../types/studio';

interface RightInspectorProps {
  width: number;
  tab: InspectorTab;
  files: CodeFile[];
  activeTabId: string;
  onOpenFile: (path: string) => void;
  sources: ContextSource[];
  agents: AgentProfile[];
  sessions: SessionRecord[];
  onOpenSession: (id: string) => void;
  healthzState: HealthzWorkflowState;
  overview: OverviewItem[];
  onOpenOverview: (item: OverviewItem) => void;
  memories: MemoryItem[];
  autoMemory: boolean;
  onAddMemory: (title: string, body: string, scope: string) => void;
  onUpdateMemory: (id: string, title: string, body: string) => void;
  onDeleteMemory: (id: string) => void;
}

export function RightInspector({
  width,
  tab,
  files,
  activeTabId,
  onOpenFile,
  sources,
  agents,
  sessions,
  onOpenSession,
  healthzState,
  overview,
  onOpenOverview,
  memories,
  autoMemory,
  onAddMemory,
  onUpdateMemory,
  onDeleteMemory,
}: RightInspectorProps) {
  // Explorer state
  const [fileFilter, setFileFilter] = useState('');
  const [collapsedDirs, setCollapsedDirs] = useState<Record<string, boolean>>({});
  const [previewSourceId, setPreviewSourceId] = useState<string | null>(null);

  // History state
  const [historyScope, setHistoryScope] = useState<'worktree' | 'space' | 'all'>('space');
  const [historyQuery, setHistoryQuery] = useState('');

  // Memory state
  const [expandedMemId, setExpandedMemId] = useState<string | null>(memories[0]?.id || null);
  const [editingMemId, setEditingMemId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState('');
  const [editBody, setEditBody] = useState('');
  const [addingMem, setAddingMem] = useState(false);
  const [newMemTitle, setNewMemTitle] = useState('');
  const [newMemBody, setNewMemBody] = useState('');

  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];

  const changedCount = files.filter((f) => f.status !== 'clean').length;

  const groupedFiles = useMemo(() => {
    const q = fileFilter.trim().toLowerCase();
    const filtered = q
      ? files.filter(
          (f) => f.path.toLowerCase().includes(q) || f.name.toLowerCase().includes(q)
        )
      : files;

    const dirs: Record<string, CodeFile[]> = {};
    const root: CodeFile[] = [];
    for (const f of filtered) {
      if (!f.dir) root.push(f);
      else {
        if (!dirs[f.dir]) dirs[f.dir] = [];
        dirs[f.dir].push(f);
      }
    }
    return { dirs, root };
  }, [files, fileFilter]);

  const historyItems = useMemo(() => {
    const live = sessions.map((s) => ({
      id: s.id,
      openable: true,
      title: s.title,
      excerpt:
        s.id === 'healthz'
          ? healthzState.merged
            ? 'Rhea: Goal met and squash-merged into payments-api main.'
            : healthzState.approval === 'pending'
              ? 'Kai: Handler, route, and tests in place. Waiting for approval to run go test ./...'
              : 'Rhea: Coordinating /healthz goal across Kai and Iris.'
          : s.messages[s.messages.length - 1]?.text || 'Session started.',
      agentId: s.leadAgentId,
      msgs: s.id === 'healthz' ? 7 + (healthzState.testsDone ? 2 : 0) + (healthzState.merged ? 3 : 0) : s.messages.length,
      ago: s.createdAt,
      where: s.branch || 'Launch research',
      scope:
        s.id === 'healthz'
          ? ('worktree' as const)
          : s.spaceId === 'payments'
            ? ('space' as const)
            : ('all' as const),
    }));

    const archives = HISTORY_ARCHIVES.map((a) => ({
      ...a,
      openable: false,
    }));

    const combined = [...live, ...archives];
    const allowedScopes =
      historyScope === 'worktree'
        ? ['worktree']
        : historyScope === 'space'
          ? ['worktree', 'space']
          : ['worktree', 'space', 'all'];

    const q = historyQuery.trim().toLowerCase();
    return combined.filter(
      (item) =>
        allowedScopes.includes(item.scope) &&
        (!q ||
          item.title.toLowerCase().includes(q) ||
          item.excerpt.toLowerCase().includes(q) ||
          item.where.toLowerCase().includes(q))
    );
  }, [healthzState, historyQuery, historyScope, sessions]);

  // Goal computations
  const goalDone =
    healthzState.reviewDone &&
    (healthzState.noteState === 'skip' || healthzState.fixDone);
  const progressPct = healthzState.merged
    ? 100
    : goalDone
      ? 92
      : healthzState.reviewDone
        ? 80
        : healthzState.testsDone
          ? 70
          : healthzState.approval === 'pending'
            ? 45
            : healthzState.started
              ? 35
              : healthzState.proposal
                ? 15
                : 0;

  const kaiStatus =
    healthzState.approval === 'denied'
      ? { label: 'Paused', tone: 'text-[var(--err)]', spin: false }
      : !healthzState.started
        ? { label: 'Queued', tone: 'text-[var(--ink-muted)]', spin: false }
        : !healthzState.editsDone
          ? { label: 'Working', tone: 'text-[var(--accent)]', spin: true }
          : healthzState.approval === 'pending'
            ? { label: 'Needs you', tone: 'text-[var(--warn)]', spin: false }
            : healthzState.testsDone && (healthzState.noteState !== 'fix' || healthzState.fixDone)
              ? { label: 'Done', tone: 'text-[var(--ok)]', spin: false }
              : { label: 'Working', tone: 'text-[var(--accent)]', spin: true };

  const irisStatus =
    healthzState.approval === 'denied'
      ? { label: 'On hold', tone: 'text-[var(--ink-muted)]', spin: false }
      : !healthzState.testsDone
        ? { label: 'Queued', tone: 'text-[var(--ink-muted)]', spin: false }
        : healthzState.reviewDone
          ? { label: 'Done', tone: 'text-[var(--ok)]', spin: false }
          : { label: 'Reviewing', tone: 'text-[var(--accent)]', spin: true };

  const sectionTitles: Record<InspectorTab, string> = {
    now: 'Needs you & goals',
    explorer: 'Workspace Explorer',
    goal: 'Goal & Signals',
    memory: 'Space Memory',
    history: 'Agent Session History',
  };

  return (
    <aside
      aria-label="Workspace inspector"
      style={{ width }}
      className="flex h-full shrink-0 flex-col border-l border-[var(--border-subtle)] bg-[var(--surface)]"
    >
      <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-4 py-2.5">
        <span className="font-display text-xs font-semibold text-[var(--ink)]">
          {sectionTitles[tab]}
        </span>
        {tab === 'now' && overview.some((i) => i.status === 'needs') ? (
          <span className="text-[11px] font-medium text-[var(--warn)]">
            {overview.filter((i) => i.status === 'needs').length} need you
          </span>
        ) : null}
        {tab === 'goal' && healthzState.approval === 'pending' ? (
          <span className="text-[11px] font-medium text-[var(--warn)]">
            1 approval
          </span>
        ) : null}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-4">
        {tab === 'now' ? <OverviewList items={overview} agents={agents} onOpen={onOpenOverview} /> : null}

        {/* TAB 1: EXPLORER */}
        {tab === 'explorer' ? (
          <div className="space-y-4">
            <div className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <span className="font-display text-sm font-semibold text-[var(--ink)]">
                  payments-api
                </span>
                <span className="flex items-center gap-1 font-mono text-[11px] text-[var(--ink-muted)]">
                  <GitBranch className="h-3 w-3 text-[var(--accent)]" />
                  job/kai-healthz
                </span>
              </div>
              <div className="font-mono text-[11px] text-[var(--ink-muted)] tabular-nums">
                .factory/wt/kai-healthz · {changedCount} changed
              </div>
            </div>

            <div className="flex items-center gap-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2.5 py-1.5">
              <Search className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
              <input
                type="text"
                value={fileFilter}
                onChange={(e) => setFileFilter(e.target.value)}
                placeholder="Filter files…"
                className="w-full bg-transparent text-xs text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
              />
            </div>

            <div className="space-y-1">
              {Object.entries(groupedFiles.dirs).map(([dir, dirFiles]) => {
                const collapsed = !!collapsedDirs[dir];
                return (
                  <div key={dir}>
                    <button
                      type="button"
                      onClick={() =>
                        setCollapsedDirs((prev) => ({ ...prev, [dir]: !prev[dir] }))
                      }
                      className="flex w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-left text-xs text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
                    >
                      {collapsed ? (
                        <ChevronRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      ) : (
                        <ChevronDown className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      )}
                      <Folder className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      <span className="font-mono">{dir}/</span>
                    </button>
                    {!collapsed ? (
                      <div className="ml-4 space-y-0.5 border-l border-[var(--border-subtle)] pl-2">
                        {dirFiles.map((f) => {
                          const active = activeTabId === `file:${f.path}`;
                          return (
                            <button
                              key={f.path}
                              type="button"
                              onClick={() => onOpenFile(f.path)}
                              className={`flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-xs transition-colors ${
                                active
                                  ? 'bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                                  : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                              }`}
                            >
                              <FileCode2 className="h-3.5 w-3.5 shrink-0 opacity-70" />
                              <span className="min-w-0 flex-1 truncate font-mono">
                                {f.name}
                              </span>
                              {f.status !== 'clean' ? (
                                <span
                                  className={`font-mono text-[11px] font-semibold ${
                                    f.status === 'A'
                                      ? 'text-[var(--ok)]'
                                      : 'text-[var(--warn)]'
                                  }`}
                                >
                                  {f.status}
                                </span>
                              ) : null}
                            </button>
                          );
                        })}
                      </div>
                    ) : null}
                  </div>
                );
              })}

              {groupedFiles.root.map((f) => {
                const active = activeTabId === `file:${f.path}`;
                return (
                  <button
                    key={f.path}
                    type="button"
                    onClick={() => onOpenFile(f.path)}
                    className={`flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-xs transition-colors ${
                      active
                        ? 'bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                        : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                    }`}
                  >
                    <FileCode2 className="h-3.5 w-3.5 shrink-0 opacity-70" />
                    <span className="min-w-0 flex-1 truncate font-mono">{f.name}</span>
                  </button>
                );
              })}
            </div>

            {/* Other attached space sources */}
            <div className="space-y-2 border-t border-[var(--border-subtle)] pt-4">
              <div className="text-xs font-medium text-[var(--ink-muted)]">
                Other space sources
              </div>
              <div className="space-y-1.5">
                {sources
                  .filter((s) => s.name !== 'payments-api')
                  .map((so) => {
                    const open = previewSourceId === so.id;
                    return (
                      <div
                        key={so.id}
                        className="rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)]"
                      >
                        <button
                          type="button"
                          onClick={() =>
                            setPreviewSourceId(open ? null : so.id)
                          }
                          className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs"
                        >
                          <div className="min-w-0">
                            <div className="truncate font-medium text-[var(--ink)]">
                              {so.name}
                            </div>
                            <div className="truncate font-mono text-[10.5px] text-[var(--ink-muted)]">
                              {so.kind} · {so.location}
                            </div>
                          </div>
                          <ExternalLink className="h-3.5 w-3.5 shrink-0 text-[var(--ink-muted)]" />
                        </button>
                        {open && so.preview ? (
                          <div className="border-t border-[var(--border-subtle)] px-3 py-2 text-xs leading-5 text-[var(--ink-secondary)]">
                            {so.preview}
                          </div>
                        ) : null}
                      </div>
                    );
                  })}
              </div>
            </div>
          </div>
        ) : null}

        {/* TAB 2: GOAL & SIGNALS */}
        {tab === 'goal' ? (
          <div className="space-y-5">
            {!healthzState.proposal ? (
              <div className="rounded-xl border border-dashed border-[var(--border-strong)] p-4 text-xs leading-5 text-[var(--ink-muted)]">
                No active goal yet. Tell Rhea what you want built and she will create a tracked goal with verification checks here.
              </div>
            ) : (
              <>
                <div className="space-y-2">
                  <div className="font-display text-sm font-semibold text-[var(--ink)]">
                    Ship a /healthz endpoint with tests
                  </div>
                  <div className="flex items-center justify-between text-xs text-[var(--ink-muted)] tabular-nums">
                    <span>payments-api · 09:30</span>
                    <span className="font-mono">
                      {goalDone || healthzState.merged ? '34.2k' : '18.9k'} / 80k tokens
                    </span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-[var(--surface-subtle)]">
                    <div
                      className="h-full rounded-full bg-teal-600 transition-all duration-300 dark:bg-teal-400"
                      style={{ width: `${progressPct}%` }}
                    />
                  </div>
                </div>

                {/* Done when */}
                <div className="space-y-2">
                  <div className="text-xs font-medium text-[var(--ink-muted)]">
                    Done when
                  </div>
                  {[
                    {
                      text: 'go test ./... passes in payments-api',
                      done: healthzState.testsDone,
                    },
                    {
                      text: 'GET /healthz returns 200 (503 if DB down)',
                      done:
                        healthzState.testsDone &&
                        (healthzState.fixDone || healthzState.noteState === 'skip'),
                    },
                    {
                      text: 'Iris approves the diff',
                      done: healthzState.reviewDone,
                    },
                  ].map((c) => (
                    <div key={c.text} className="flex items-start gap-2 text-xs">
                      <span
                        className={`mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[10px] font-bold ${
                          c.done
                            ? 'bg-[var(--ok-soft)] text-[var(--ok)]'
                            : 'bg-[var(--surface-subtle)] text-[var(--ink-muted)]'
                        }`}
                      >
                        {c.done ? '✓' : '·'}
                      </span>
                      <span className="leading-4 text-[var(--ink-secondary)]">
                        {c.text}
                      </span>
                    </div>
                  ))}
                </div>

                {/* Jobs */}
                <div className="space-y-1 border-t border-[var(--border-subtle)] pt-4">
                  <div className="mb-2 text-xs font-medium text-[var(--ink-muted)]">
                    Jobs
                  </div>
                  {[
                    {
                      ag: agentById('kai'),
                      title: 'Implement and test',
                      wt: 'job/kai-healthz',
                      st: kaiStatus,
                    },
                    {
                      ag: agentById('iris'),
                      title: 'Review the diff',
                      wt: 'read only',
                      st: irisStatus,
                    },
                  ].map((job) => (
                    <div
                      key={job.title}
                      className="flex items-center gap-2.5 border-t border-[var(--border-subtle)] py-2.5 first:border-t-0"
                    >
                      <AgentIcon agent={job.ag} size="sm" />
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-xs font-medium text-[var(--ink)]">
                          {job.title}
                        </div>
                        <div className="truncate font-mono text-[11px] text-[var(--ink-muted)]">
                          {job.wt}
                        </div>
                      </div>
                      <span
                        className={`flex items-center gap-1 text-xs font-medium whitespace-nowrap ${job.st.tone}`}
                      >
                        {job.st.spin ? (
                          <Loader2 className="h-3 w-3 animate-spin" />
                        ) : null}
                        {job.st.label}
                      </span>
                    </div>
                  ))}
                </div>
              </>
            )}

            {/* Signals & time split */}
            <div className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
              <div className="text-xs font-medium text-[var(--ink-muted)]">
                Session signals
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                {[
                  { label: 'First token', value: '2.6 s', warn: false },
                  {
                    label: 'Waited on you',
                    value: `${healthzState.waitedSeconds} s`,
                    warn: true,
                  },
                  { label: 'Fan-out p95', value: '21 ms', warn: false },
                  {
                    label: 'Tokens',
                    value: goalDone || healthzState.merged ? '34.2k' : '18.9k',
                    warn: false,
                  },
                ].map((sig) => (
                  <div
                    key={sig.label}
                    className="rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-2.5"
                  >
                    <div className="text-[11px] text-[var(--ink-muted)]">
                      {sig.label}
                    </div>
                    <div
                      className={`mt-0.5 font-mono text-sm font-semibold tabular-nums ${
                        sig.warn ? 'text-[var(--warn)]' : 'text-[var(--ink)]'
                      }`}
                    >
                      {sig.value}
                    </div>
                  </div>
                ))}
              </div>

              <div className="space-y-1.5 pt-1">
                <div className="text-[11px] text-[var(--ink-muted)]">
                  Where this goal’s wall time went
                </div>
                <div className="flex h-2 gap-0.5 overflow-hidden rounded-full">
                  <div
                    className="bg-teal-600 dark:bg-teal-400"
                    style={{ width: goalDone || healthzState.merged ? '64%' : '50%' }}
                  />
                  <div
                    className="bg-amber-500"
                    style={{ width: goalDone || healthzState.merged ? '15%' : '35%' }}
                  />
                  <div
                    className="bg-slate-300 dark:bg-slate-600"
                    style={{ width: goalDone || healthzState.merged ? '21%' : '15%' }}
                  />
                </div>
                <div className="flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-[var(--ink-muted)] tabular-nums">
                  <span>
                    Thinking {goalDone || healthzState.merged ? '3m 06s' : '1m 22s'}
                  </span>
                  <span>Waiting {healthzState.waitedSeconds}s</span>
                  <span>Tools {goalDone || healthzState.merged ? '1m 04s' : '25s'}</span>
                </div>
              </div>

              <div className="space-y-1 border-t border-[var(--border-subtle)] pt-3">
                <div className="text-[11px] font-medium text-[var(--ink-muted)]">
                  Engines underneath
                </div>
                {agents.slice(0, 4).map((ag) => {
                  const eng = ENGINES[ag.engine];
                  return (
                    <div
                      key={ag.id}
                      className="flex items-center justify-between py-1 text-xs"
                    >
                      <span className="text-[var(--ink)]">
                        {ag.name}{' '}
                        <span className="text-[var(--ink-muted)]">
                          on {eng.name}
                        </span>
                      </span>
                      <span className="font-mono text-[11px] text-[var(--ink-secondary)] tabular-nums">
                        {ag.stats.firstToken}
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        ) : null}

        {/* TAB 3: MEMORY */}
        {tab === 'memory' ? (
          <div className="space-y-3.5">
            <div className="flex items-center justify-between">
              <div>
                <div className="font-display text-sm font-semibold text-[var(--ink)]">
                  Space memory
                </div>
                <div className="text-[11px] text-[var(--ink-muted)]">
                  {autoMemory ? 'Auto-memory enabled' : 'Auto-memory paused'}
                </div>
              </div>
              <button
                type="button"
                onClick={() => setAddingMem((v) => !v)}
                className="flex items-center gap-1 rounded-md border border-[var(--border-subtle)] px-2.5 py-1 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
              >
                <Plus className="h-3.5 w-3.5" />
                Add
              </button>
            </div>

            {addingMem ? (
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  if (!newMemTitle.trim() || !newMemBody.trim()) return;
                  onAddMemory(
                    newMemTitle.trim(),
                    newMemBody.trim(),
                    'Space · Payments platform'
                  );
                  setNewMemTitle('');
                  setNewMemBody('');
                  setAddingMem(false);
                }}
                className="space-y-2 rounded-xl border border-[var(--accent)] bg-[var(--surface-subtle)] p-3"
              >
                <input
                  type="text"
                  value={newMemTitle}
                  onChange={(e) => setNewMemTitle(e.target.value)}
                  placeholder="Rule or convention title…"
                  className="w-full rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                />
                <textarea
                  rows={3}
                  value={newMemBody}
                  onChange={(e) => setNewMemBody(e.target.value)}
                  placeholder="Details every agent in this space should remember…"
                  className="w-full resize-none rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                />
                <div className="flex justify-end gap-1.5">
                  <button
                    type="button"
                    onClick={() => setAddingMem(false)}
                    className="rounded-md px-2.5 py-1 text-xs text-[var(--ink-muted)] hover:text-[var(--ink)]"
                  >
                    Cancel
                  </button>
                  <button
                    type="submit"
                    className="rounded-md bg-teal-700 px-3 py-1 text-xs font-medium text-white hover:bg-teal-600 dark:bg-teal-500 dark:text-slate-950"
                  >
                    Save note
                  </button>
                </div>
              </form>
            ) : null}

            <div className="space-y-2">
              {memories.length === 0 ? (
                <div className="rounded-xl border border-dashed border-[var(--border-strong)] p-4 text-center text-xs text-[var(--ink-muted)]">
                  No memory notes saved yet. Add conventions your agents should always follow.
                </div>
              ) : (
                memories.map((mm) => {
                  const author = agentById(mm.authorId);
                  const isOpen = expandedMemId === mm.id;
                  const isEditing = editingMemId === mm.id;
                  return (
                    <div
                      key={mm.id}
                      className={`rounded-xl border transition-colors ${
                        isOpen
                          ? 'border-[var(--border-strong)] bg-[var(--surface-subtle)]'
                          : 'border-[var(--border-subtle)] bg-[var(--surface)]'
                      }`}
                    >
                      <button
                        type="button"
                        aria-expanded={isOpen}
                        onClick={() =>
                          setExpandedMemId(isOpen ? null : mm.id)
                        }
                        className="flex w-full items-start gap-2.5 p-3 text-left"
                      >
                        <AgentIcon agent={author} size="sm" className="mt-0.5" />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center justify-between gap-2">
                            <span className="truncate text-xs font-semibold text-[var(--ink)]">
                              {mm.title}
                            </span>
                            {mm.isNew ? (
                              <span className="text-[11px] font-medium text-[var(--ok)]">
                                New
                              </span>
                            ) : null}
                          </div>
                          <div className="mt-0.5 text-[11px] text-[var(--ink-muted)]">
                            {mm.scope} · {mm.when}
                          </div>
                        </div>
                      </button>

                      {isOpen ? (
                        <div className="space-y-2.5 border-t border-[var(--border-subtle)] px-3 py-3">
                          {isEditing ? (
                            <div className="space-y-2">
                              <input
                                type="text"
                                value={editTitle}
                                onChange={(e) => setEditTitle(e.target.value)}
                                className="w-full rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs font-medium text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                              />
                              <textarea
                                rows={3}
                                value={editBody}
                                onChange={(e) => setEditBody(e.target.value)}
                                className="w-full resize-none rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs leading-5 text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                              />
                              <div className="flex justify-end gap-1.5">
                                <button
                                  type="button"
                                  onClick={() => setEditingMemId(null)}
                                  className="rounded-md px-2.5 py-1 text-xs text-[var(--ink-muted)]"
                                >
                                  Cancel
                                </button>
                                <button
                                  type="button"
                                  onClick={() => {
                                    onUpdateMemory(
                                      mm.id,
                                      editTitle.trim() || mm.title,
                                      editBody.trim() || mm.body
                                    );
                                    setEditingMemId(null);
                                  }}
                                  className="flex items-center gap-1 rounded-md bg-teal-700 px-2.5 py-1 text-xs font-medium text-white dark:bg-teal-500 dark:text-slate-950"
                                >
                                  <Check className="h-3 w-3" />
                                  Save
                                </button>
                              </div>
                            </div>
                          ) : (
                            <>
                              <div className="font-mono text-[10.5px] text-[var(--ink-muted)]">
                                {mm.path}
                              </div>
                              <p className="text-xs leading-5 text-[var(--ink-secondary)]">
                                {mm.body}
                              </p>
                              <div className="flex items-center justify-between pt-1 text-[11px] text-[var(--ink-muted)]">
                                <span>
                                  By {author.name} · used {mm.uses}×
                                </span>
                                <div className="flex items-center gap-2">
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setEditingMemId(mm.id);
                                      setEditTitle(mm.title);
                                      setEditBody(mm.body);
                                    }}
                                    className="flex items-center gap-1 text-[var(--ink-secondary)] hover:text-[var(--ink)]"
                                  >
                                    <Pencil className="h-3 w-3" />
                                    Edit
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => onDeleteMemory(mm.id)}
                                    className="flex items-center gap-1 text-[var(--err)] hover:underline"
                                  >
                                    <Trash2 className="h-3 w-3" />
                                    Delete
                                  </button>
                                </div>
                              </div>
                            </>
                          )}
                        </div>
                      ) : null}
                    </div>
                  );
                })
              )}
            </div>
          </div>
        ) : null}

        {/* TAB 4: HISTORY */}
        {tab === 'history' ? (
          <div className="space-y-3.5">
            <div className="flex items-center justify-between">
              <span className="font-display text-sm font-semibold text-[var(--ink)]">
                Session history
              </span>
              <span className="text-[11px] text-[var(--ink-muted)]">
                Indexed just now
              </span>
            </div>

            {/* Scope segmented control */}
            <div
              role="radiogroup"
              aria-label="History scope"
              className="grid grid-cols-3 rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-0.5"
            >
              {(
                [
                  ['worktree', 'Worktree'],
                  ['space', 'Space'],
                  ['all', 'All'],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  role="radio"
                  aria-checked={historyScope === id}
                  onClick={() => setHistoryScope(id)}
                  className={`rounded-md py-1 text-xs font-medium transition-colors ${
                    historyScope === id
                      ? 'bg-[var(--surface)] text-[var(--ink)] shadow-xs'
                      : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2.5 py-1.5">
              <Search className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
              <input
                type="text"
                value={historyQuery}
                onChange={(e) => setHistoryQuery(e.target.value)}
                placeholder="Search past sessions…"
                className="w-full bg-transparent text-xs text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
              />
            </div>

            <div className="text-[11px] text-[var(--ink-muted)] tabular-nums">
              {historyItems.length} sessions
            </div>

            <div className="space-y-2">
              {historyItems.map((h) => {
                const ag = agentById(h.agentId);
                const eng = ENGINES[ag.engine];
                const isActive = h.openable && activeTabId === h.id;
                return (
                  <button
                    key={h.id}
                    type="button"
                    onClick={() => {
                      if (h.openable) onOpenSession(h.id);
                    }}
                    className={`w-full space-y-1.5 rounded-xl border p-3 text-left transition-colors ${
                      isActive
                        ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                        : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)] hover:border-[var(--border-strong)]'
                    }`}
                  >
                    <div className="text-xs font-semibold text-[var(--ink)]">
                      {h.title}
                    </div>
                    <p className="line-clamp-2 text-[11.5px] leading-4 text-[var(--ink-muted)]">
                      {h.excerpt}
                    </p>
                    <div className="flex items-center gap-1.5 pt-0.5 text-[11px] text-[var(--ink-muted)] tabular-nums">
                      <AgentIcon agent={ag} size="xs" />
                      <span>
                        {ag.name} · {eng.name} · {h.msgs} msgs
                      </span>
                      <span className="ml-auto font-mono text-[10.5px]">
                        {h.ago}
                      </span>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        ) : null}
      </div>
    </aside>
  );
}
