import { ENGINES } from './initialData';
import type { AgentProfile, EngineId, McpServer } from '../types/studio';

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

export interface AgentNeed {
  id: string;
  kind: 'approval' | 'question' | 'blocked';
  title: string;
  detail: string;
}

export const AGENT_NEEDS: Record<string, AgentNeed[]> = {
  rhea: [
    { id: 'n1', kind: 'approval', title: 'Approve npm test', detail: 'payments-api · Healthz goal' },
    { id: 'n2', kind: 'blocked', title: 'Token limit reached', detail: '86k of 80k · Resume adds 80k' },
  ],
};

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

/** Sample result of comparing an imported app or skill with its original since the import. */
export type ImportChange = { original: 'unchanged' | 'changed' | 'missing' | 'moved'; studio: 'unchanged' | 'changed' };
export const IMPORT_CHANGES: Record<string, ImportChange> = {
  'linear-codex': { original: 'changed', studio: 'changed' },
  'release-claude': { original: 'changed', studio: 'unchanged' },
  'release-codex': { original: 'missing', studio: 'unchanged' },
};

/** What a harness can take at launch (checked 2026-12-17; Pi takes no session MCP, Gemini no session skills). */
export const HARNESS_LIMITS: Partial<Record<EngineId, string>> = {
  pi: 'Pi does not take MCP servers per session',
  gemini: 'Gemini does not take skills per session; skills use Install in Gemini',
};

export function appliesToAgent(server: McpServer, agent: AgentProfile) {
  return !server.agentsOff?.includes(agent.id) &&
    (server.agentsOn?.includes(agent.id) || !server.harnesses || server.harnesses.includes(agent.engine));
}

export function nativeEvidence(server: McpServer, agent: AgentProfile) {
  const native = FOUND_IN_HARNESSES.flatMap(({ name, sources }) => sources.map((source) => ({ ...source, name })))
    .filter(({ harness }) => harness === agent.engine);
  if (native.some(({ location }) => location === server.source)) return `${ENGINES[agent.engine].name} original detected · access may be broader`;
  if (native.some(({ name }) => name.toLowerCase() === server.name.toLowerCase())) return `Possible ${ENGINES[agent.engine].name} source · same name, not verified as the original`;
  return `No ${ENGINES[agent.engine].name} native source found`;
}

export function agentAppAccess(server: McpServer, agent: AgentProfile) {
  const excluded = server.agentsOff?.includes(agent.id);
  const included = server.agentsOn?.includes(agent.id);
  const applies = appliesToAgent(server, agent);
  const granted = server.toolsAllowed?.[agent.id] ?? server.tools;
  const scope = excluded ? 'Explicit exclusion' : included ? 'Agent override' : 'Harness default';
  const tools = !granted.length ? 'No tools via Studio' : granted.length === server.tools.length ? 'All tools via Studio' : granted.length === 1 && granted[0] === 'search' ? 'Search only via Studio' : `${granted.length} tools via Studio`;
  const result = !server.enabled ? 'Paused' : !applies ? 'Excluded from Studio sessions'
    : server.transport === 'stdio' && server.commandConfirmed === false ? 'Awaiting command confirmation'
    : server.signIn === 'needs_sign_in' ? 'Sign-in required'
    : server.installedIn?.includes(agent.engine) ? 'Shared proxy · individual tool restrictions may not apply'
    : !server.testedAt && !server.tools.length ? 'Tools not tested' : tools;
  return { scope, result, granted, active: applies && server.enabled };
}
