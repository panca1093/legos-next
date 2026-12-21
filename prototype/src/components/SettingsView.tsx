import { useState } from 'react';
import { UpdateRow } from './UpdateCard';
import type { FoundItem, FoundSource } from '../data/agentHome';
import { AddAppsButton, FoundInHarnesses, ServerScope, type SourceOutcome } from './CapabilitiesSettings';
import type { AppUpdate } from './UpdateCard';
import {
  Check,
  Loader2,
  Plug,
  Plus,
  RefreshCw,
  Shield,
  Sparkles,
  Trash2,
} from 'lucide-react';
import type {
  AgentProfile,
  ApprovalPolicy,
  McpServer,
  PluginSkill,
  SettingsTab,
  WorkspaceSettings,
} from '../types/studio';

interface SettingsViewProps {
  onOrganization?: () => void;
  update: AppUpdate;
  activeTab: SettingsTab;
  onChangeTab: (tab: SettingsTab) => void;
  settings: WorkspaceSettings;
  onChangeSettings: (next: WorkspaceSettings) => void;
  dark: boolean;
  onToggleDark: () => void;
  mcpServers: McpServer[];
  onAddMcp: (server: McpServer) => void;
  onToggleMcp: (id: string) => void;
  onDeleteMcp: (id: string) => void;
  onUpdateMcpStatus: (id: string, status: McpServer['status'], latencyMs: number) => void;
  onUpdateMcp: (server: McpServer) => void;
  skills: PluginSkill[];
  agents: AgentProfile[];
  onToggleSkill: (id: string) => void;
  onToggleSkillAgent: (skillId: string, agentId: string) => void;
  onAddSkill: (skill: PluginSkill) => void;
}

export function SettingsView({
  onOrganization,
  update,
  activeTab,
  onChangeTab,
  settings,
  onChangeSettings,
  dark,
  onToggleDark,
  mcpServers,
  onAddMcp,
  onToggleMcp,
  onDeleteMcp,
  onUpdateMcpStatus,
  onUpdateMcp,
  skills,
  agents,
  onToggleSkill,
  onToggleSkillAgent,
  onAddSkill,
}: SettingsViewProps) {
  const [sourceOutcomes, setSourceOutcomes] = useState<Record<string, SourceOutcome>>({});

  // MCP state
  const [testingId, setTestingId] = useState<string | null>(null);
  const [addingMcp, setAddingMcp] = useState(false);
  const [mcpName, setMcpName] = useState('');
  const [mcpTransport, setMcpTransport] = useState<'stdio' | 'sse'>('sse');
  const [mcpEndpoint, setMcpEndpoint] = useState('');
  const [mcpDesc, setMcpDesc] = useState('');

  // Plugin skill state
  const [addingSkill, setAddingSkill] = useState(false);
  const [skillName, setSkillName] = useState('');
  const [skillCategory, setSkillCategory] = useState<PluginSkill['category']>('Testing');
  const [skillTrigger, setSkillTrigger] = useState('');
  const [skillDesc, setSkillDesc] = useState('');
  const [skillApproval, setSkillApproval] = useState(true);

  const handleTestMcp = (srv: McpServer) => {
    setTestingId(srv.id);
    window.setTimeout(() => {
      const nextLatency = Math.floor(35 + Math.random() * 95);
      onUpdateMcpStatus(srv.id, 'connected', nextLatency);
      setTestingId(null);
    }, 650);
  };

  const handleCreateMcp = (e: React.FormEvent) => {
    e.preventDefault();
    if (!mcpName.trim() || !mcpEndpoint.trim()) return;
    onAddMcp({
      id: `mcp-${Date.now()}`,
      name: mcpName.trim(),
      transport: mcpTransport,
      endpoint: mcpEndpoint.trim(),
      status: 'connected',
      latencyMs: 68,
      tools: ['inspect', 'query', 'execute_action'],
      enabled: true,
      description: mcpDesc.trim() || 'Custom Model Context Protocol integration.',
    });
    setMcpName('');
    setMcpEndpoint('');
    setMcpDesc('');
    setAddingMcp(false);
  };

  const handleCreateSkill = (e: React.FormEvent) => {
    e.preventDefault();
    if (!skillName.trim()) return;
    onAddSkill({
      id: `skill-${Date.now()}`,
      name: skillName.trim(),
      category: skillCategory,
      version: '1.0.0',
      description:
        skillDesc.trim() || 'Custom studio skill available across assigned agents.',
      trigger: skillTrigger.trim() || 'On agent invocation',
      requiresApproval: skillApproval,
      enabled: true,
      assignedAgentIds: ['rhea', 'kai'],
    });
    setSkillName('');
    setSkillTrigger('');
    setSkillDesc('');
    setAddingSkill(false);
  };

  const handleImport = (item: FoundItem, source: FoundSource) => {
    if (item.kind === 'mcp') {
      onAddMcp({
        id: item.id,
        name: item.name,
        transport: item.detail.startsWith('stdio') ? 'stdio' : 'sse',
        endpoint: item.detail,
        status: 'connected',
        latencyMs: 0,
        tools: ['search', 'read'],
        enabled: true,
        description: 'Imported from a harness with sealed credentials.',
        harnesses: [source.harness],
        source: source.location,
      });
      return;
    }
    onAddSkill({
      id: item.id,
      name: item.name,
      category: 'Docs',
      version: '1.0.0',
      description: item.detail,
      trigger: 'On agent invocation',
      requiresApproval: true,
      enabled: true,
      assignedAgentIds: agents.filter((agent) => agent.engine === source.harness).map((agent) => agent.id),
      source: source.location,
    });
  };

  const handleSourceOutcome = (id: string, outcome: SourceOutcome) =>
    setSourceOutcomes((current) => ({ ...current, [id]: outcome }));

  const tabs: { id: SettingsTab; label: string; icon: typeof Shield; count?: number }[] = [
    { id: 'general', label: 'General & Guardrails', icon: Shield },
    { id: 'mcp', label: 'MCP Connections', icon: Plug, count: mcpServers.filter((m) => m.enabled).length },
    { id: 'skills', label: 'Plugin Skills', icon: Sparkles, count: skills.filter((s) => s.enabled).length },
  ];

  return (
    <main className="flex-1 overflow-y-auto bg-[var(--canvas)] px-8 py-6">
      <div className="mx-auto max-w-5xl space-y-6">
        {/* Header */}
        <header className="border-b border-[var(--border-subtle)] pb-5">
          <h1 className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">
            Workspace settings
          </h1>
          {onOrganization && <button type="button" onClick={onOrganization}
            className="mt-2 inline-flex items-center gap-2 text-body-sm font-medium text-[var(--accent)] hover:underline">
            Org chart &amp; A2A
          </button>}
          <p className="mt-1 text-body text-[var(--ink-secondary)]">
            Configure execution guardrails, Model Context Protocol (MCP) tool servers, and modular plugin skills.
          </p>

          <div
            role="tablist"
            aria-label="Settings sections"
            className="mt-5 flex flex-wrap items-center gap-2"
          >
            {tabs.map((t) => {
              const Icon = t.icon;
              const active = activeTab === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => onChangeTab(t.id)}
                  className={`flex items-center gap-2 rounded-ds-md border px-4 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                    active
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--ink)]'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  <span>{t.label}</span>
                  {typeof t.count === 'number' ? (
                    <span className="font-mono text-mono-sm opacity-80 tabular-nums">
                      · {t.count}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </div>
        </header>

        {/* TAB 1: GENERAL & GUARDRAILS */}
        {activeTab === 'general' ? (
          <div className="space-y-5">
            <UpdateRow u={update} />
            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-6 space-y-5">
              <div>
                <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                  Execution & Approval Policy
                </h2>
                <p className="text-label text-[var(--ink-muted)]">
                  Applied by default to all new sessions and delegated agent jobs.
                </p>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                {(
                  [
                    ['ask', 'Ask before commands', 'Pause and escalate shell commands to Panca'],
                    ['allow-tests', 'Auto-allow test suites', 'Permit go test / vitest automatically; ask for writes'],
                    ['read-only', 'Read-only inspection', 'Agents can inspect files and MCP metrics only'],
                  ] as [ApprovalPolicy, string, string][]
                ).map(([id, label, desc]) => (
                  <button
                    key={id}
                    type="button"
                    onClick={() =>
                      onChangeSettings({ ...settings, defaultPolicy: id })
                    }
                    className={`rounded-ds-md border p-4 text-left transition-colors ${
                      settings.defaultPolicy === id
                        ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                        : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)] hover:border-[var(--border-strong)]'
                    }`}
                  >
                    <div className="text-label font-semibold text-[var(--ink)]">
                      {label}
                    </div>
                    <div className="mt-1 text-label leading-4 text-[var(--ink-muted)]">
                      {desc}
                    </div>
                  </button>
                ))}
              </div>

              <div className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)] pt-2">
                <label className="flex cursor-pointer items-center justify-between py-4">
                  <div>
                    <div className="text-body font-medium text-[var(--ink)]">
                      Auto-save space memory
                    </div>
                    <div className="text-label text-[var(--ink-muted)]">
                      Agents record recurring engineering conventions once a goal merges
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.autoMemory}
                    onChange={(e) =>
                      onChangeSettings({ ...settings, autoMemory: e.target.checked })
                    }
                    className="h-4 w-4 accent-[var(--accent-bright)]"
                  />
                </label>

                <label className="flex cursor-pointer items-center justify-between py-4">
                  <div>
                    <div className="text-body font-medium text-[var(--ink)]">
                      Clean up git worktrees on merge
                    </div>
                    <div className="text-label text-[var(--ink-muted)]">
                      Prune `.factory/wt/*` checkouts automatically after squash-merge
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.autoCleanWorktrees}
                    onChange={(e) =>
                      onChangeSettings({
                        ...settings,
                        autoCleanWorktrees: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-[var(--accent-bright)]"
                  />
                </label>

                <div className="flex items-center justify-between py-4">
                  <div>
                    <div className="text-body font-medium text-[var(--ink)]">
                      Studio theme
                    </div>
                    <div className="text-label text-[var(--ink-muted)]">
                      Currently using {dark ? 'Dark' : 'Light'} mode
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={onToggleDark}
                    className="rounded-ds-md border border-[var(--border-subtle)] px-4 py-2 text-label font-medium text-[var(--ink)] hover:bg-[var(--surface-hover)]"
                  >
                    Switch to {dark ? 'Light' : 'Dark'}
                  </button>
                </div>
              </div>
            </section>

            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-6 space-y-4">
              <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                Hard-Stop Budgets & Daemon Runtime
              </h2>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Monthly spend hard-stop (USD)
                  </span>
                  <input
                    type="number"
                    min={50}
                    max={5000}
                    step={25}
                    value={settings.monthlySpendLimitUsd}
                    onChange={(e) =>
                      onChangeSettings({
                        ...settings,
                        monthlySpendLimitUsd: Number(e.target.value) || 500,
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Token budget per goal
                  </span>
                  <input
                    type="number"
                    min={20000}
                    max={500000}
                    step={10000}
                    value={settings.tokenBudget}
                    onChange={(e) =>
                      onChangeSettings({
                        ...settings,
                        tokenBudget: Number(e.target.value) || 80000,
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--ink-muted)]">
                    Daemon Tailscale endpoint
                  </span>
                  <input
                    type="text"
                    value={settings.daemonHost}
                    onChange={(e) =>
                      onChangeSettings({ ...settings, daemonHost: e.target.value })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>
            </section>
          </div>
        ) : null}

        {/* TAB 2: MCP CONNECTIONS */}
        {activeTab === 'mcp' ? (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                  Model Context Protocol (MCP) Servers
                </h2>
                <p className="text-label text-[var(--ink-muted)]">
                  Connect local stdio or remote SSE MCP servers so agents can query databases, telemetry, and issue trackers safely.
                </p>
              </div>
              <div className="flex items-center gap-2"><AddAppsButton agents={agents} />
              <button
                type="button"
                onClick={() => setAddingMcp((v) => !v)}
                className="flex items-center gap-2 rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] transition-colors hover:bg-[var(--accent-bright)] whitespace-nowrap dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
              >
                <Plus className="h-3.5 w-3.5" />
                Add MCP server
              </button></div>
            </div>

            {addingMcp ? (
              <form
                onSubmit={handleCreateMcp}
                className="rounded-ds-lg border border-[var(--accent)] bg-[var(--surface)] p-5 space-y-4"
              >
                <div className="font-display text-body font-semibold text-[var(--ink)]">
                  Register new MCP connection
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <label className="space-y-1 sm:col-span-2">
                    <span className="text-label text-[var(--ink-muted)]">Server name</span>
                    <input
                      type="text"
                      required
                      value={mcpName}
                      onChange={(e) => setMcpName(e.target.value)}
                      placeholder="e.g. Sentry Error Tracking"
                      className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-label text-[var(--ink-muted)]">Transport</span>
                    <select
                      value={mcpTransport}
                      onChange={(e) => setMcpTransport(e.target.value as 'stdio' | 'sse')}
                      className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    >
                      <option value="sse">SSE / Streamable HTTP</option>
                      <option value="stdio">Local stdio command</option>
                    </select>
                  </label>
                </div>

                <label className="block space-y-1">
                  <span className="text-label text-[var(--ink-muted)]">
                    {mcpTransport === 'sse' ? 'Endpoint URL' : 'Shell command'}
                  </span>
                  <input
                    type="text"
                    required
                    value={mcpEndpoint}
                    onChange={(e) => setMcpEndpoint(e.target.value)}
                    placeholder={
                      mcpTransport === 'sse'
                        ? 'https://mcp.sentry.dev/sse'
                        : 'npx -y @modelcontextprotocol/server-filesystem ~/code'
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="block space-y-1">
                  <span className="text-label text-[var(--ink-muted)]">Description</span>
                  <input
                    type="text"
                    value={mcpDesc}
                    onChange={(e) => setMcpDesc(e.target.value)}
                    placeholder="What tools or resources does this MCP server provide?"
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <div className="flex justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => setAddingMcp(false)}
                    className="rounded-ds-md px-3 py-2 text-label text-[var(--ink-muted)] hover:text-[var(--ink)]"
                  >
                    Cancel
                  </button>
                  <button
                    type="submit"
                    className="rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] hover:bg-[var(--accent-bright)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]"
                  >
                    Connect server
                  </button>
                </div>
              </form>
            ) : null}

            <FoundInHarnesses
              kind="mcp"
              studioIds={mcpServers.map(({ id }) => id)}
              outcomes={sourceOutcomes}
              onOutcome={handleSourceOutcome}
              onImport={handleImport}
            />

            <div className="space-y-3">
              {mcpServers.map((srv) => {
                const isTesting = testingId === srv.id;
                return (
                  <div
                    key={srv.id}
                    className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-4">
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex flex-wrap items-center gap-3">
                          <span className="font-display text-body font-semibold text-[var(--ink)]">
                            {srv.name}
                          </span>
                          <span className="font-mono text-mono-sm uppercase text-[var(--ink-muted)]">
                            {srv.transport}
                          </span>
                          <span aria-hidden="true" className="text-[var(--border-strong)]">
                            ·
                          </span>
                          <span
                            className={`text-label font-medium ${
                              !srv.enabled
                                ? 'text-[var(--ink-muted)]'
                                : srv.status === 'connected'
                                  ? 'text-[var(--ok)]'
                                  : 'text-[var(--err)]'
                            }`}
                          >
                            {!srv.enabled
                              ? 'Paused'
                              : srv.status === 'connected'
                                ? `Connected · ${srv.latencyMs} ms`
                                : 'Connection error'}
                          </span>
                        </div>
                        <p className="text-label text-[var(--ink-secondary)]">
                          {srv.description}
                        </p>
                        <div className="pt-1 font-mono text-mono-sm text-[var(--ink-muted)] truncate">
                          {srv.endpoint}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2">
                        <button
                          type="button"
                          onClick={() => handleTestMcp(srv)}
                          disabled={isTesting}
                          className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] whitespace-nowrap"
                        >
                          {isTesting ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" />
                          ) : (
                            <RefreshCw className="h-3.5 w-3.5" />
                          )}
                          Test
                        </button>

                        <button
                          type="button"
                          onClick={() => onToggleMcp(srv.id)}
                          className={`rounded-ds-md border px-3 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                            srv.enabled
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'
                          }`}
                        >
                          {srv.enabled ? 'Enabled' : 'Disabled'}
                        </button>

                        <button
                          type="button"
                          onClick={() => onDeleteMcp(srv.id)}
                          aria-label={`Remove ${srv.name}`}
                          className="rounded-ds-md p-2 text-[var(--ink-muted)] hover:bg-[var(--err-soft)] hover:text-[var(--err)]"
                        >
                          <Trash2 className="h-4 w-4" />
                        </button>
                      </div>
                    </div>

                    <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-[var(--border-subtle)] pt-3 text-label text-[var(--ink-muted)]">
                      <span className="font-medium text-[var(--ink-secondary)]">
                        Exposed tools:
                      </span>
                      {srv.tools.map((tool) => (
                        <span key={tool} className="font-mono text-[var(--ink-muted)]">
                          {tool}
                        </span>
                      ))}
                    </div>
                    <ServerScope server={srv} agents={agents} onChange={onUpdateMcp} />
                  </div>
                );
              })}
            </div>
          </div>
        ) : null}

        {/* TAB 3: PLUGIN SKILLS */}
        {activeTab === 'skills' ? (
          <div className="space-y-4">
            <FoundInHarnesses
              kind="skill"
              studioIds={skills.map(({ id }) => id)}
              outcomes={sourceOutcomes}
              onOutcome={handleSourceOutcome}
              onImport={handleImport}
            />
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                  Plugin Skills Registry
                </h2>
                <p className="text-label text-[var(--ink-muted)]">
                  Reusable capability modules that survive engine swaps. Assign skills to specific agents below.
                </p>
              </div>
              <button
                type="button"
                onClick={() => setAddingSkill((v) => !v)}
                className="flex items-center gap-2 rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] transition-colors hover:bg-[var(--accent-bright)] whitespace-nowrap dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
              >
                <Plus className="h-3.5 w-3.5" />
                Install / create skill
              </button>
            </div>

            {addingSkill ? (
              <form
                onSubmit={handleCreateSkill}
                className="rounded-ds-lg border border-[var(--accent)] bg-[var(--surface)] p-5 space-y-4"
              >
                <div className="font-display text-body font-semibold text-[var(--ink)]">
                  Install or author a plugin skill
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <label className="space-y-1 sm:col-span-2">
                    <span className="text-label text-[var(--ink-muted)]">Skill name</span>
                    <input
                      type="text"
                      required
                      value={skillName}
                      onChange={(e) => setSkillName(e.target.value)}
                      placeholder="e.g. Terraform Plan Diff Checker"
                      className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-label text-[var(--ink-muted)]">Category</span>
                    <select
                      value={skillCategory}
                      onChange={(e) =>
                        setSkillCategory(e.target.value as PluginSkill['category'])
                      }
                      className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    >
                      {(['Testing', 'Security', 'Git & PR', 'Observability', 'Docs', 'Database'] as const).map(
                        (cat) => (
                          <option key={cat} value={cat}>
                            {cat}
                          </option>
                        )
                      )}
                    </select>
                  </label>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="space-y-1">
                    <span className="text-label text-[var(--ink-muted)]">Trigger rule</span>
                    <input
                      type="text"
                      value={skillTrigger}
                      onChange={(e) => setSkillTrigger(e.target.value)}
                      placeholder="e.g. When infra/*.tf changes"
                      className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>

                  <label className="flex cursor-pointer items-center gap-2 pt-5 text-label text-[var(--ink)]">
                    <input
                      type="checkbox"
                      checked={skillApproval}
                      onChange={(e) => setSkillApproval(e.target.checked)}
                      className="h-4 w-4 accent-[var(--accent-bright)]"
                    />
                    Require human approval before execution
                  </label>
                </div>

                <label className="block space-y-1">
                  <span className="text-label text-[var(--ink-muted)]">Description</span>
                  <input
                    type="text"
                    value={skillDesc}
                    onChange={(e) => setSkillDesc(e.target.value)}
                    placeholder="Instructions and invariants this skill enforces…"
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <div className="flex justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => setAddingSkill(false)}
                    className="rounded-ds-md px-3 py-2 text-label text-[var(--ink-muted)]"
                  >
                    Cancel
                  </button>
                  <button
                    type="submit"
                    className="rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] hover:bg-[var(--accent-bright)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)]"
                  >
                    Install skill
                  </button>
                </div>
              </form>
            ) : null}

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              {skills.map((sk) => (
                <section
                  key={sk.id}
                  className="flex flex-col justify-between rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5"
                >
                  <div className="space-y-3">
                    <div className="flex items-start justify-between gap-3">
                      <div>
                        <h3 className="font-display text-body font-semibold text-[var(--ink)]">
                          {sk.name}
                        </h3>
                        <div className="mt-1 text-label text-[var(--ink-muted)]">
                          {sk.category} · v{sk.version} ·{' '}
                          {sk.requiresApproval ? 'Asks approval' : 'Auto-runs'}
                        </div>
                      </div>

                      <button
                        type="button"
                        onClick={() => onToggleSkill(sk.id)}
                        className={`rounded-ds-md border px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                          sk.enabled
                            ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                            : 'border-[var(--border-subtle)] text-[var(--ink-muted)]'
                        }`}
                      >
                        {sk.enabled ? 'Enabled' : 'Disabled'}
                      </button>
                    </div>

                    <p className="text-label leading-5 text-[var(--ink-secondary)]">
                      {sk.description}
                    </p>

                    {sk.source ? <p className="text-label text-[var(--ink-muted)]">Source: {sk.source}</p> : null}
                    <div className="text-label text-[var(--ink-muted)]">
                      Trigger:{' '}
                      <span className="font-mono text-[var(--ink-secondary)]">
                        {sk.trigger}
                      </span>
                    </div>
                  </div>

                  <div className="mt-4 space-y-2 border-t border-[var(--border-subtle)] pt-3">
                    <div className="text-label text-[var(--ink-muted)]">
                      Assigned agents
                    </div>
                    <div className="flex flex-wrap gap-2">
                      {agents.map((ag) => {
                        const assigned = sk.assignedAgentIds.includes(ag.id);
                        return (
                          <button
                            key={ag.id}
                            type="button"
                            onClick={() => onToggleSkillAgent(sk.id, ag.id)}
                            className={`flex items-center gap-1 rounded-ds-sm border px-2 py-1 text-label transition-colors ${
                              assigned
                                ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                                : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'
                            }`}
                          >
                            {assigned ? <Check className="h-3 w-3" /> : null}
                            {ag.name}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </section>
              ))}
            </div>
          </div>
        ) : null}
      </div>
    </main>
  );
}
