import { useCallback, useEffect, useRef, useState } from 'react';
import { ENGINES } from '../data/initialData';
import type {
  AgentProfile,
  GoalChat,
  GoalEntry,
  GoalQuestionOption,
  GoalType,
  SessionRecord,
  SpaceGoal,
  ToolStep,
  WorkspaceSpace,
} from '../types/studio';

type QuestionEntry = Extract<GoalEntry, { kind: 'question' }>;

const STEP_MS = 900;

export const GOAL_TYPES: GoalType[] = ['code', 'doc', 'research', 'decision', 'ops', 'data'];

export const TYPE_NAME: Record<GoalType, string> = {
  code: 'Code change',
  doc: 'Document',
  research: 'Research',
  decision: 'Decision',
  ops: 'Ops',
  data: 'Data',
};

/** What the deliverable is called for each type ("Open the draft"). */
export const DELIVERABLE_LABEL: Record<GoalType, string> = {
  code: 'changes',
  doc: 'draft',
  research: 'findings',
  decision: 'options',
  ops: 'actions',
  data: 'result',
};

export const OPS_ACTIONS = ['a1', 'a2', 'a3'];

export const goalsSessionId = (spaceId: string) => `goals-${spaceId}`;
export const deliverableTabId = (spaceId: string, goalId: string) => `deliv:${spaceId}:${goalId}`;

export function goalsSessionFor(space: WorkspaceSpace): SessionRecord {
  return {
    id: goalsSessionId(space.id),
    title: `${space.name} · goals`,
    spaceId: space.id,
    leadAgentId: 'rhea',
    kind: 'goals',
    createdAt: 'now',
    messages: [],
  };
}

function clock(): string {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

let seq = 0;
const uid = (prefix: string) => `${prefix}-${Date.now().toString(36)}-${++seq}`;

export function slugify(text: string): string {
  return (
    text
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 24)
      .replace(/-+$/, '') || 'goal'
  );
}

function toTitle(text: string): string {
  const t = text.trim().replace(/\s+/g, ' ').replace(/[.!?]+$/, '');
  const cut = t.length > 64 ? `${t.slice(0, 61).replace(/\s+\S*$/, '')}…` : t;
  return cut.charAt(0).toUpperCase() + cut.slice(1);
}

export function goalSuggestions(space: WorkspaceSpace): string[] {
  if (space.id === 'payments') {
    return [
      'Add retry with backoff to webhook delivery',
      'Write a runbook for failed refunds',
      'Rotate the staging API keys before Friday',
      'How much did we refund last month, by merchant?',
    ];
  }
  if (space.repos.length === 0) {
    return [
      'Compare competitor pricing for our Pro tier',
      'Write the Q2 launch brief',
      'Should we launch in Jakarta first or Singapore?',
    ];
  }
  return [`Add a changelog page to ${space.repos[0].name}`, 'Write a post about git worktrees'];
}

export function guessGoalType(space: WorkspaceSpace, text: string): GoalType {
  const t = text.toLowerCase();
  let type: GoalType = 'code';
  if (/\b(runbook|rfc|readme|release notes?|spec|brief|proposal|write[- ]?up|documentation|docs?)\b|\bwrite (a|an|the)\b/.test(t)) type = 'doc';
  else if (/\bhow (much|many)\b|\bby (merchant|partner|month|week|day|region)\b|\b(query|chart|metrics?|p9\d|rows)\b/.test(t)) type = 'data';
  else if (/\bshould\b|\bdecide\b|\bvs\.?\b|\bversus\b|\btrade-?offs?\b|\bor (stay|keep|move|use)\b/.test(t)) type = 'decision';
  else if (/\b(rotate|revoke|notify|ticket|clean ?up|decommission|disable|enable|restart|rollback|deploy|schedule|backfill)\b/.test(t)) type = 'ops';
  else if (/\b(compare|research|find out|summari[sz]e|benchmark|competitors?|customers?|interviews?)\b/.test(t)) type = 'research';
  return type === 'code' && space.repos.length === 0 ? 'research' : type;
}

function pickRepo(space: WorkspaceSpace, text: string) {
  const wantsWeb = /\b(ui|page|banner|button|screen|checkout|css|front|web|decline|copy)\b/i.test(text);
  return (wantsWeb ? space.repos.find((r) => /web|site|ui|front|dev/.test(r.name)) : undefined) ?? space.repos[0];
}

function planGoal(space: WorkspaceSpace, text: string, id: string, forced?: GoalType): SpaceGoal {
  let type = forced ?? guessGoalType(space, text);
  if (type === 'code' && space.repos.length === 0) type = 'research';
  const base = { id, title: toTitle(text), type, status: 'proposed' as const, stepsDone: 0, planChanged: false };

  switch (type) {
    case 'code': {
      const repo = pickRepo(space, text);
      return {
        ...base,
        repoName: repo.name,
        agentId: 'kai',
        checks: [`Tests pass in ${repo.name}`, 'Iris reviews the pull request', `Pull request opened against ${repo.defaultBranch}`],
        jobs: [
          { agentId: 'kai', label: 'Implement and test', where: `${repo.name} · worktree` },
          { agentId: 'iris', label: 'Review the pull request', where: 'agent reviewer' },
        ],
        est: '≈ 12 min · $0.90',
      };
    }
    case 'doc':
      return {
        ...base,
        agentId: 'pip',
        checks: ['Covers who it is for and every step', 'Iris reviews the draft', 'Published where the team will find it'],
        jobs: [
          { agentId: 'pip', label: 'Draft the document', where: `${space.name} · docs` },
          { agentId: 'iris', label: 'Review for gaps', where: 'comments' },
        ],
        est: '≈ 10 min · $0.50',
      };
    case 'decision':
      return {
        ...base,
        agentId: 'rhea',
        checks: ['Options compared on cost, effort and risk', 'Recommendation names the deciding factor', 'Decision recorded in the space'],
        jobs: [{ agentId: 'rhea', label: 'Compare options and recommend', where: `${space.name} · docs` }],
        est: '≈ 6 min · $0.25',
      };
    case 'ops':
      return {
        ...base,
        agentId: 'kai',
        checks: ['Every action is previewed before it runs', 'Only ticked actions run', 'The team is told in the channel'],
        jobs: [{ agentId: 'kai', label: 'Prepare the actions', where: 'MCP tools · dry run' }],
        est: '≈ 5 min · $0.15',
        selection: Object.fromEntries(OPS_ACTIONS.map((k) => [k, true])),
      };
    case 'data':
      return {
        ...base,
        agentId: 'kai',
        checks: ['The query is read-only', 'Totals reconcile with a second source', 'Table and chart attached'],
        jobs: [{ agentId: 'kai', label: 'Query, reconcile and chart', where: 'read-only replica' }],
        est: '≈ 4 min · $0.10',
      };
    default:
      return {
        ...base,
        agentId: 'pip',
        checks: ['Every claim cites a source', 'Unknowns are flagged, not guessed', 'Findings saved to space memory'],
        jobs: [{ agentId: 'pip', label: 'Research and write up', where: `${space.name} · docs` }],
        est: '≈ 8 min · $0.40',
      };
  }
}

function stepTemplate(goal: SpaceGoal): ToolStep[] {
  const slug = slugify(goal.title);
  const r = goal.repoName ?? '';
  switch (goal.type) {
    case 'code':
      return [
        { id: 's1', kind: 'read', title: `${r}/README.md`, duration: '0.3s' },
        { id: 's2', kind: 'edit', title: `${r}/internal/${slug}.go`, duration: '1.4s', extra: '+38' },
        { id: 's3', kind: 'edit', title: `${r}/internal/${slug}_test.go`, duration: '1.1s', extra: '+27' },
        { id: 's4', kind: 'execute', title: 'go test ./...', duration: '3.2s', output: `ok   ${r}/internal   0.41s` },
      ];
    case 'doc':
      return [
        { id: 's1', kind: 'read', title: 'space docs · 6 files', duration: '0.8s' },
        { id: 's2', kind: 'fetch', title: 'slack: #incidents · 14 threads', duration: '1.6s' },
        { id: 's3', kind: 'edit', title: `docs/${slug}.md`, duration: '2.2s', extra: '+112' },
        { id: 's4', kind: 'edit', title: `docs/${slug}.md · tightened`, duration: '0.9s', extra: '+14 −9' },
      ];
    case 'decision':
      return [
        { id: 's1', kind: 'read', title: 'architecture notes · 3 files', duration: '0.7s' },
        { id: 's2', kind: 'fetch', title: 'usage metrics · last 30 days', duration: '1.8s' },
        { id: 's3', kind: 'execute', title: 'cost model · 2 options', duration: '1.2s' },
        { id: 's4', kind: 'edit', title: `decisions/${slug}.md`, duration: '0.9s', extra: '+48' },
      ];
    case 'ops':
      return [
        { id: 's1', kind: 'read', title: 'runbook · change procedure', duration: '0.5s' },
        { id: 's2', kind: 'fetch', title: 'inventory (read-only)', duration: '1.3s' },
        { id: 's3', kind: 'execute', title: 'dry run · 3 actions', duration: '2.4s', output: 'would change 3 resources · 0 conflicts' },
        { id: 's4', kind: 'memory', title: 'rollback notes saved', duration: '0.2s' },
      ];
    case 'data':
      return [
        { id: 's1', kind: 'read', title: 'schema · ledger_entries, partners', duration: '0.4s' },
        { id: 's2', kind: 'execute', title: 'EXPLAIN · est. 2.1 GB scan', duration: '0.9s' },
        { id: 's3', kind: 'execute', title: 'SELECT … (read-only replica)', duration: '12.8s', output: '4 rows' },
        { id: 's4', kind: 'fetch', title: 'close report · reconcile', duration: '1.1s' },
      ];
    default:
      return [
        { id: 's1', kind: 'fetch', title: 'web: market pricing pages', duration: '2.1s' },
        { id: 's2', kind: 'read', title: 'space docs · 6 files', duration: '0.8s' },
        { id: 's3', kind: 'fetch', title: 'web: analyst reports', duration: '1.9s' },
        { id: 's4', kind: 'edit', title: `notes/${slug}.md`, duration: '1.2s', extra: '+64' },
      ];
  }
}

/** Steps as they should look right now: finished ones plus the one in flight. */
export function workSteps(goal: SpaceGoal): ToolStep[] {
  const all = stepTemplate(goal);
  if (goal.status !== 'running') return all;
  return all
    .slice(0, goal.stepsDone + 1)
    .map((st, i) =>
      i === goal.stepsDone ? { ...st, running: true, duration: '…', extra: undefined, output: undefined } : st
    );
}

function summaryFor(goal: SpaceGoal, branch?: string): string {
  const slug = slugify(goal.title);
  switch (goal.type) {
    case 'code':
      return `Changes are in ${branch}: 3 files changed, +65. go test ./... passed (18 tests).`;
    case 'doc':
      return `The draft is in docs/${slug}.md: 5 sections. Iris left 2 edits and 1 note.`;
    case 'decision':
      return 'Two options compared on cost, effort and risk. I recommend adopting the proposal; the deciding factor is operational load.';
    case 'ops':
      return 'Prepared 3 actions and dry-ran them. Nothing has run yet.';
    case 'data':
      return 'The query ran in 12.8 s on the read-only replica: 4 rows. Totals match the close report.';
    default:
      return `Findings are in notes/${slug}.md: 6 sources, 4 takeaways, 1 open question.`;
  }
}

function closingQuestion(goal: SpaceGoal, sp: WorkspaceSpace): { text: string; options: GoalQuestionOption[] } {
  switch (goal.type) {
    case 'code':
      return {
        text: 'All checks pass except the pull request. Open it now? Iris can review as a second agent before you do.',
        options: [
          { id: 'pr-both', label: 'Open PR · Iris + you', reply: 'Open the PR. Iris first, then me.', recommended: true },
          { id: 'pr-agent', label: 'Iris only', reply: 'Open the PR, Iris only.' },
          { id: 'later', label: 'Not yet', reply: 'Not yet, let me look first.' },
        ],
      };
    case 'doc':
      return {
        text: 'The draft is ready. Where should it live?',
        options: [
          { id: 'publish-docs', label: `Publish to ${sp.name} docs`, reply: 'Publish it to the space docs.', recommended: true },
          { id: 'publish-confluence', label: 'Publish to Confluence', reply: 'Publish it to Confluence.' },
          { id: 'keep', label: 'Keep as a draft', reply: 'Keep it as a draft for now.' },
        ],
      };
    case 'decision':
      return {
        text: 'Both options are laid out with a recommendation. Which way do you want to go?',
        options: [
          { id: 'decide-a', label: 'Adopt the proposal', reply: 'Go with the proposal.', recommended: true },
          { id: 'decide-b', label: 'Keep the current approach', reply: 'Keep the current approach.' },
          { id: 'later', label: 'Decide later', reply: 'Let me think about it.' },
        ],
      };
    case 'ops':
      return {
        text: '3 actions are ready and nothing has run. Untick any you don’t want in the Actions tab, then run.',
        options: [
          { id: 'run', label: 'Run the selected actions', reply: 'Run the selected actions.', recommended: true },
          { id: 'later', label: 'Review first', reply: 'Let me review them first.' },
        ],
      };
    case 'data':
      return {
        text: 'The numbers reconcile with the close report. Share the result?',
        options: [
          { id: 'share', label: 'Share to #billing', reply: 'Share it to #billing.', recommended: true },
          { id: 'keep', label: 'Keep private', reply: 'Keep it private.' },
        ],
      };
    default:
      return {
        text: `Save the findings to ${sp.name} memory so every agent in the space can use them?`,
        options: [
          { id: 'save', label: 'Save to memory', reply: 'Save it to memory.', recommended: true },
          { id: 'keep', label: 'Keep as a draft', reply: 'Keep it as a draft for now.' },
        ],
      };
  }
}

const SEED_WORKER: Record<string, { name: string; engine: string }> = {
  kai: { name: 'Kai', engine: 'Codex' },
  pip: { name: 'Pip', engine: 'pi' },
};

interface Seed {
  goal: SpaceGoal;
  entries: GoalEntry[];
  session: SessionRecord;
}

/** A goal that already ran (or is waiting on you) when the app opens. */
function buildSeed(space: WorkspaceSpace, goal: SpaceGoal, said: string, answered: string | undefined, time: string, age: string): Seed {
  const worker = SEED_WORKER[goal.agentId];
  const q = closingQuestion(goal, space);
  const option = q.options.find((o) => o.id === answered);
  const done: SpaceGoal = { ...goal, status: 'done' };
  const entries: GoalEntry[] = [
    { id: `${goal.id}-u`, kind: 'user', text: said, time },
    { id: `${goal.id}-r`, kind: 'rhea', time, text: `Here's the plan. ${worker.name} takes it; nothing runs until you press Start.` },
    { id: `${goal.id}-p`, kind: 'proposal', goalId: goal.id },
    {
      id: `${goal.id}-s`,
      kind: 'event',
      time,
      text: 'Started',
      sessionId: goal.sessionId,
      linkLabel: `${worker.name} · ${goal.branch ?? space.name}`,
      suffix: `on ${worker.engine}`,
    },
    { id: `${goal.id}-w`, kind: 'work', goalId: goal.id },
    { id: `${goal.id}-up`, kind: 'update', goalId: goal.id, agentId: goal.agentId, time, text: summaryFor(goal, goal.branch) },
    { id: `${goal.id}-q`, kind: 'question', goalId: goal.id, time, text: q.text, options: q.options, answeredId: answered },
  ];
  if (option) {
    entries.push(
      { id: `${goal.id}-ua`, kind: 'user', text: option.reply, time },
      goal.prNumber
        ? { id: `${goal.id}-e`, kind: 'event', time, text: 'Opened', sessionId: goal.sessionId, linkLabel: `PR #${goal.prNumber}`, suffix: '· Iris reviews first, then you' }
        : { id: `${goal.id}-e`, kind: 'event', time, text: 'Saved to', linkLabel: `${space.name} memory`, suffix: '· agents in this space can use it' }
    );
  }
  return {
    goal,
    entries,
    session: {
      id: goal.sessionId!,
      title: goal.title,
      spaceId: space.id,
      repoName: goal.repoName,
      branch: goal.branch,
      leadAgentId: goal.agentId,
      kind: 'custom',
      createdAt: age,
      goalTitle: goal.title,
      goalActive: false,
      messages: [
        { id: `${goal.id}-m1`, sender: 'system', text: `Task from Rhea · ${goal.title}`, time },
        { id: `${goal.id}-m2`, sender: 'agent', agentId: goal.agentId, time, text: `Done. ${summaryFor(goal, goal.branch)}`, tools: workSteps(done) },
        ...(goal.prNumber ? [{ id: `${goal.id}-m3`, sender: 'system' as const, text: `Pull request #${goal.prNumber} opened`, time }] : []),
      ],
    },
  };
}

function seedsFor(space: WorkspaceSpace): Seed[] {
  if (space.id === 'payments') {
    const pgx: SpaceGoal = { ...planGoal(space, 'Bump pgx to v5.7', 'seed-pgx', 'code'), status: 'done', stepsDone: 4, sessionId: 'goal-seed-pgx', branch: 'job/kai-bump-pgx', prNumber: 139, startedAt: '08:41' };
    const runbook: SpaceGoal = { ...planGoal(space, 'Write a runbook for failed refunds', 'seed-runbook', 'doc'), status: 'review', stepsDone: 4, sessionId: 'goal-seed-runbook', startedAt: '09:05' };
    return [
      buildSeed(space, pgx, 'Bump pgx to v5.7 and fix whatever breaks.', 'pr-both', '08:40', '2h'),
      buildSeed(space, runbook, 'Write a runbook for failed refunds.', undefined, '09:04', '40m'),
    ];
  }
  if (space.id === 'launch') {
    const interviews: SpaceGoal = { ...planGoal(space, 'Summarise Q3 customer interviews', 'seed-interviews', 'research'), status: 'done', stepsDone: 4, sessionId: 'goal-seed-interviews', startedAt: '17:21' };
    return [buildSeed(space, interviews, 'Summarise Q3 customer interviews.', 'save', '17:20', '1d')];
  }
  return [];
}

/** Worker sessions of the goals that are already in the chats when the app opens. */
export function seededSessions(spaces: WorkspaceSpace[]): SessionRecord[] {
  return spaces.flatMap((sp) => seedsFor(sp).map((sd) => sd.session));
}

function seedChat(space: WorkspaceSpace): GoalChat {
  const entries: GoalEntry[] = [
    {
      id: uid('e'),
      kind: 'rhea',
      time: clock(),
      text: `This is ${space.name}'s goals chat. Tell me what should be true when you're done: code, a document, research, a decision, an ops change or a data answer. I'll plan it with checks, start the right agents, and come back here when something needs you.`,
    },
  ];
  if (space.id === 'payments') {
    entries.push({
      id: uid('e'),
      kind: 'event',
      time: clock(),
      text: 'Goal running ·',
      sessionId: 'healthz',
      linkLabel: 'Ship a /healthz endpoint with tests',
      suffix: '· job/kai-healthz',
    });
  }
  const seeds = seedsFor(space);
  return {
    entries: [...entries, ...seeds.flatMap((sd) => sd.entries)],
    goals: Object.fromEntries(seeds.map((sd) => [sd.goal.id, sd.goal])),
    typing: false,
  };
}

interface Deps {
  spaces: WorkspaceSpace[];
  agents: AgentProfile[];
  addSession: (session: SessionRecord) => void;
  updateSession: (id: string, fn: (s: SessionRecord) => SessionRecord) => void;
  /** Called when a worker session exists, so the UI can show it next to the chat. */
  onWorkerStarted: (sessionId: string) => void;
  onSaveMemory: (title: string, body: string, scope: string) => void;
}

export function useGoalChats(deps: Deps) {
  const depsRef = useRef(deps);
  depsRef.current = deps;

  const [chats, setChats] = useState<Record<string, GoalChat>>(() =>
    Object.fromEntries(deps.spaces.map((sp) => [sp.id, seedChat(sp)]))
  );
  const chatsRef = useRef(chats);
  chatsRef.current = chats;
  useEffect(() => {
    setChats((prev) => {
      const missing = deps.spaces.filter((sp) => !prev[sp.id]);
      return missing.length ? { ...prev, ...Object.fromEntries(missing.map((sp) => [sp.id, seedChat(sp)])) } : prev;
    });
  }, [deps.spaces]);

  const timers = useRef<number[]>([]);
  useEffect(() => () => timers.current.forEach((t) => window.clearTimeout(t)), []);
  const later = (ms: number, fn: () => void) => {
    timers.current.push(window.setTimeout(fn, ms));
  };

  const update = useCallback((spaceId: string, fn: (chat: GoalChat) => GoalChat) => {
    setChats((prev) => {
      const sp = depsRef.current.spaces.find((s) => s.id === spaceId);
      const base = prev[spaceId] ?? (sp ? seedChat(sp) : { entries: [], goals: {}, typing: false });
      return { ...prev, [spaceId]: fn(base) };
    });
  }, []);

  const push = (spaceId: string, ...entries: GoalEntry[]) =>
    update(spaceId, (c) => ({ ...c, entries: [...c.entries, ...entries] }));

  const patchGoal = (spaceId: string, goalId: string, patch: Partial<SpaceGoal>) =>
    update(spaceId, (c) => ({ ...c, goals: { ...c.goals, [goalId]: { ...c.goals[goalId], ...patch } } }));

  const setTyping = (spaceId: string, typing: boolean) => update(spaceId, (c) => ({ ...c, typing }));

  const spaceOf = (spaceId: string) => depsRef.current.spaces.find((s) => s.id === spaceId);
  const agentOf = (id: string) => depsRef.current.agents.find((a) => a.id === id) ?? depsRef.current.agents[0];
  const rhea = (text: string): GoalEntry => ({ id: uid('e'), kind: 'rhea', time: clock(), text });
  const user = (text: string): GoalEntry => ({ id: uid('u'), kind: 'user', text, time: clock() });
  const question = (goal: SpaceGoal, text: string, options: GoalQuestionOption[]): GoalEntry => ({
    id: uid('e'),
    kind: 'question',
    goalId: goal.id,
    time: clock(),
    text,
    options,
  });

  const startGoal = (spaceId: string, goalId: string) => {
    const goal = chatsRef.current[spaceId]?.goals[goalId];
    const sp = spaceOf(spaceId);
    if (!goal || !sp || goal.status !== 'proposed') return;

    const worker = agentOf(goal.agentId);
    const slug = slugify(goal.title);
    const branch = goal.repoName ? `job/${goal.agentId}-${slug}` : undefined;
    const sessionId = `goal-${goalId}`;
    const startedAt = clock();
    const running: SpaceGoal = { ...goal, status: 'running', stepsDone: 0, sessionId, branch, startedAt };
    const total = stepTemplate(goal).length;
    const agentMsgId = uid('a');

    depsRef.current.addSession({
      id: sessionId,
      title: goal.title,
      spaceId,
      repoName: goal.repoName,
      branch,
      leadAgentId: goal.agentId,
      kind: 'custom',
      createdAt: 'now',
      goalTitle: goal.title,
      goalActive: true,
      messages: [
        { id: uid('m'), sender: 'system', text: `Task from Rhea · ${goal.title}`, time: startedAt },
        {
          id: agentMsgId,
          sender: 'agent',
          agentId: goal.agentId,
          time: startedAt,
          text: goal.repoName
            ? `On it in ${branch}. I'll stop and ask before running any command that needs approval.`
            : `On it. I'll work in ${sp.name} and nothing leaves the space until you decide.`,
          tools: workSteps(running),
        },
      ],
    });

    update(spaceId, (c) => ({
      ...c,
      goals: { ...c.goals, [goalId]: running },
      entries: [
        ...c.entries,
        {
          id: uid('e'),
          kind: 'event',
          time: startedAt,
          text: 'Started',
          sessionId,
          linkLabel: `${worker.name} · ${branch ?? sp.name}`,
          suffix: `on ${ENGINES[worker.engine].name}`,
        },
        { id: uid('e'), kind: 'work', goalId },
      ],
    }));
    depsRef.current.onWorkerStarted(sessionId);

    for (let n = 1; n <= total; n++) {
      later(n * STEP_MS, () => {
        const finished = n === total;
        const next: SpaceGoal = { ...running, status: finished ? 'review' : 'running', stepsDone: n };
        patchGoal(spaceId, goalId, { status: next.status, stepsDone: n });
        const summary = summaryFor(goal, branch);
        depsRef.current.updateSession(sessionId, (s) => ({
          ...s,
          goalActive: !finished,
          messages: s.messages.map((m) =>
            m.id === agentMsgId ? { ...m, tools: workSteps(next), text: finished ? `Done. ${summary}` : m.text } : m
          ),
        }));
        if (!finished) return;
        const q = closingQuestion(goal, sp);
        push(
          spaceId,
          { id: uid('e'), kind: 'update', goalId, agentId: goal.agentId, time: clock(), text: summary },
          question(goal, q.text, q.options)
        );
      });
    }
  };

  const resolve = (spaceId: string, entryId: string, optionId: string, echo: boolean) => {
    const chat = chatsRef.current[spaceId];
    const q = chat?.entries.find((e): e is QuestionEntry => e.id === entryId && e.kind === 'question');
    const sp = spaceOf(spaceId);
    if (!chat || !q || !sp || q.answeredId) return;
    const option = q.options.find((o) => o.id === optionId);
    const goal = chat.goals[q.goalId];
    if (!option || !goal) return;
    const slug = slugify(goal.title);

    update(spaceId, (c) => ({
      ...c,
      entries: [
        ...c.entries.map((e) => (e.id === entryId && e.kind === 'question' ? { ...e, answeredId: optionId } : e)),
        ...(echo ? [user(option.reply)] : []),
      ],
    }));
    setTyping(spaceId, true);
    const closing = `Anything else for ${sp.name}? Describe the next goal and I'll plan it.`;
    const event = (text: string, linkLabel?: string, suffix?: string): GoalEntry => ({
      id: uid('e'),
      kind: 'event',
      time: clock(),
      text,
      linkLabel,
      suffix,
    });

    if (optionId === 'later') {
      later(700, () => {
        setTyping(spaceId, false);
        const again = q.options.filter((o) => o.id !== 'later');
        push(
          spaceId,
          rhea(
            goal.type === 'code'
              ? `No problem. The changes stay in ${goal.branch} until you say go; the diff is in ${agentOf(goal.agentId).name}'s session.`
              : `Sure. The ${DELIVERABLE_LABEL[goal.type]} stays open in its tab; tell me when you're ready.`
          ),
          question(goal, 'Ready when you are.', again)
        );
      });
      return;
    }

    later(900, () => {
      setTyping(spaceId, false);
      const finish = (entries: GoalEntry[], patch: Partial<SpaceGoal> = {}) => {
        patchGoal(spaceId, goal.id, { status: 'done', ...patch });
        push(spaceId, ...entries, rhea(closing));
      };

      switch (optionId) {
        case 'save':
          depsRef.current.onSaveMemory(goal.title, `Findings for "${goal.title}" are in notes/${slug}.md.`, sp.name);
          finish([event('Saved to', `${sp.name} memory`, '· agents in this space can use it')]);
          break;
        case 'keep':
          finish([event(goal.type === 'data' ? 'Kept private. Nobody else can see the result.' : `Kept as a draft in ${goal.type === 'doc' ? 'docs' : 'notes'}/${slug}.md`)]);
          break;
        case 'publish-docs':
          finish([event('Published to', `${sp.name} docs`, `· docs/${slug}.md`)]);
          break;
        case 'publish-confluence':
          finish([event('Published to', 'Confluence · Engineering', `· ${goal.title}`)]);
          break;
        case 'decide-a':
        case 'decide-b': {
          const verdict = optionId === 'decide-a' ? 'adopt the proposal' : 'keep the current approach';
          depsRef.current.onSaveMemory(`Decision: ${goal.title}`, `Decided to ${verdict}. Options and numbers are in decisions/${slug}.md.`, sp.name);
          finish([event('Recorded', `ADR-0${30 + Object.keys(chat.goals).length}`, `· ${verdict}`)]);
          break;
        }
        case 'run': {
          const picked = Object.values(goal.selection ?? {}).filter(Boolean).length;
          if (picked === 0) {
            push(spaceId, rhea("Nothing is ticked, so I didn't run anything. Tick at least one action in the Actions tab."), question(goal, 'Run the selected actions?', q.options));
            break;
          }
          finish([event(`Ran ${picked} of ${OPS_ACTIONS.length} actions`, undefined, `· ${clock()} · #billing-ops told`)]);
          break;
        }
        case 'share':
          finish([event('Shared to', '#billing', '· table, chart and query attached')]);
          break;
        default: {
          const done = Object.values(chatsRef.current[spaceId]?.goals ?? {}).filter((g) => g.prNumber).length;
          const prNumber = 142 + done;
          if (goal.sessionId) {
            depsRef.current.updateSession(goal.sessionId, (s) => ({
              ...s,
              goalActive: false,
              messages: [...s.messages, { id: uid('m'), sender: 'system', text: `Pull request #${prNumber} opened`, time: clock() }],
            }));
          }
          patchGoal(spaceId, goal.id, { prNumber });
          finish(
            [
              {
                id: uid('e'),
                kind: 'event',
                time: clock(),
                text: 'Opened',
                sessionId: goal.sessionId,
                linkLabel: `PR #${prNumber}`,
                suffix: optionId === 'pr-both' ? '· Iris reviews first, then you' : '· Iris is reviewing',
              },
            ],
            { prNumber }
          );
        }
      }
    });
  };

  const send = (spaceId: string, raw: string, opts?: { start?: boolean }) => {
    const text = raw.trim();
    const sp = spaceOf(spaceId);
    if (!text || !sp) return;
    const chat = chatsRef.current[spaceId];
    push(spaceId, user(text));

    const yes = /^(go|yes|ok|okay|sure|start|do it|ship it|open (the )?pr)\b/i.test(text);
    const pending = chat?.entries.find((e): e is QuestionEntry => e.kind === 'question' && !e.answeredId);
    if (pending && yes) {
      const pick = pending.options.find((o) => o.recommended) ?? pending.options[0];
      resolve(spaceId, pending.id, pick.id, false);
      return;
    }
    const waiting = Object.values(chat?.goals ?? {}).find((g) => g.status === 'proposed');
    if (waiting && yes) {
      startGoal(spaceId, waiting.id);
      return;
    }

    setTyping(spaceId, true);
    later(1100, () => {
      const goal = planGoal(sp, text, uid('g'));
      const who = agentOf(goal.agentId).name;
      const intro: Record<GoalType, string> = {
        code: `Here's the plan. ${who} works in a fresh worktree of ${goal.repoName}; Iris reviews the pull request as a second agent. Nothing runs until you press Start.`,
        doc: `Here's the plan. ${who} drafts it in ${sp.name} and Iris reviews it for gaps. Nothing is published until you say so.`,
        research: `Here's the plan. ${who} researches this and writes it up in ${sp.name}; nothing leaves the space until you decide.`,
        decision: `Here's the plan. I'll compare the options on cost, effort and risk, recommend one, and you make the call.`,
        ops: `Here's the plan. ${who} prepares the actions and dry-runs them. Nothing runs until you tick and approve it.`,
        data: `Here's the plan. ${who} runs a read-only query, reconciles it with a second source, and shows you the result before anything is shared.`,
      };
      update(spaceId, (c) => ({
        ...c,
        typing: false,
        goals: { ...c.goals, [goal.id]: goal },
        entries: [...c.entries, rhea(intro[goal.type]), { id: uid('e'), kind: 'proposal', goalId: goal.id }],
      }));
      if (opts?.start) later(50, () => startGoal(spaceId, goal.id));
    });
  };

  const discardGoal = (spaceId: string, goalId: string) => {
    if (chatsRef.current[spaceId]?.goals[goalId]?.status !== 'proposed') return;
    patchGoal(spaceId, goalId, { status: 'discarded' });
    push(spaceId, rhea('Discarded. Nothing was started.'));
  };

  const changeType = (spaceId: string, goalId: string, type: GoalType) => {
    const goal = chatsRef.current[spaceId]?.goals[goalId];
    const sp = spaceOf(spaceId);
    if (!goal || !sp || goal.status !== 'proposed' || goal.type === type) return;
    const replanned = planGoal(sp, goal.title, goal.id, type);
    update(spaceId, (c) => ({ ...c, goals: { ...c.goals, [goalId]: replanned } }));
  };

  const changePlan = (spaceId: string, goalId: string) => {
    const goal = chatsRef.current[spaceId]?.goals[goalId];
    if (!goal || goal.status !== 'proposed' || goal.planChanged) return;
    const extras: Record<GoalType, [string, string]> = {
      code: ['Add a regression test for the failure path too.', 'A regression test covers the failure path'],
      doc: ['Add a short troubleshooting section.', 'Includes a troubleshooting section'],
      research: ['Include the strongest counter-argument for each recommendation.', 'Each recommendation has a counter-argument'],
      decision: ['Also say what would make us switch back.', 'States what would make us switch back'],
      ops: ['Add a rollback step to every action.', 'Every action has a rollback step'],
      data: ['Split the result by month too.', 'The result is also split by month'],
    };
    const [said, check] = extras[goal.type];
    patchGoal(spaceId, goalId, { planChanged: true, checks: [goal.checks[0], check, ...goal.checks.slice(1)] });
    push(spaceId, user(said), rhea('Updated the plan: added a check for that.'));
  };

  const toggleAction = (spaceId: string, goalId: string, key: string) => {
    const goal = chatsRef.current[spaceId]?.goals[goalId];
    if (!goal?.selection || goal.status === 'done') return;
    patchGoal(spaceId, goalId, { selection: { ...goal.selection, [key]: !goal.selection[key] } });
  };

  const status = (spaceId: string) => {
    const chat = chats[spaceId];
    if (!chat) return { running: false, needs: false };
    return {
      running: Object.values(chat.goals).some((g) => g.status === 'running'),
      needs: chat.entries.some((e) => e.kind === 'question' && !e.answeredId),
    };
  };

  return {
    chats,
    status,
    send,
    startGoal,
    discardGoal,
    changePlan,
    changeType,
    toggleAction,
    answer: (spaceId: string, entryId: string, optionId: string) => resolve(spaceId, entryId, optionId, true),
  };
}
