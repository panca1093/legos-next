import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import {
  AlertTriangle,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronRight,
  FileCode2,
  FolderGit2,
  GitBranch,
  GitMerge,
  Loader2,
  Paperclip,
  RotateCcw,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { ChatSettingsButton, chatSurfaceStyle } from './ChatSettings';
import type { ChatPrefs } from './ChatSettings';
import { ALL_SKILLS, ENGINES } from '../data/initialData';
import type {
  AgentProfile,
  ApprovalPolicy,
  ContextSource,
  EngineId,
  HealthzLogEntry,
  HealthzWorkflowState,
  SessionRecord,
  ToolStep,
} from '../types/studio';

interface ChatThreadProps {
  session: SessionRecord;
  /** Extra controls for the header, e.g. the Chat | Terminal toggle. */
  headerExtra?: ReactNode;
  prefs: ChatPrefs;
  onChangePrefs: (prefs: ChatPrefs) => void;
  agents: AgentProfile[];
  sources: ContextSource[];
  policy: ApprovalPolicy;
  onChangePolicy: (p: ApprovalPolicy) => void;
  onToggleSource: (id: string) => void;
  onOpenFile: (path: string) => void;
  draft: string;
  onDraftChange: (v: string) => void;
  // Healthz workflow props
  healthzState: HealthzWorkflowState;
  healthzLog: HealthzLogEntry[];
  typing: { agentId: string; verb: string } | null;
  onSendHealthz: (text?: string) => void;
  onStartProposal: () => void;
  onEditProposal: () => void;
  onApproveCommand: (always?: boolean) => void;
  onDenyCommand: () => void;
  onFixReviewNote: (text?: string) => void;
  onSkipReviewNote: () => void;
  onMerge: (mode: 'merge' | 'pr') => void;
  onToggleDiff: () => void;
  onAskCost: () => void;
  onAskNewAgent: () => void;
  onCreateAgentInline: (payload: {
    name: string;
    role: string;
    engine: EngineId;
    skills: string[];
  }) => void;
  onResetHealthz: () => void;
  // Custom & slow session handlers
  onSendCustomMessage: (sessionId: string, text: string) => void;
  onAcceptSlowGoal: (sessionId: string) => void;
}

const SLASH_COMMANDS = [
  { cmd: '/agent new tester', desc: 'Configure and add a new agent to this space' },
  { cmd: '/cost', desc: 'Show wall time, token usage, and wait latency' },
  { cmd: '/diff', desc: 'Toggle inline code diff for current goal' },
  { cmd: '/reset', desc: 'Replay this goal workflow from the initial prompt' },
];

const DIFF_PREVIEW = [
  { n: '1', sign: ' ', code: 'package handlers' },
  { n: '3', sign: '+', code: 'import ("context"; "net/http")' },
  { n: '6', sign: '+', 'code': 'func Health(db Pinger) http.HandlerFunc {' },
  { n: '7', sign: '+', code: '\treturn func(w http.ResponseWriter, r *http.Request) {' },
  { n: '8', sign: '+', code: '\t\tif err := db.PingContext(r.Context()); err != nil {' },
  { n: '9', sign: '+', code: '\t\t\thttp.Error(w, `{"status":"down"}`, http.StatusServiceUnavailable)' },
  { n: '10', sign: '+', code: '\t\t\treturn' },
  { n: '11', sign: '+', code: '\t\t}' },
  { n: '12', sign: '+', code: '\t\tw.Write([]byte(`{"status":"ok"}`))' },
  { n: '13', sign: '+', code: '\t}' },
  { n: '14', sign: '+', code: '}' },
];

function totalSeconds(steps: ToolStep[]): number {
  return steps.reduce((sum, st) => {
    const n = parseFloat(st.duration);
    return sum + (Number.isFinite(n) ? n : 0);
  }, 0);
}

function formatWorked(sec: number): string {
  if (sec < 60) return `Worked for ${Math.max(1, Math.round(sec))}s`;
  return `Worked for ${Math.floor(sec / 60)}m ${Math.round(sec % 60)}s`;
}

export function ToolStepList({
  steps,
  onOpenFile,
}: {
  steps: ToolStep[];
  onOpenFile: (path: string) => void;
}) {
  const anyRunning = steps.some((s) => s.running);
  // Finished work collapses to one line; live work stays open so you can watch it.
  const [groupOpen, setGroupOpen] = useState<boolean>(anyRunning);
  const wasRunning = useRef(anyRunning);
  useEffect(() => {
    if (wasRunning.current && !anyRunning) setGroupOpen(false);
    wasRunning.current = anyRunning;
  }, [anyRunning]);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const files = steps.filter((s) => s.kind === 'edit').length;

  return (
    <div className="space-y-1">
      <button
        type="button"
        onClick={() => setGroupOpen((v) => !v)}
        aria-expanded={groupOpen}
        className="inline-flex items-center gap-1.5 rounded-md py-0.5 text-[12.5px] text-[var(--ink-muted)] transition-colors hover:text-[var(--ink)]"
      >
        {anyRunning ? (
          <Loader2 className="h-3 w-3 animate-spin text-[var(--accent)]" />
        ) : null}
        <span className="tabular-nums">
          {anyRunning
            ? `Working · ${steps.length} ${steps.length === 1 ? 'step' : 'steps'}`
            : formatWorked(totalSeconds(steps))}
        </span>
        {!anyRunning && !groupOpen && files > 0 ? (
          <span className="font-mono text-[11px]">
            · {files} {files === 1 ? 'file' : 'files'}
          </span>
        ) : null}
        {groupOpen ? (
          <ChevronDown className="h-3 w-3" />
        ) : (
          <ChevronRight className="h-3 w-3" />
        )}
      </button>

      {groupOpen ? (
        <div className="space-y-0.5 border-l border-[var(--border-subtle)] pl-3">
          {steps.map((step) => {
            const isExpanded = step.output ? expanded[step.id] !== false : false;
            return (
              <div key={step.id}>
                <div className="flex min-h-6 items-center gap-2 text-[12.5px] text-[var(--ink-muted)]">
                  {step.running ? (
                    <Loader2 className="h-3 w-3 shrink-0 animate-spin text-[var(--accent)]" />
                  ) : (
                    <span className="w-14 shrink-0 capitalize">{step.kind}</span>
                  )}
                  {step.filePath ? (
                    <button
                      type="button"
                      onClick={() => onOpenFile(step.filePath!)}
                      className="min-w-0 flex-1 truncate text-left font-mono text-[12px] text-[var(--ink)] hover:text-[var(--accent)] hover:underline"
                    >
                      {step.title}
                    </button>
                  ) : (
                    <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-[var(--ink)]">
                      {step.title}
                    </span>
                  )}
                  {step.extra ? (
                    <span className="font-mono text-[11px] text-[var(--ok)] tabular-nums">
                      {step.extra}
                    </span>
                  ) : null}
                  <span className="font-mono text-[11px] tabular-nums">{step.duration}</span>
                  {step.output ? (
                    <button
                      type="button"
                      onClick={() => setExpanded((prev) => ({ ...prev, [step.id]: !isExpanded }))}
                      aria-label="Toggle command output"
                      className="hover:text-[var(--ink)]"
                    >
                      {isExpanded ? (
                        <ChevronDown className="h-3 w-3" />
                      ) : (
                        <ChevronRight className="h-3 w-3" />
                      )}
                    </button>
                  ) : null}
                </div>
                {step.output && isExpanded ? (
                  <pre className="my-1 overflow-x-auto rounded-md bg-[var(--surface-subtle)] px-3 py-2 font-mono text-[12px] leading-5 text-[var(--ink-secondary)]">
                    {step.output}
                  </pre>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

/** One-line event in the transcript: "Started …", "Kai joined …". */
export function EventRow({ children }: { children: ReactNode }) {
  return (
    <div className="animate-msg-rise flex items-center gap-2 py-0.5 text-[12.5px] text-[var(--ink-muted)]">
      <GitBranch className="h-3.5 w-3.5 shrink-0" />
      <span>{children}</span>
    </div>
  );
}

export function ChatThread({
  session,
  headerExtra,
  prefs,
  onChangePrefs,
  agents,
  sources,
  policy,
  onChangePolicy,
  onToggleSource,
  onOpenFile,
  draft,
  onDraftChange,
  healthzState,
  healthzLog,
  typing,
  onSendHealthz,
  onStartProposal,
  onEditProposal,
  onApproveCommand,
  onDenyCommand,
  onFixReviewNote,
  onSkipReviewNote,
  onMerge,
  onToggleDiff,
  onAskCost,
  onAskNewAgent,
  onCreateAgentInline,
  onResetHealthz,
  onSendCustomMessage,
  onAcceptSlowGoal,
}: ChatThreadProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  // Inline new-agent builder state
  const [newName, setNewName] = useState('Vale');
  const [newRole, setNewRole] = useState('Tester');
  const [newEngine, setNewEngine] = useState<EngineId>('antigravity');
  const [newSkills, setNewSkills] = useState<string[]>(['Write tests', 'Go']);

  // Composer popovers
  const [sourcesOpen, setSourcesOpen] = useState(false);
  const [policyOpen, setPolicyOpen] = useState(false);
  // Optional cross-repo read-only attachments explicitly toggled for this conversation
  const [extraAttached, setExtraAttached] = useState<Record<string, boolean>>({});
  const [sessionRepoEnabled, setSessionRepoEnabled] = useState(true);

  useEffect(() => {
    setExtraAttached({});
    setSessionRepoEnabled(true);
    setSourcesOpen(false);
  }, [session.id]);

  // Live countdown timer when command approval is pending
  const [countdownSec, setCountdownSec] = useState(240);
  useEffect(() => {
    if (healthzState.approval !== 'pending') {
      setCountdownSec(240);
      return;
    }
    const timer = window.setInterval(() => {
      setCountdownSec((prev) => (prev > 1 ? prev - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [healthzState.approval]);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [healthzLog.length, session.messages.length, typing, healthzState.diffOpen, session.id]);

  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];
  const isDirectChat = session.spaceId === 'direct';

  // Strictly scope attached context to THIS conversation's repo/worktree + space docs/links
  const spaceDocSources = isDirectChat
    ? []
    : session.spaceId === 'payments'
      ? sources.filter((s) => s.kind !== 'repo')
      : session.spaceId === 'launch'
        ? [
            {
              id: 'src-launch-pricing',
              kind: 'doc' as const,
              name: 'pricing-benchmark-2026.md',
              location: 'docs/pricing-benchmark-2026.md',
              enabled: true,
              preview: 'Enterprise competitor pricing notes.',
            },
          ]
        : [];

  const otherRepoSources = sources.filter(
    (s) => s.kind === 'repo' && s.name !== session.repoName
  );

  const enabledSourcesCount =
    (session.repoName && sessionRepoEnabled ? 1 : 0) +
    spaceDocSources.filter((s) => s.enabled).length +
    otherRepoSources.filter((s) => !!extraAttached[s.id]).length;

  const isHealthz = session.kind === 'healthz';
  const goalDone =
    healthzState.reviewDone &&
    (healthzState.noteState === 'skip' || healthzState.fixDone);

  const goalStatusText = healthzState.merged
    ? 'Goal met · merged'
    : goalDone
      ? 'Ready to merge'
      : healthzState.approval === 'pending'
        ? 'Waiting on your approval'
        : healthzState.approval === 'denied'
          ? 'Paused by you'
          : healthzState.started
            ? 'Goal in progress'
            : healthzState.proposal
              ? 'Goal proposed'
              : 'No active goal';

  const participants = isHealthz
    ? (healthzState.started ? ['rhea', 'kai', 'iris'] : ['rhea']).map(agentById)
    : [agentById(session.leadAgentId)];

  // Autocomplete detection for @ and /
  const showMentionMenu = /(^|\s)@[a-zA-Z]*$/.test(draft);
  const showSlashMenu = draft.startsWith('/') && !draft.includes(' ');

  const insertMention = (name: string) => {
    const replaced = draft.replace(/@[a-zA-Z]*$/, `@${name} `);
    onDraftChange(replaced);
    textareaRef.current?.focus();
  };

  const runSlash = (cmd: string) => {
    onDraftChange('');
    if (cmd === '/reset') {
      onResetHealthz();
    } else if (cmd === '/diff') {
      onToggleDiff();
    } else if (cmd === '/cost') {
      onAskCost();
    } else if (cmd.startsWith('/agent')) {
      onAskNewAgent();
    }
  };

  const handleSubmit = () => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (trimmed === '/reset' && isHealthz) {
      onDraftChange('');
      onResetHealthz();
      return;
    }
    if (trimmed === '/diff' && isHealthz) {
      onDraftChange('');
      onToggleDiff();
      return;
    }
    if (isHealthz) {
      onSendHealthz(trimmed);
    } else {
      onSendCustomMessage(session.id, trimmed);
      onDraftChange('');
    }
  };

  // Context-aware quick replies for healthz
  const suggestions: { label: string; onClick: () => void }[] = [];
  if (isHealthz) {
    if (!healthzState.proposal && !typing) {
      suggestions.push(
        {
          label: 'Add a /healthz endpoint to payments-api, with tests',
          onClick: () =>
            onSendHealthz('Add a /healthz endpoint to payments-api, with tests'),
        },
        { label: '/agent new tester', onClick: onAskNewAgent }
      );
    } else if (healthzState.proposal && !healthzState.started) {
      suggestions.push(
        { label: 'Start goal', onClick: onStartProposal },
        { label: 'Add edge-case tests to the plan', onClick: onEditProposal }
      );
    } else if (healthzState.approval === 'pending') {
      suggestions.push(
        { label: 'Yes, run the tests', onClick: () => onApproveCommand(false) },
        {
          label: 'Why do you need go test ./...?',
          onClick: () => onSendHealthz('Why do you need to run the full test suite?'),
        }
      );
    } else if (healthzState.approval === 'denied') {
      suggestions.push({
        label: 'Run only the handler tests instead',
        onClick: () => onSendHealthz('Run only the handler tests instead'),
      });
    } else if (healthzState.reviewDone && healthzState.noteState === 'open') {
      suggestions.push(
        {
          label: '@Kai fix Iris’s 503 note',
          onClick: () => onFixReviewNote('@Kai please handle Iris’s note'),
        },
        { label: 'Accept as is', onClick: onSkipReviewNote }
      );
    } else if (goalDone && !healthzState.merged) {
      suggestions.push(
        { label: 'Merge into main', onClick: () => onMerge('merge') },
        { label: 'See the diff', onClick: onToggleDiff }
      );
    } else if (healthzState.merged && !healthzState.costShown) {
      suggestions.push(
        { label: 'What did this cost?', onClick: onAskCost },
        { label: '/agent new tester', onClick: onAskNewAgent }
      );
    } else if (healthzState.merged) {
      suggestions.push(
        { label: '/agent new tester', onClick: onAskNewAgent },
        { label: 'Replay walkthrough from start', onClick: onResetHealthz }
      );
    }
  } else if (session.kind === 'slow') {
    suggestions.push({
      label: 'Check which SQL query holds ledger_entries lock',
      onClick: () =>
        onSendCustomMessage(
          session.id,
          'Check which SQL query holds the ledger_entries lock.'
        ),
    });
  }

  const policyLabel: Record<ApprovalPolicy, string> = {
    ask: 'Ask before commands',
    'allow-tests': 'Auto-allow tests',
    'read-only': 'Read-only mode',
  };

  const renderAgentHeader = (agentId: string, time?: string) => {
    const ag = agentById(agentId);
    return (
      <div className="flex items-baseline gap-2 text-[10.5px] text-[var(--ink-muted)]">
        <span className="text-[12.5px] font-semibold text-[var(--ink)]">{ag.name}</span>
        <span className="truncate">{ag.role}</span>
        {time ? <span className="ml-auto font-mono tabular-nums">{time}</span> : null}
      </div>
    );
  };

  const renderHealthzEntry = (entry: HealthzLogEntry) => {
    if (entry.kind === 'user') {
      return (
        <div key={entry.id} className="animate-msg-rise flex justify-end">
          <div className="max-w-[78%] rounded-2xl border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-4 py-2 text-[14px] leading-6 text-[var(--ink)]">
            {entry.text}
          </div>
        </div>
      );
    }

    if (entry.kind === 'started' || entry.kind === 'agentJoined') {
      const text =
        entry.kind === 'started'
          ? 'Goal started · 2 jobs · isolated worktree created in payments-api'
          : entry.text || 'New agent joined Payments platform';
      return <EventRow key={entry.id}>{text}</EventRow>;
    }

    const agentId =
      entry.agentId ||
      (entry.kind === 'kaiWork' ||
      entry.kind === 'approval' ||
      entry.kind === 'kaiStopped' ||
      entry.kind === 'kaiTest' ||
      entry.kind === 'kaiFix'
        ? 'kai'
        : entry.kind === 'irisReview'
          ? 'iris'
          : 'rhea');
    const ag = agentById(agentId);

    const checks = [
      {
        text: 'go test ./... passes in payments-api',
        done: healthzState.testsDone,
      },
      {
        text: 'GET /healthz returns 200 (503 if DB is down)',
        done: healthzState.testsDone && (healthzState.fixDone || healthzState.noteState === 'skip'),
      },
      {
        text: 'Iris approves the diff',
        done: healthzState.reviewDone,
      },
    ];

    return (
      <div
        key={entry.id}
        className="animate-msg-rise flex items-start gap-3"
      >
        <AgentIcon agent={ag} size="md" className="mt-0.5" />
        <div className="min-w-0 flex-1 space-y-2">
          {entry.kind !== 'sources' && entry.kind !== 'approval' && entry.kind !== 'merged'
            ? renderAgentHeader(agentId, entry.time)
            : null}

          {entry.kind === 'welcome' ? (
            <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
              Morning, Panca. This space has access to the four context sources below. Tell me what you want shipped — I will structure it into a goal with verification checks, assign the right coworkers, and only interrupt you when a decision or command approval matters.
            </p>
          ) : null}

          {entry.kind === 'sources' ? (
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 border-y border-[var(--border-subtle)] py-2 text-xs text-[var(--ink-muted)]">
              <span className="font-medium text-[var(--ink)]">Space context</span>
              {sources.map((so) => (
                <span key={so.id} className="flex items-center gap-1.5">
                  <span className="font-mono text-[11px] text-[var(--accent)]">
                    {so.kind}
                  </span>
                  <span className="text-[var(--ink-secondary)]">{so.name}</span>
                </span>
              ))}
            </div>
          ) : null}

          {entry.kind === 'proposal' ? (
            <>
              <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                Here is the plan. Kai implements and tests inside an isolated worktree in{' '}
                <span className="font-mono text-[13px] text-[var(--ink)]">payments-api</span>; Iris reviews the diff read-only. Nothing touches{' '}
                <span className="font-mono text-[13px] text-[var(--ink)]">web-checkout</span>.
              </p>
              <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface)] p-4 space-y-3.5">
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-[var(--ink-muted)]">
                  <span className="font-medium text-[var(--accent)]">Proposed goal</span>
                  <span className="tabular-nums">
                    payments-api · limit 30 min · 80k tokens
                  </span>
                </div>
                <div className="font-display text-base font-semibold text-[var(--ink)]">
                  Ship a /healthz endpoint with tests
                </div>

                <div className="space-y-1.5">
                  <div className="text-xs font-medium text-[var(--ink-muted)]">
                    Done when
                  </div>
                  {checks.map((c) => (
                    <div key={c.text} className="flex items-center gap-2.5 text-[13px]">
                      <span
                        className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[10px] font-bold ${
                          c.done
                            ? 'bg-[var(--ok-soft)] text-[var(--ok)]'
                            : 'bg-[var(--surface-subtle)] text-[var(--ink-muted)]'
                        }`}
                      >
                        {c.done ? '✓' : '·'}
                      </span>
                      <span className="text-[var(--ink-secondary)]">{c.text}</span>
                    </div>
                  ))}
                </div>

                <div className="space-y-1.5 border-t border-[var(--border-subtle)] pt-3">
                  <div className="text-xs font-medium text-[var(--ink-muted)]">Jobs</div>
                  <div className="divide-y divide-[var(--border-subtle)] text-[13px]">
                    <div className="flex items-center justify-between py-1.5">
                      <div className="flex items-center gap-2">
                        <span className="font-semibold text-[var(--ink)]">Kai</span>
                        <span className="text-[var(--ink-secondary)]">Implement and test</span>
                      </div>
                      <span className="font-mono text-xs text-[var(--ink-muted)]">
                        payments-api · worktree
                      </span>
                    </div>
                    <div className="flex items-center justify-between py-1.5">
                      <div className="flex items-center gap-2">
                        <span className="font-semibold text-[var(--ink)]">Iris</span>
                        <span className="text-[var(--ink-secondary)]">Review the diff</span>
                      </div>
                      <span className="font-mono text-xs text-[var(--ink-muted)]">
                        read only
                      </span>
                    </div>
                  </div>
                </div>

                {!healthzState.started ? (
                  <div className="flex flex-wrap items-center gap-2.5 pt-1">
                    <button
                      type="button"
                      onClick={onStartProposal}
                      className="rounded-lg bg-teal-700 px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-teal-600 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                    >
                      Start goal
                    </button>
                    <button
                      type="button"
                      onClick={onEditProposal}
                      className="rounded-lg border border-[var(--border-subtle)] px-3.5 py-2 text-xs font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                    >
                      Change the plan
                    </button>
                    <span className="text-xs text-[var(--ink-muted)]">
                      or reply “go”
                    </span>
                  </div>
                ) : (
                  <div className="text-xs text-[var(--ink-muted)]">
                    Started by Panca · 09:30
                  </div>
                )}
              </div>
            </>
          ) : null}

          {entry.kind === 'kaiWork' ? (
            <>
              <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                {healthzState.editsDone
                  ? 'Handler, route registration, and unit test are in place. Ready to run the test suite next.'
                  : 'On it. Reading the router and adding the /healthz handler outside auth middleware.'}
              </p>
              <ToolStepList
                onOpenFile={onOpenFile}
                steps={[
                  {
                    id: 'kw-mem',
                    kind: 'memory',
                    title: 'space note: health checks live outside auth',
                    duration: '0.1s',
                  },
                  {
                    id: 'kw-h',
                    kind: 'edit',
                    title: 'payments-api/handlers/health.go',
                    filePath: 'handlers/health.go',
                    duration: healthzState.editsDone ? '1.1s' : '…',
                    extra: healthzState.editsDone ? '+22' : undefined,
                    running: !healthzState.editsDone,
                  },
                  {
                    id: 'kw-r',
                    kind: 'edit',
                    title: 'payments-api/routes/api.go',
                    filePath: 'routes/api.go',
                    duration: healthzState.editsDone ? '0.4s' : '…',
                    extra: healthzState.editsDone ? '+1' : undefined,
                    running: !healthzState.editsDone,
                  },
                  {
                    id: 'kw-t',
                    kind: 'edit',
                    title: 'payments-api/handlers/health_test.go',
                    filePath: 'handlers/health_test.go',
                    duration: healthzState.editsDone ? '0.9s' : '…',
                    extra: healthzState.editsDone ? '+18' : undefined,
                    running: !healthzState.editsDone,
                  },
                ]}
              />
            </>
          ) : null}

          {entry.kind === 'approval' ? (
            healthzState.approval === 'pending' ? (
              <div
                id="pending-approval"
                className="rounded-xl border border-[var(--warn-border)] bg-[var(--warn-soft)] p-4 space-y-3"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <AlertTriangle className="h-4 w-4 text-[var(--warn)]" />
                    <span className="font-display text-sm font-semibold text-[var(--ink)]">
                      Allow Kai to run a command?
                    </span>
                  </div>
                  <span className="font-mono text-xs text-[var(--warn)] tabular-nums">
                    Auto-reject in {Math.floor(countdownSec / 60)}:
                    {String(countdownSec % 60).padStart(2, '0')}
                  </span>
                </div>

                <div className="flex items-center gap-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2.5 font-mono text-[13px] text-[var(--ink)]">
                  <Terminal className="h-3.5 w-3.5 shrink-0 text-[var(--ink-muted)]" />
                  <span className="flex-1 overflow-x-auto whitespace-nowrap">
                    $ go test ./...
                  </span>
                  <span className="text-xs text-[var(--ink-muted)]">
                    job/kai-healthz
                  </span>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => onApproveCommand(false)}
                    className="rounded-lg bg-teal-700 px-3.5 py-2 text-xs font-medium text-white transition-colors hover:bg-teal-600 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                  >
                    Allow once
                  </button>
                  <button
                    type="button"
                    onClick={() => onApproveCommand(true)}
                    className="rounded-lg border border-[var(--border-strong)] bg-[var(--surface)] px-3.5 py-2 text-xs font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)]"
                  >
                    Always allow tests for Kai
                  </button>
                  <button
                    type="button"
                    onClick={onDenyCommand}
                    className="rounded-lg px-3 py-2 text-xs font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface)] hover:text-[var(--err)]"
                  >
                    Reject
                  </button>
                </div>
              </div>
            ) : (
              <div
                className={`text-xs font-medium ${
                  healthzState.approval === 'denied'
                    ? 'text-[var(--err)]'
                    : 'text-[var(--ok)]'
                }`}
              >
                {healthzState.approval === 'denied'
                  ? 'Rejected by Panca · command did not run'
                  : healthzState.approval === 'always-approved'
                    ? `Allowed (auto-allow tests enabled for Kai) · waited ${healthzState.waitedSeconds} s`
                    : `Allowed once by Panca · waited ${healthzState.waitedSeconds} s`}
              </div>
            )
          ) : null}

          {entry.kind === 'kaiStopped' ? (
            <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
              Stopped before executing any command. Would you like me to run only{' '}
              <span className="font-mono text-[13px] text-[var(--ink)]">
                go test ./handlers/...
              </span>{' '}
              or leave test verification to you?
            </p>
          ) : null}

          {entry.kind === 'kaiStopped' && healthzState.approval === 'denied' && !healthzState.testsDone ? (
            <div className="flex flex-wrap gap-2" aria-label="Suggested replies">
              <button
                type="button"
                onClick={() => onSendHealthz('Run only the handler tests instead')}
                className="rounded-lg border border-[var(--accent)]/40 bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-medium text-[var(--accent)] transition-colors hover:bg-[var(--surface-hover)]"
              >
                Run only handler tests
                <span className="ml-1.5 font-normal opacity-70">Recommended</span>
              </button>
              <button
                type="button"
                onClick={() => onSendHealthz("I'll run the tests myself")}
                className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 text-xs font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
              >
                I'll test it myself
              </button>
            </div>
          ) : null}

          {entry.kind === 'kaiTest' ? (
            <>
              {healthzState.testsDone ? (
                <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                  All tests pass. Handing over to Iris for diff review.
                </p>
              ) : null}
              <ToolStepList
                onOpenFile={onOpenFile}
                steps={[
                  {
                    id: 'kt-1',
                    kind: 'execute',
                    title: 'go test ./...',
                    duration: healthzState.testsDone ? '3.2s' : '…',
                    running: !healthzState.testsDone,
                    output: healthzState.testsDone
                      ? 'ok   payments-api/handlers        0.41s\nok   payments-api/internal/ledger 2.18s'
                      : undefined,
                  },
                ]}
              />
            </>
          ) : null}

          {entry.kind === 'irisReview' ? (
            <>
              <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                {healthzState.reviewDone
                  ? 'Clean implementation and properly registered before auth middleware. One note before merging:'
                  : 'Inspecting Kai’s diff in payments-api.'}
              </p>
              <ToolStepList
                onOpenFile={onOpenFile}
                steps={[
                  {
                    id: 'ir-1',
                    kind: 'read',
                    title: 'git diff main...job/kai-healthz',
                    duration: healthzState.reviewDone ? '0.8s' : '…',
                    running: !healthzState.reviewDone,
                  },
                ]}
              />
              {healthzState.reviewDone ? (
                <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface)] p-4 space-y-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                    <span className="font-medium text-[var(--ok)]">
                      Approve with 1 note
                    </span>
                    <button
                      type="button"
                      onClick={() => onOpenFile('handlers/health.go')}
                      className="flex items-center gap-1 font-mono text-[var(--accent)] hover:underline"
                    >
                      <FileCode2 className="h-3.5 w-3.5" />
                      handlers/health.go:9
                    </button>
                  </div>
                  <p className="text-[13.5px] leading-5 text-[var(--ink-secondary)]">
                    Return 503 when the database ping fails so the load balancer drains a broken node instead of routing traffic to it.
                  </p>
                  {healthzState.noteState === 'open' ? (
                    <div className="flex flex-wrap items-center gap-2 pt-1">
                      <button
                        type="button"
                        onClick={() => onFixReviewNote()}
                        className="rounded-lg bg-teal-700 px-3.5 py-1.5 text-xs font-medium text-white transition-colors hover:bg-teal-600 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                      >
                        Ask Kai to fix it
                      </button>
                      <button
                        type="button"
                        onClick={onSkipReviewNote}
                        className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                      >
                        Accept as is
                      </button>
                    </div>
                  ) : (
                    <div className="text-xs text-[var(--ink-muted)]">
                      {healthzState.noteState === 'fix'
                        ? 'Resolved by Kai'
                        : 'Accepted as is by Panca'}
                    </div>
                  )}
                </div>
              ) : null}
            </>
          ) : null}

          {entry.kind === 'kaiFix' ? (
            <>
              {healthzState.fixDone ? (
                <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                  Updated. <span className="font-mono text-[13px] text-[var(--ink)]">/healthz</span> now calls{' '}
                  <span className="font-mono text-[13px] text-[var(--ink)]">db.PingContext</span> and responds with 503 when unavailable. Added a unit test covering DB timeouts.
                </p>
              ) : null}
              <ToolStepList
                onOpenFile={onOpenFile}
                steps={[
                  {
                    id: 'kf-1',
                    kind: 'edit',
                    title: 'payments-api/handlers/health.go',
                    filePath: 'handlers/health.go',
                    duration: healthzState.fixDone ? '0.7s' : '…',
                    extra: healthzState.fixDone ? '+14 −3' : undefined,
                    running: !healthzState.fixDone,
                  },
                  {
                    id: 'kf-2',
                    kind: 'execute',
                    title: 'go test ./handlers/...',
                    duration: healthzState.fixDone ? '1.1s' : '…',
                    running: !healthzState.fixDone,
                    output: healthzState.fixDone
                      ? 'PASS  TestHealthOK (0.00s)\nPASS  TestHealthDBDown (0.00s)'
                      : undefined,
                  },
                ]}
              />
            </>
          ) : null}

          {entry.kind === 'goalMet' ? (
            <>
              <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                Every check holds. Ready for your call:
              </p>
              <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface)] p-4 space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                  <span className="font-medium text-[var(--ok)]">
                    All checks pass
                  </span>
                  <span className="font-mono text-[var(--ink-muted)] tabular-nums">
                    3 jobs · 4 min 51 s · 34.2k tokens
                  </span>
                </div>

                <div className="divide-y divide-[var(--border-subtle)] text-[13px]">
                  {[
                    {
                      text: 'go test ./... passes in payments-api',
                      evidence: 'Kai · 3.2 s',
                    },
                    {
                      text: 'GET /healthz returns 200, 503 when DB is down',
                      evidence: 'HTTP probe verified',
                    },
                    {
                      text: 'Iris approves the diff',
                      evidence:
                        healthzState.noteState === 'fix'
                          ? 'Review note fixed'
                          : 'Note accepted',
                    },
                  ].map((item) => (
                    <div
                      key={item.text}
                      className="flex items-center justify-between gap-3 py-2"
                    >
                      <div className="flex items-center gap-2">
                        <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ok)]" />
                        <span className="text-[var(--ink)]">{item.text}</span>
                      </div>
                      <span className="text-xs text-[var(--ink-muted)] whitespace-nowrap">
                        {item.evidence}
                      </span>
                    </div>
                  ))}
                </div>

                {!healthzState.merged ? (
                  <div className="flex flex-wrap items-center gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => onMerge('merge')}
                      className="flex items-center gap-1.5 rounded-lg bg-teal-700 px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-teal-600 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                    >
                      <GitMerge className="h-3.5 w-3.5" />
                      Merge into payments-api main
                    </button>
                    <button
                      type="button"
                      onClick={() => onMerge('pr')}
                      className="rounded-lg border border-[var(--border-subtle)] px-3.5 py-2 text-xs font-medium text-[var(--ink)] hover:bg-[var(--surface-hover)]"
                    >
                      Open pull request
                    </button>
                    <button
                      type="button"
                      onClick={onToggleDiff}
                      className="rounded-lg px-3 py-2 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                    >
                      {healthzState.diffOpen ? 'Hide diff' : 'Preview diff'}
                    </button>
                  </div>
                ) : null}

                {healthzState.diffOpen ? (
                  <div className="overflow-x-auto rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] py-2 font-mono text-xs leading-5">
                    {DIFF_PREVIEW.map((row) => (
                      <div
                        key={row.n}
                        className={`flex px-2 ${
                          row.sign === '+' ? 'bg-[var(--ok-soft)]' : ''
                        }`}
                      >
                        <span className="tabular-nums w-7 shrink-0 pr-2 text-right text-[var(--ink-muted)]">
                          {row.n}
                        </span>
                        <span className="w-4 shrink-0 text-[var(--ok)]">
                          {row.sign}
                        </span>
                        <span className="whitespace-pre text-[var(--ink)]">
                          {row.code}
                        </span>
                      </div>
                    ))}
                  </div>
                ) : null}
              </div>
            </>
          ) : null}

          {entry.kind === 'merged' ? (
            <div className="rounded-xl bg-teal-800 p-4 text-white dark:bg-teal-950/90 dark:border dark:border-teal-700/60">
              <div className="font-display text-sm font-semibold">
                {healthzState.mergeMode === 'pr'
                  ? 'Pull request #184 opened on payments-api'
                  : 'Goal met · squash-merged into payments-api main'}
              </div>
              <p className="mt-1 text-xs leading-5 text-teal-100">
                Worktree cleaned up. Iris saved a new note to Payments platform memory: “Return 503 when a dependency fails”.
              </p>
            </div>
          ) : null}

          {entry.kind === 'cost' ? (
            <>
              <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                Here is the wall-time and token breakdown for this goal:
              </p>
              <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface)] p-4 space-y-4">
                <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                  {[
                    { k: 'Wall time', v: '4m 51s' },
                    { k: 'Waited on you', v: `${healthzState.waitedSeconds}s` },
                    { k: 'Tokens', v: '34.2k' },
                    { k: 'Jobs', v: '3' },
                  ].map((item) => (
                    <div
                      key={item.k}
                      className="border-r border-[var(--border-subtle)] pr-3 last:border-r-0"
                    >
                      <div className="text-[11px] text-[var(--ink-muted)]">{item.k}</div>
                      <div className="font-mono text-lg font-semibold text-[var(--ink)] tabular-nums">
                        {item.v}
                      </div>
                    </div>
                  ))}
                </div>

                <div className="space-y-2 border-t border-[var(--border-subtle)] pt-3">
                  <div className="text-xs text-[var(--ink-muted)]">
                    Time to first token · p95 this week (bar) vs this goal (value)
                  </div>
                  {[
                    { id: 'rhea', p95: 3.4, v: '1.9 s' },
                    { id: 'kai', p95: 5.1, v: '2.6 s' },
                    { id: 'iris', p95: 2.2, v: '1.4 s' },
                  ].map((row) => {
                    const a = agentById(row.id);
                    return (
                      <div
                        key={row.id}
                        className="grid grid-cols-[88px_1fr_48px] items-center gap-3 text-xs"
                      >
                        <span className="font-medium text-[var(--ink)]">{a.name}</span>
                        <div className="h-2 overflow-hidden rounded-full bg-[var(--surface-subtle)]">
                          <div
                            className="h-full rounded-full bg-teal-600 dark:bg-teal-400"
                            style={{ width: `${(row.p95 / 6) * 100}%` }}
                          />
                        </div>
                        <span className="font-mono text-right text-[var(--ink-secondary)] tabular-nums">
                          {row.v}
                        </span>
                      </div>
                    );
                  })}
                </div>
              </div>
            </>
          ) : null}

          {entry.kind === 'agentForm' ? (
            <>
              <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                Configure your new coworker below. You can swap its underlying engine anytime without losing its skills or space memory.
              </p>
              <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface)] p-4 space-y-4">
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="space-y-1">
                    <span className="text-xs text-[var(--ink-muted)]">Name</span>
                    <input
                      type="text"
                      value={newName}
                      disabled={!!healthzState.agentCreatedId}
                      onChange={(e) => setNewName(e.target.value)}
                      className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none disabled:opacity-60"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-xs text-[var(--ink-muted)]">Role</span>
                    <input
                      type="text"
                      value={newRole}
                      disabled={!!healthzState.agentCreatedId}
                      onChange={(e) => setNewRole(e.target.value)}
                      className="w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-sm text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none disabled:opacity-60"
                    />
                  </label>
                </div>

                <div className="space-y-1.5">
                  <div className="text-xs text-[var(--ink-muted)]">
                    Engine · {ENGINES[newEngine].statusNote}
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {(Object.keys(ENGINES) as EngineId[]).map((eid) => {
                      const active = newEngine === eid;
                      return (
                        <button
                          key={eid}
                          type="button"
                          disabled={!!healthzState.agentCreatedId}
                          onClick={() => setNewEngine(eid)}
                          className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors whitespace-nowrap ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          {ENGINES[eid].name}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="space-y-1.5">
                  <div className="text-xs text-[var(--ink-muted)]">Skills</div>
                  <div className="flex flex-wrap gap-1.5">
                    {ALL_SKILLS.slice(0, 6).map((sk) => {
                      const active = newSkills.includes(sk);
                      return (
                        <button
                          key={sk}
                          type="button"
                          disabled={!!healthzState.agentCreatedId}
                          onClick={() =>
                            setNewSkills((prev) =>
                              prev.includes(sk)
                                ? prev.filter((item) => item !== sk)
                                : [...prev, sk]
                            )
                          }
                          className={`rounded-lg border px-2.5 py-1 text-xs transition-colors whitespace-nowrap ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          {sk}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="flex items-center justify-between border-t border-[var(--border-subtle)] pt-3">
                  <span className="text-xs text-[var(--ink-muted)]">
                    Asks before commands · remembers per space
                  </span>
                  <button
                    type="button"
                    disabled={!!healthzState.agentCreatedId || !newName.trim()}
                    onClick={() =>
                      onCreateAgentInline({
                        name: newName.trim(),
                        role: newRole.trim() || 'Specialist',
                        engine: newEngine,
                        skills: newSkills.length ? newSkills : ['Go'],
                      })
                    }
                    className="rounded-lg bg-teal-700 px-4 py-2 text-xs font-medium text-white transition-colors hover:bg-teal-600 disabled:opacity-50 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                  >
                    {healthzState.agentCreatedId
                      ? 'Created ✓'
                      : `Create ${newName.trim() || 'agent'}`}
                  </button>
                </div>
              </div>
            </>
          ) : null}

          {entry.kind === 'ack' ? (
            <p className="text-[14.5px] leading-6 text-[var(--ink-secondary)]">
              {entry.text ||
                'Noted. I added that context to this space’s shared memory so every agent sees it on their next turn.'}
            </p>
          ) : null}
        </div>
      </div>
    );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-[var(--surface)]">
      {/* Thread header */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-6 py-3">
        <div className="flex min-w-0 items-center gap-3">
          <h2 className="font-display truncate text-[15px] font-semibold text-[var(--ink)]">
            {isHealthz && !healthzState.proposal ? 'New chat' : session.title}
          </h2>
          <span className="text-[var(--border-strong)]" aria-hidden="true">
            /
          </span>
          <span
            className={`text-xs font-medium whitespace-nowrap ${
              isHealthz
                ? healthzState.merged
                  ? 'text-[var(--ok)]'
                  : healthzState.approval === 'pending'
                    ? 'text-[var(--warn)]'
                    : 'text-[var(--accent)]'
                : session.goalActive
                  ? 'text-[var(--accent)]'
                  : 'text-[var(--ink-muted)]'
            }`}
          >
            {isHealthz
              ? goalStatusText
              : session.goalActive
                ? `Goal · ${session.goalTitle}`
                : session.goalTitle
                  ? `Goal finished · ${session.goalTitle}`
                  : 'Exploration · no goal'}
          </span>
        </div>

        <div className="flex items-center gap-2">
          {isHealthz ? (
            <button
              type="button"
              onClick={onResetHealthz}
              title="Replay goal workflow from scratch"
              aria-label="Replay goal workflow from scratch"
              className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          ) : null}
          {headerExtra}
          <div className="flex items-center gap-1" aria-label="Active participants">
            {participants.map((p) => (
              <AgentIcon key={p.id} agent={p} size="sm" />
            ))}
          </div>
          <ChatSettingsButton prefs={prefs} onChange={onChangePrefs} />
        </div>
      </div>

      {/* Scrollable message stream */}
      <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto space-y-6" style={chatSurfaceStyle(prefs)}>
          {isHealthz
            ? healthzLog.map(renderHealthzEntry)
            : session.messages.map((msg) => {
                if (msg.sender === 'user') {
                  return (
                    <div key={msg.id} className="animate-msg-rise flex justify-end">
                      <div className="max-w-[78%] rounded-2xl border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-4 py-2 text-[14px] leading-6 text-[var(--ink)]">
                        {msg.text}
                      </div>
                    </div>
                  );
                }
                if (msg.sender === 'system') {
                  return <EventRow key={msg.id}>{msg.text}</EventRow>;
                }
                const ag = agentById(msg.agentId || session.leadAgentId);
                return (
                  <div
                    key={msg.id}
                    className="animate-msg-rise flex items-start gap-3"
                  >
                    <AgentIcon agent={ag} size="md" className="mt-0.5" />
                    <div className="min-w-0 flex-1 space-y-2">
                      {renderAgentHeader(ag.id, msg.time)}
                      {msg.tools && msg.tools.length > 0 ? (
                        <ToolStepList steps={msg.tools} onOpenFile={onOpenFile} />
                      ) : null}
                      <p className="whitespace-pre-line text-[14.5px] leading-6 text-[var(--ink-secondary)]">
                        {msg.text}
                      </p>
                      {msg.goalOffer ? (
                        <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3.5 flex flex-wrap items-center justify-between gap-3">
                          <div>
                            <div className="text-xs font-medium text-[var(--accent)]">
                              Suggested goal
                            </div>
                            <div className="text-sm font-medium text-[var(--ink)]">
                              {msg.goalOffer.title}
                            </div>
                          </div>
                          {msg.goalOffer.accepted ? (
                            <span className="text-xs font-medium text-[var(--ok)]">
                              Goal active ✓
                            </span>
                          ) : (
                            <button
                              type="button"
                              onClick={() => onAcceptSlowGoal(session.id)}
                              className="rounded-lg bg-teal-700 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-teal-600 whitespace-nowrap dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                            >
                              Turn into a goal
                            </button>
                          )}
                        </div>
                      ) : null}
                    </div>
                  </div>
                );
              })}

          {isHealthz && typing ? (
            <div className="flex items-center gap-2.5 text-xs text-[var(--ink-muted)]">
              <AgentIcon agent={agentById(typing.agentId)} size="md" />
              <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" />
              <span className="font-mono text-[12px]">Working…</span>
            </div>
          ) : null}
        </div>
      </div>

      {/* Composer dock */}
      <div className="border-t border-[var(--border-subtle)] bg-[var(--surface)] px-6 py-4">
        <div className="relative mx-auto space-y-2.5" style={chatSurfaceStyle(prefs)}>
          {/* Quick suggestions */}
          {suggestions.length > 0 ? (
            <div className="flex flex-wrap gap-2">
              {suggestions.map((sg) => (
                <button
                  key={sg.label}
                  type="button"
                  onClick={sg.onClick}
                  className="rounded-lg border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-1.5 text-xs font-medium text-[var(--ink-secondary)] transition-colors hover:border-[var(--border-strong)] hover:text-[var(--ink)]"
                >
                  {sg.label}
                </button>
              ))}
            </div>
          ) : null}

          {/* @mention autocomplete */}
          {showMentionMenu ? (
            <div className="absolute bottom-full left-0 z-20 mb-2 w-64 rounded-xl border border-[var(--border-strong)] bg-[var(--surface)] p-1.5 shadow-lg">
              <div className="px-2.5 py-1 text-[11px] font-medium text-[var(--ink-muted)]">
                Call an agent
              </div>
              {agents.map((ag) => (
                <button
                  key={ag.id}
                  type="button"
                  onClick={() => insertMention(ag.name)}
                  className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs hover:bg-[var(--surface-hover)]"
                >
                  <AgentIcon agent={ag} size="sm" showTooltip={false} />
                  <span className="font-medium text-[var(--ink)]">{ag.name}</span>
                  <span className="ml-auto text-[var(--ink-muted)]">{ag.role}</span>
                </button>
              ))}
            </div>
          ) : null}

          {/* Slash command autocomplete */}
          {showSlashMenu ? (
            <div className="absolute bottom-full left-0 z-20 mb-2 w-80 rounded-xl border border-[var(--border-strong)] bg-[var(--surface)] p-1.5 shadow-lg">
              <div className="px-2.5 py-1 text-[11px] font-medium text-[var(--ink-muted)]">
                Commands
              </div>
              {SLASH_COMMANDS.map((item) => (
                <button
                  key={item.cmd}
                  type="button"
                  onClick={() => runSlash(item.cmd)}
                  className="flex w-full flex-col rounded-lg px-2.5 py-1.5 text-left hover:bg-[var(--surface-hover)]"
                >
                  <span className="font-mono text-xs font-medium text-[var(--accent)]">
                    {item.cmd}
                  </span>
                  <span className="text-[11px] text-[var(--ink-muted)]">{item.desc}</span>
                </button>
              ))}
            </div>
          ) : null}

          {/* Orca-style minimal icon-only composer */}
          <div className="rounded-2xl border border-[var(--border-strong)] bg-[var(--surface-subtle)] p-3 focus-within:border-[var(--accent)] focus-within:bg-[var(--surface)]">
            <label>
              <span className="sr-only">Message your agents</span>
              <textarea
                ref={textareaRef}
                rows={2}
                value={draft}
                onChange={(e) => onDraftChange(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault();
                    handleSubmit();
                  }
                }}
                placeholder="Ask anything, @ to mention agents, / for commands"
                className="w-full resize-none bg-transparent text-sm leading-6 text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
              />
            </label>

            <div className="relative mt-1.5 flex items-center gap-1 pt-1">
              {/* Icon-only Sources Popover (scoped to THIS conversation's repo/worktree) */}
              <div className="relative">
                <button
                  type="button"
                  onClick={() => {
                    setSourcesOpen((v) => !v);
                    setPolicyOpen(false);
                  }}
                  title={`Attached context (${enabledSourcesCount})`}
                  aria-label={`Attached context (${enabledSourcesCount})`}
                  className={`inline-flex h-8 items-center justify-center gap-1 rounded-lg px-2 transition-colors ${
                    sourcesOpen
                      ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                  }`}
                >
                  <Paperclip className="h-3.5 w-3.5" />
                  <span className="font-mono text-[11px] font-medium tabular-nums">
                    {enabledSourcesCount}
                  </span>
                </button>
                {sourcesOpen ? (
                  <div className="absolute bottom-full left-0 z-30 mb-2 w-76 rounded-xl border border-[var(--border-strong)] bg-[var(--surface)] p-2 shadow-xl">
                    <div className="px-2 py-1 text-[11px] font-medium text-[var(--ink-muted)]">
                      {isDirectChat
                        ? `Direct chat · ${agentById(session.leadAgentId).name}`
                        : session.repoName
                          ? `Context for ${session.repoName}`
                          : 'Space context'}
                    </div>

                    {/* Primary repo/worktree bound to THIS conversation */}
                    {session.repoName ? (
                      <label className="flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 hover:bg-[var(--surface-hover)]">
                        <input
                          type="checkbox"
                          checked={sessionRepoEnabled}
                          onChange={() => setSessionRepoEnabled((v) => !v)}
                          className="accent-teal-600"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-medium text-[var(--ink)]">
                            {session.repoName}
                          </div>
                          <div className="truncate font-mono text-[10.5px] text-[var(--ink-muted)]">
                            ~/code/{session.repoName} · {session.branch || 'main'}
                          </div>
                        </div>
                      </label>
                    ) : isDirectChat ? (
                      <div className="px-2 py-1.5 text-[11.5px] text-[var(--ink-muted)]">
                        No repository pinned — chatting directly with{' '}
                        <span className="font-medium text-[var(--ink)]">
                          {agentById(session.leadAgentId).name}
                        </span>
                        .
                      </div>
                    ) : null}

                    {/* Space docs & links */}
                    {spaceDocSources.map((so) => (
                      <label
                        key={so.id}
                        className="flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 hover:bg-[var(--surface-hover)]"
                      >
                        <input
                          type="checkbox"
                          checked={so.enabled}
                          onChange={() => onToggleSource(so.id)}
                          className="accent-teal-600"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-medium text-[var(--ink)]">
                            {so.name}
                          </div>
                          <div className="truncate font-mono text-[10.5px] text-[var(--ink-muted)]">
                            {so.location}
                          </div>
                        </div>
                      </label>
                    ))}

                    {/* Optional cross-repo read-only references (unchecked by default) */}
                    {otherRepoSources.length > 0 ? (
                      <div className="mt-1.5 border-t border-[var(--border-subtle)] pt-1.5">
                        <div className="px-2 py-1 text-[10.5px] text-[var(--ink-muted)]">
                          Attach another repo (read-only)
                        </div>
                        {otherRepoSources.map((so) => (
                          <label
                            key={so.id}
                            className="flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 opacity-80 hover:bg-[var(--surface-hover)] hover:opacity-100"
                          >
                            <input
                              type="checkbox"
                              checked={!!extraAttached[so.id]}
                              onChange={() =>
                                setExtraAttached((prev) => ({
                                  ...prev,
                                  [so.id]: !prev[so.id],
                                }))
                              }
                              className="accent-teal-600"
                            />
                            <div className="min-w-0 flex-1">
                              <div className="truncate text-xs font-medium text-[var(--ink)]">
                                {so.name}
                              </div>
                              <div className="truncate font-mono text-[10.5px] text-[var(--ink-muted)]">
                                {so.location}
                              </div>
                            </div>
                          </label>
                        ))}
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>

              {/* Icon-only Approval Policy Popover */}
              <div className="relative">
                <button
                  type="button"
                  onClick={() => {
                    setPolicyOpen((v) => !v);
                    setSourcesOpen(false);
                  }}
                  title={`Guardrail: ${policyLabel[policy]}`}
                  aria-label={`Guardrail: ${policyLabel[policy]}`}
                  className={`flex h-8 w-8 items-center justify-center rounded-lg transition-colors ${
                    policyOpen || policy !== 'ask'
                      ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                  }`}
                >
                  <ShieldCheck className="h-4 w-4" />
                </button>
                {policyOpen ? (
                  <div className="absolute bottom-full left-0 z-30 mb-2 w-60 rounded-xl border border-[var(--border-strong)] bg-[var(--surface)] p-1.5 shadow-xl">
                    {(
                      [
                        ['ask', 'Ask before commands', 'Pause before running shell commands'],
                        ['allow-tests', 'Auto-allow tests', 'Run go test without prompting'],
                        ['read-only', 'Read-only mode', 'Inspect code and logs only'],
                      ] as const
                    ).map(([id, label, desc]) => (
                      <button
                        key={id}
                        type="button"
                        onClick={() => {
                          onChangePolicy(id);
                          setPolicyOpen(false);
                        }}
                        className={`flex w-full flex-col rounded-lg px-2.5 py-2 text-left transition-colors ${
                          policy === id
                            ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                            : 'hover:bg-[var(--surface-hover)]'
                        }`}
                      >
                        <span className="text-xs font-medium">{label}</span>
                        <span className="text-[11px] text-[var(--ink-muted)]">{desc}</span>
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>

              {/* Right side: compact engine/lead indicator + circular send */}
              <div className="ml-auto flex items-center gap-2">
                <span
                  className="inline-flex items-center gap-1.5 text-xs text-[var(--ink-muted)]"
                  title={`${agentById(session.leadAgentId).name} · ${
                    ENGINES[agentById(session.leadAgentId).engine].name
                  }`}
                >
                  <AgentIcon
                    agent={agentById(session.leadAgentId)}
                    size="xs"
                    showTooltip={false}
                  />
                  <span className="hidden sm:inline font-mono text-[11px]">
                    {ENGINES[agentById(session.leadAgentId).engine].name}
                  </span>
                </span>

                <button
                  type="button"
                  onClick={handleSubmit}
                  disabled={!draft.trim()}
                  aria-label="Send message"
                  title="Send message"
                  className="flex h-8 w-8 items-center justify-center rounded-full bg-slate-900 text-white transition-colors hover:bg-slate-800 disabled:opacity-35 dark:bg-teal-500 dark:text-slate-950 dark:hover:bg-teal-400"
                >
                  <ArrowUp className="h-4 w-4" strokeWidth={2.2} />
                </button>
              </div>
            </div>
          </div>

          {/* Orca-style subtle workspace / worktree breadcrumb footer */}
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 px-1 font-mono text-[11px] text-[var(--ink-muted)]">
            {isDirectChat ? (
              <span className="inline-flex items-center gap-1.5 text-[var(--ink-secondary)]">
                <AgentIcon
                  agent={agentById(session.leadAgentId)}
                  size="xs"
                  showTooltip={false}
                />
                Direct · {agentById(session.leadAgentId).name}
              </span>
            ) : session.repoName ? (
              <>
                <span className="inline-flex items-center gap-1">
                  <FolderGit2 className="h-3 w-3" />
                  {session.repoName}
                </span>
                {session.branch ? (
                  <span className="inline-flex items-center gap-1 text-[var(--ink-secondary)]">
                    <GitBranch className="h-3 w-3 text-[var(--accent)]" />
                    {session.branch}
                  </span>
                ) : null}
              </>
            ) : (
              <span>Research space · no worktree</span>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
