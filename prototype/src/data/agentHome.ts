import type { EngineId } from '../types/studio';

/** Models per harness for the harness and model picker (mock). */
export const HARNESS_MODELS: Record<EngineId, string[]> = {
  claude: ['Opus 5.5', 'Sonnet 5.5', 'Haiku 5.5'],
  codex: ['GPT-6.3', 'GPT-6.3 mini'],
  gemini: ['Gemini 4 Pro', 'Gemini 4 Flash'],
  pi: ['Default'],
  antigravity: ['Gemini 4 (High)', 'Gemini 4 (Medium)'],
};

/** The levels each engine's default model offers; the composer shows no others. */
export const HARNESS_EFFORTS: Record<EngineId, string[]> = {
  claude: ['Low', 'Medium', 'High', 'Max'],
  codex: ['Low', 'Medium', 'High'],
  gemini: ['Low', 'High'],
  pi: [],
  antigravity: [],
};

export const EFFORTS = ['Low', 'Med', 'High', 'XHigh', 'Max'] as const;
export type Effort = (typeof EFFORTS)[number];

export interface AgentRoutine {
  id: string;
  title: string;
  schedule: string;
  space: string;
  on: boolean;
}

export const AGENT_ROUTINES: Record<string, AgentRoutine[]> = {
  rhea: [
    { id: 'r1', title: 'Morning PR digest', schedule: 'Weekdays 08:00', space: 'Payments platform', on: true },
    { id: 'r2', title: 'Flaky test report', schedule: 'Mondays 09:00', space: 'Payments platform', on: false },
  ],
};

export interface AgentNeed {
  id: string;
  kind: 'approval' | 'question' | 'blocked';
  title: string;
  detail: string;
}

export const AGENT_NEEDS: Record<string, AgentNeed[]> = {
  rhea: [
    { id: 'n1', kind: 'approval', title: 'Run `npm test` in payments-api', detail: 'Approval · Healthz goal' },
    { id: 'n2', kind: 'blocked', title: 'Goal paused at its token limit', detail: '86k of 80k · Continue adds 80k' },
  ],
};

export interface AgentChatRow {
  id: string;
  kind: 'home' | 'session' | 'job' | 'routine';
  title: string;
  detail: string;
}

export const AGENT_CHATS: AgentChatRow[] = [
  { id: 'c1', kind: 'home', title: 'Home chat', detail: 'Pinned · always here' },
  { id: 'c2', kind: 'session', title: 'payments-api · main', detail: 'Session · 2h ago' },
  { id: 'c3', kind: 'job', title: 'Review PR #71', detail: 'Goal job · running' },
  { id: 'c4', kind: 'routine', title: 'Morning PR digest', detail: 'Routine run · today 08:00' },
];

/** The agent's own folder, ~/.legos/agents/<agent id>/ (G11). */
export const AGENT_FILES: Record<string, string> = {
  'SOUL.md': '# Rhea\n\nReviewer for the payments team. Ask what done looks like, keep changes small, and say what you could not verify.\n',
  'AGENTS.md': '# How I work\n\n- Run the tests before saying something works.\n- Never merge; end code work in a PR.\n- Prefer one goal with one review issue.\n',
  'skills/review-checklist/SKILL.md': '---\nname: review-checklist\ndescription: The payments team review checklist\n---\n\n1. Money paths have tests.\n2. Migrations are reversible.\n',
};

export interface AgentNote {
  id: string;
  title: string;
  body: string;
  pinned: boolean;
}

/** Memory stays in the database (scope agent:<id>); the page only shows it. */
export const AGENT_NOTES: AgentNote[] = [
  { id: 'm1', title: 'Prefers small PRs', body: 'Split work above about 400 changed lines.', pinned: true },
  { id: 'm2', title: 'Payments tests', body: 'Run `npm test -- payments` before review.', pinned: false },
];

export interface FoundSource {
  id: string;
  harness: EngineId;
  location: string;
  moveResult?: 'conflict' | 'partial';
}

export interface FoundItem {
  id: string;
  kind: 'mcp' | 'skill';
  name: string;
  detail: string;
  sources: FoundSource[];
  inherited?: boolean;
}

export const FOUND_IN_HARNESSES: FoundItem[] = [
  {
    id: 'mcp-f1', kind: 'mcp', name: 'sentry', detail: 'stdio · env SENTRY_TOKEN',
    sources: [
      { id: 'sentry-claude', harness: 'claude', location: '~/.claude.json · mcpServers.sentry' },
      { id: 'sentry-antigravity', harness: 'antigravity', location: '~/.gemini/antigravity/mcp_config.json · mcpServers.sentry', moveResult: 'conflict' },
    ],
  },
  {
    id: 'mcp-f2', kind: 'mcp', name: 'Linear', detail: 'HTTP · credential present',
    sources: [{ id: 'linear-codex', harness: 'codex', location: '~/.codex/config.toml · mcp_servers.linear', moveResult: 'partial' }],
  },
  {
    id: 'notion', kind: 'mcp', name: 'Notion', detail: 'Signed in through Claude', inherited: true,
    sources: [{ id: 'notion-claude', harness: 'claude', location: 'claude.ai connector' }],
  },
  {
    id: 'mcp-found-github', kind: 'mcp', name: 'GitHub MCP', detail: 'HTTP · header Authorization',
    sources: [{ id: 'github-codex', harness: 'codex', location: '~/.codex/config.toml · mcp_servers.github' }],
  },
  {
    id: 'docs-search', kind: 'mcp', name: 'docs-search', detail: 'Signed in through Codex', inherited: true,
    sources: [{ id: 'docs-codex', harness: 'codex', location: 'Codex sign-in' }],
  },
  {
    id: 'skill-f7', kind: 'skill', name: 'release-notes', detail: 'Draft release notes from merged changes',
    sources: [
      { id: 'release-claude', harness: 'claude', location: '~/.claude/skills/release-notes/', moveResult: 'partial' },
      { id: 'release-codex', harness: 'codex', location: '~/.codex/skills/release-notes/' },
    ],
  },
  {
    id: 'frontend-design', kind: 'skill', name: 'frontend-design', detail: 'Plugin · managed by Claude Code', inherited: true,
    sources: [{ id: 'frontend-claude', harness: 'claude', location: 'Claude Code plugin' }],
  },
];

/** What a harness can take at launch (checked 2026-12-17; Pi takes no session MCP, Gemini no session skills). */
export const HARNESS_LIMITS: Partial<Record<EngineId, string>> = {
  pi: 'Pi does not take MCP servers per session',
  gemini: 'Gemini does not take skills per session; skills use Install in Gemini',
};
