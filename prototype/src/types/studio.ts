export type EngineId = 'claude' | 'codex' | 'gemini' | 'pi' | 'antigravity';

export type NavView = 'home' | 'sessions' | 'board' | 'agents' | 'metrics' | 'settings';

export type SettingsTab = 'general' | 'mcp' | 'skills';

export type InspectorTab = 'now' | 'explorer' | 'goal' | 'memory' | 'history';

export type ApprovalPolicy = 'ask' | 'allow-tests' | 'read-only';

export type MetricsRange = '7d' | '24h' | '1h';

export interface EngineInfo {
  id: EngineId;
  name: string;
  cmd: string;
  statusNote: string;
  latencyMs: number;
  healthy: boolean;
  beta?: boolean;
}

/** Which lineup character draws the agent (design/agent-lineup). */
export type FigureOutfit = 'mechanic' | 'planner' | 'flyer' | 'maker';

export interface AgentRoutine {
  id: string;
  title: string;
  schedule: string;
  space: string;
  on: boolean;
}

export interface AgentProfile {
  routines?: AgentRoutine[];
  id: string;
  name: string;
  role: string;
  title: string;
  reportsTo: string | null; // 'human' or agent id
  engine: EngineId;
  character: FigureOutfit;
  color: string;
  fg: string;
  soul: string;
  skills: string[];
  spaces: string[];
  budgetMonthlyUsd: number;
  spentMonthlyUsd: number;
  heartbeat: string;
  stats: {
    jobs7d: number;
    successRate: string;
    firstToken: string;
  };
}

export interface SpaceRepo {
  id: string;
  name: string;
  remoteUrl: string;
  defaultBranch: string;
  activeWorktrees: string[];
  mergedBranches: string[];
}

export interface WorkspaceSpace {
  id: string;
  name: string;
  icon: string;
  color: string;
  description: string;
  repos: SpaceRepo[];
  docCount: number;
  linkCount: number;
  budgetLimitUsd: number;
  spentUsd: number;
  active: boolean;
}

export interface ContextSource {
  id: string;
  kind: 'repo' | 'doc' | 'link';
  name: string;
  location: string;
  enabled: boolean;
  preview?: string;
}

export interface ToolStep {
  id: string;
  kind: 'memory' | 'edit' | 'execute' | 'read' | 'fetch';
  title: string;
  duration: string;
  extra?: string;
  running?: boolean;
  output?: string;
  filePath?: string;
}

export interface HealthzWorkflowState {
  proposal: boolean;
  started: boolean;
  editsDone: boolean;
  approval: null | 'pending' | 'approved' | 'always-approved' | 'denied';
  testsDone: boolean;
  reviewDone: boolean;
  noteState: 'open' | 'fix' | 'skip';
  fixDone: boolean;
  merged: boolean;
  mergeMode: 'merge' | 'pr' | null;
  diffOpen: boolean;
  costShown: boolean;
  agentFormOpen: boolean;
  agentCreatedId: string | null;
  waitedSeconds: number;
}

export type HealthzLogKind =
  | 'welcome'
  | 'sources'
  | 'user'
  | 'proposal'
  | 'started'
  | 'kaiWork'
  | 'approval'
  | 'kaiStopped'
  | 'kaiTest'
  | 'irisReview'
  | 'kaiFix'
  | 'goalMet'
  | 'merged'
  | 'cost'
  | 'agentForm'
  | 'agentJoined'
  | 'ack';

export interface HealthzLogEntry {
  id: string;
  kind: HealthzLogKind;
  text?: string;
  time?: string;
  agentId?: string;
}

/** The lead asks to give a piece of work to another agent; it starts its own session once accepted. */
export interface HandoffOffer {
  title: string;
  /** What you get, in one sentence. */
  summary: string;
  /** Why this agent; its name, role and engine are already beside it. */
  reason: string;
  /** What the other agent is told: the first message of its session, never shown on the card. */
  brief: string;
  agentId: string;
  /** Only when a specific model was asked for. */
  model?: string;
  newAgent?: Pick<AgentProfile, 'name' | 'role' | 'title' | 'engine' | 'character' | 'soul' | 'skills'>;
  result: string;
  state: 'open' | 'declined' | 'working' | 'done' | 'failed';
  error?: string;
  sessionId?: string;
}

export interface CustomChatMessage {
  id: string;
  sender: 'user' | 'agent' | 'system';
  agentId?: string;
  text: string;
  time: string;
  tools?: ToolStep[];
  goalOffer?: {
    title: string;
    accepted: boolean;
  };
  handoffs?: HandoffOffer[];
}

export interface SessionRecord {
  id: string;
  title: string;
  spaceId: string;
  repoName?: string;
  branch?: string;
  leadAgentId: string;
  kind: 'healthz' | 'slow' | 'custom';
  createdAt: string;
  messages: CustomChatMessage[];
  goalTitle?: string;
  goalActive?: boolean;
  /** Its tab was closed: listed in Session history, not in the sidebar, until opened again. */
  inHistory?: boolean;
}

export interface CodeFile {
  path: string;
  name: string;
  dir: string;
  lang: 'go' | 'mod' | 'md';
  status: 'M' | 'A' | 'clean';
  editedBy: string;
  lines: string[];
  previousLines?: string[];
  addedLineNumbers?: number[] | 'all';
  reviewNote?: {
    line: number;
    authorId: string;
    text: string;
  };
}

export interface MemoryItem {
  id: string;
  title: string;
  authorId: string;
  scope: string;
  when: string;
  path: string;
  body: string;
  uses: number;
  isNew?: boolean;
}

export type A2APacketType =
  | 'DELEGATE'
  | 'REVIEW_REQUEST'
  | 'CHANGE_REQUEST'
  | 'ESCALATE_APPROVAL'
  | 'MEMORY_SYNC';

export interface A2APacket {
  id: string;
  type: A2APacketType;
  fromId: string; // agent id or 'human'
  toId: string; // agent id or 'human'
  goalRef: string;
  summary: string;
  tokenBudget: string;
  status: 'delivered' | 'awaiting' | 'completed';
  timestamp: string;
}

export interface McpServer {
  id: string;
  name: string;
  transport: 'stdio' | 'sse' | 'http';
  endpoint: string;
  status: 'connected' | 'paused' | 'error';
  latencyMs: number;
  tools: string[];
  enabled: boolean;
  description: string;
  /** Harnesses whose agents get this server; absent means every harness (G12). */
  harnesses?: EngineId[];
  /** Per-agent exceptions on top of the harness scope (G12). */
  agentsOff?: string[];
  agentsOn?: string[];
  /** Per-agent tool allow-list; an agent missing here may call every tool (G12). */
  toolsAllowed?: Record<string, string[]>;
  /** Where the definition came from. */
  source?: string;
  /** Harnesses where Studio installed a stub for use outside Studio (G12). */
  installedIn?: EngineId[];
  installDrift?: EngineId[];
  testedAt?: number;
  commandConfirmed?: boolean;
  credentialPresent?: boolean;
  signIn?: 'signed_in' | 'needs_sign_in' | 'sign_in_again';
  probeTools?: string[];
}

export interface PluginSkill {
  id: string;
  name: string;
  category: 'Testing' | 'Security' | 'Git & PR' | 'Observability' | 'Docs' | 'Database';
  version: string;
  description: string;
  trigger: string;
  requiresApproval: boolean;
  enabled: boolean;
  assignedAgentIds: string[];
  source?: string;
}

export interface ActivityEntry {
  id: string;
  runCode: string;
  title: string;
  spaceName: string;
  agentId: string;
  costUsd: string;
  tokens: string;
  status: 'Completed' | 'Needs approval' | 'In Progress' | 'Reviewed';
  date: string;
  targetSessionId?: string;
  targetView?: NavView;
}

export interface WorkspaceSettings {
  defaultPolicy: ApprovalPolicy;
  autoMemory: boolean;
  autoCleanWorktrees: boolean;
  daemonHost: string;
  tokenBudget: number;
  monthlySpendLimitUsd: number;
}

/* ---------- Goals per space (planned with Rhea, run in their own sessions) ---------- */

export type GoalStatus = 'proposed' | 'running' | 'review' | 'done' | 'discarded';

/** What a goal produces. It decides the plan, the deliverable and how you accept it. */
export type GoalType = 'code' | 'doc' | 'research' | 'decision' | 'ops' | 'data';

export interface SpaceGoal {
  id: string;
  title: string;
  type: GoalType;
  repoName?: string;
  /** The worker that does the job. */
  agentId: string;
  checks: string[];
  jobs: { agentId: string; label: string; where: string }[];
  est: string;
  status: GoalStatus;
  stepsDone: number;
  planChanged: boolean;
  sessionId?: string;
  branch?: string;
  prNumber?: number;
  startedAt?: string;
  /** Ops goals: which prepared actions are ticked to run. */
  selection?: Record<string, boolean>;
}

export interface GoalQuestionOption {
  id: string;
  label: string;
  /** What the user "says" when they pick this option. */
  reply: string;
  recommended?: boolean;
}

export type GoalEntry =
  | { id: string; kind: 'rhea'; text: string; time: string }
  | { id: string; kind: 'user'; text: string; time: string }
  | { id: string; kind: 'proposal'; goalId: string }
  | {
      id: string;
      kind: 'event';
      text: string;
      time: string;
      sessionId?: string;
      linkLabel?: string;
      suffix?: string;
    }
  | { id: string; kind: 'work'; goalId: string }
  | { id: string; kind: 'update'; goalId: string; agentId: string; text: string; time: string }
  | {
      id: string;
      kind: 'question';
      goalId: string;
      text: string;
      time: string;
      options: GoalQuestionOption[];
      answeredId?: string;
    };

export interface GoalChat {
  entries: GoalEntry[];
  goals: Record<string, SpaceGoal>;
  typing: boolean;
}
