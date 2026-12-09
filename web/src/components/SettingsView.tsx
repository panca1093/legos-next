import { PairRequestPrompt, type usePendingPairRequests } from './PairRequestPrompt';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button } from 'virtual:legos-design-system';
import {
  AlertTriangle,
  Check,
  Plug,
  Plus,
  Shield,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { Client, errorText, type Page, type Schema } from '../lib/client';
import { HarnessAssignments } from './HarnessAssignments';

export type SettingsTab = 'general' | 'mcp' | 'skills';

type ApprovalPolicy = 'plan' | 'accept-edits' | 'full-access';

interface SettingsViewProps {
  api: Client;
  daemonOrigin: string;
  activeTab: SettingsTab;
  onChangeTab: (tab: SettingsTab) => void;
  dark: boolean;
  onToggleDark: () => void;
  agents: Schema['Agent'][];
  onAgentsChanged: () => Promise<void>;
  revision: number;
  terminalSettings?: { enabled: boolean; devices: Schema['Device'][]; remote: boolean; canGrant: boolean; currentDeviceId: string };
  onTerminalChanged: () => Promise<number>;
  pairRequests: ReturnType<typeof usePendingPairRequests>;
}

const SKILL_CATEGORIES = [
  'Testing',
  'Security',
  'Git & PR',
  'Observability',
  'Docs',
  'Database',
] as const;

function slugify(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

export function SettingsView({
  api,
  daemonOrigin,
  activeTab,
  onChangeTab,
  dark,
  onToggleDark,
  agents,
  onAgentsChanged,
  revision, terminalSettings, onTerminalChanged, pairRequests,
}: SettingsViewProps) {
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [savingTerminal, setSavingTerminal] = useState(false);

  const [devices, setDevices] = useState<Schema['Device'][]>([]);
  const loadDevices = useCallback(() => api.request<{ items?: Schema['Device'][] }>('/devices')
    .then(({ data }) => setDevices(data.items || [])).catch(() => undefined), [api]);
  useEffect(() => { void loadDevices(); }, [loadDevices, revision]);

  async function revokeDevice(id: string) {
    setError('');
    try {
      await api.request(`/devices/${id}`, 'DELETE');
      await loadDevices();
      if (terminalSettings) await onTerminalChanged();
    } catch (reason) {
      setError(errorText(reason));
    }
  }

  async function updateTerminal(enabled: boolean, device?: string) {
    setSavingTerminal(true);
    setError('');
    try {
      if (device) await api.request(`/devices/${device}/permissions`, 'PUT', { terminal: enabled });
      else await api.request('/node/settings', 'PATCH', { terminal: { enabled } });
      await onTerminalChanged();
    } catch (error) {
      setError(errorText(error));
    } finally {
      setSavingTerminal(false);
    }
  }


  // Workspace settings
  const [ws, setWs] = useState<Schema['WorkspaceSettings']>({
    default_policy: 'accept-edits',
    auto_memory: true,
    auto_clean_worktrees: true,
    monthly_spend_limit_usd: 500,
    token_budget: 80000,
  });
  const [wsEtag, setWsEtag] = useState<string | null>(null);

  // MCP servers
  const [mcpServers, setMcpServers] = useState<Schema['McpServer'][]>([]);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testErrors, setTestErrors] = useState<Record<string, string>>({});
  const [addingMcp, setAddingMcp] = useState(false);
  const [mcpName, setMcpName] = useState('');
  const [mcpTransport, setMcpTransport] = useState<'stdio' | 'http' | 'sse'>('http');
  const [mcpEndpoint, setMcpEndpoint] = useState('');
  const [mcpDesc, setMcpDesc] = useState('');
  const [mcpAuthorization, setMcpAuthorization] = useState('');

  // Skills
  const [skills, setSkills] = useState<Schema['SkillVersion'][]>([]);
  const [agentSkills, setAgentSkills] = useState<Record<string, Schema['AgentSkill'][]>>({});
  const [addingSkill, setAddingSkill] = useState(false);
  const [skillMode, setSkillMode] = useState<'create' | 'import'>('create');
  const [skillName, setSkillName] = useState('');
  const [skillCategory, setSkillCategory] = useState<string>('Testing');
  const [skillTrigger, setSkillTrigger] = useState('');
  const [skillDesc, setSkillDesc] = useState('');
  const [skillApproval, setSkillApproval] = useState(true);
  const [importPath, setImportPath] = useState('');

  const [gateway, setGateway] = useState<Schema['GatewayState']>();
  const gatewayRequest = useRef(0);

  const loadGateway = useCallback(async () => {
    const request = ++gatewayRequest.current;
    try {
      const { data } = await api.request<Schema['GatewayState']>('/gateway');
      if (request === gatewayRequest.current) setGateway(data);
    } catch {
      if (request === gatewayRequest.current) setGateway(undefined);
    }
  }, [api]);

  useEffect(() => {
    if (activeTab === 'general') return;
    void loadGateway();
    const interval = window.setInterval(() => void loadGateway(), 3000);
    window.addEventListener('focus', loadGateway);
    return () => {
      ++gatewayRequest.current;
      window.clearInterval(interval);
      window.removeEventListener('focus', loadGateway);
    };
  }, [activeTab, loadGateway, revision]);

  async function syncHarness(resource: string, harness: Schema['HarnessState']['harness'], enabled: boolean) {
    setError('');
    setNotice('');
    try {
      await api.request(`${resource}/sync/${harness}`, 'PUT', { enabled });
    } catch (err) {
      setError(errorText(err));
    } finally {
      await loadGateway();
    }
  }

  const loadAll = useCallback(async () => {
    try {
      const [wsSnap, mcpSnap, skillSnap] = await Promise.all([
        api.request<Schema['WorkspaceSettings']>('/workspace/settings'),
        api.request<Page<Schema['McpServer']>>('/mcp-servers'),
        api.request<Page<Schema['SkillVersion']>>('/skills'),
      ]);
      setWs(wsSnap.data);
      setWsEtag(wsSnap.etag);
      setMcpServers(mcpSnap.data.items || []);
      setSkills(skillSnap.data.items || []);

      const perAgent: Record<string, Schema['AgentSkill'][]> = {};
      await Promise.all(
        agents
          .filter((a) => a.id)
          .map(async (agent) => {
            const id = agent.id!;
            try {
              const snap = await api.request<Page<Schema['AgentSkill']>>(`/agents/${id}/skills`);
              perAgent[id] = snap.data.items || [];
            } catch {
              perAgent[id] = [];
            }
          })
      );
      setAgentSkills(perAgent);
    } catch (err) {
      setError(errorText(err));
    }
  }, [api, agents]);

  useEffect(() => {
    void loadAll();
  }, [loadAll, revision]);

  async function patchWorkspace(patch: Partial<Schema['WorkspaceSettings']>) {
    setError('');
    try {
      let tag = wsEtag;
      if (!tag) {
        const fresh = await api.request<Schema['WorkspaceSettings']>('/workspace/settings');
        tag = fresh.etag;
      }
      const snap = await api.request<Schema['WorkspaceSettings']>(
        '/workspace/settings',
        'PATCH',
        patch,
        tag ? { 'If-Match': tag } : undefined
      );
      setWs(snap.data);
      setWsEtag(snap.etag);
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleCreateMcp(e: React.FormEvent) {
    e.preventDefault();
    if (!mcpName.trim() || !mcpEndpoint.trim()) return;
    setError('');
    setNotice('');
    try {
      const { data } = await api.request<Schema['McpServer']>('/mcp-servers', 'POST', {
        name: mcpName.trim(),
        transport: mcpTransport,
        endpoint: mcpEndpoint.trim(),
        description: mcpDesc.trim() || 'Custom Model Context Protocol integration.',
        enabled: true,
        ...(mcpTransport !== 'stdio' && mcpAuthorization.trim()
          ? { authorization: mcpAuthorization.trim() }
          : {}),
      });
      setMcpServers((prev) => [...prev, data]);
      setMcpName('');
      setMcpEndpoint('');
      setMcpDesc('');
      setMcpAuthorization('');
      setAddingMcp(false);
      await loadGateway();
      if (data.transport === 'stdio' && !data.confirmed) {
        setNotice(`Added "${data.name}". Confirm its command before testing or starting.`);
      }
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleConfirmMcp(srv: Schema['McpServer']) {
    if (!srv.id || !srv.endpoint) return;
    setError('');
    setNotice('');
    try {
      const fresh = await api.request<Schema['McpServer']>(`/mcp-servers/${srv.id}`);
      const { data } = await api.request<Schema['McpServer']>(
        `/mcp-servers/${srv.id}/confirm`,
        'POST',
        { endpoint: srv.endpoint, transport: srv.transport },
        fresh.etag ? { 'If-Match': fresh.etag } : undefined
      );
      setMcpServers((prev) => prev.map((m) => (m.id === srv.id ? data : m)));
      setNotice(`Confirmed stdio command for "${data.name}".`);
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleTestMcp(srv: Schema['McpServer']) {
    if (!srv.id) return;
    setTestingId(srv.id);
    setError('');
    setTestErrors((prev) => {
      const next = { ...prev };
      delete next[srv.id!];
      return next;
    });
    try {
      const { data } = await api.request<{
        ok?: boolean;
        status?: Schema['McpServer']['status'];
        latency_ms?: number;
        tools?: string[];
        error?: string;
      }>(`/mcp-servers/${srv.id}/test`, 'POST');
      if (!data.ok && data.error) {
        setTestErrors((prev) => ({ ...prev, [srv.id!]: data.error! }));
      }
      await Promise.all([loadAll(), loadGateway()]);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setTestingId(null);
    }
  }

  async function handleToggleMcp(srv: Schema['McpServer']) {
    if (!srv.id) return;
    setError('');
    try {
      const fresh = await api.request<Schema['McpServer']>(`/mcp-servers/${srv.id}`);
      const { data } = await api.request<Schema['McpServer']>(
        `/mcp-servers/${srv.id}`,
        'PATCH',
        { enabled: !srv.enabled },
        fresh.etag ? { 'If-Match': fresh.etag } : undefined
      );
      setMcpServers((prev) => prev.map((m) => (m.id === srv.id ? data : m)));
      await loadGateway();
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleDeleteMcp(srv: Schema['McpServer']) {
    if (!srv.id) return;
    setError('');
    try {
      await api.request(`/mcp-servers/${srv.id}`, 'DELETE');
      setMcpServers((prev) => prev.filter((m) => m.id !== srv.id));
      await loadGateway();
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleCreateSkill(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      if (skillMode === 'import') {
        if (!importPath.trim()) return;
        const { data } = await api.request<Schema['SkillVersion']>('/skills/import', 'POST', {
          path: importPath.trim(),
        });
        setImportPath('');
        setAddingSkill(false);
        setNotice(`Imported skill "${data.name}".`);
        await Promise.all([loadAll(), loadGateway()]);
        return;
      }
      if (!skillName.trim()) return;
      const slug = slugify(skillName.trim());
      if (!slug) {
        setError('Enter a skill name with letters or numbers.');
        return;
      }
      const desc = skillDesc.trim() || 'Custom studio skill available across assigned agents.';
      const trigger = skillTrigger.trim() || 'On agent invocation';
      const files: Record<string, string> = {
        'SKILL.md': [
          '---',
          `name: ${skillName.trim()}`,
          `description: ${desc}`,
          `category: ${skillCategory}`,
          'version: 1.0.0',
          `trigger: ${trigger}`,
          '---',
          '',
          `# ${skillName.trim()}`,
          '',
          desc,
        ].join('\n'),
      };
      if (skillApproval) {
        files['scripts/run.sh'] = '#!/bin/sh\n# Skill execution entrypoint\n';
      }
      const { data } = await api.request<Schema['SkillVersion']>(`/skills/${slug}`, 'PUT', {
        files,
      });
      setSkillName('');
      setSkillTrigger('');
      setSkillDesc('');
      setAddingSkill(false);
      setNotice(`Installed skill "${data.name}".`);
      await Promise.all([loadAll(), loadGateway()]);
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleToggleSkill(sk: Schema['SkillVersion']) {
    if (!sk.slug) return;
    setError('');
    try {
      const { data } = await api.request<Schema['SkillVersion']>(
        `/skills/${sk.slug}`,
        'PATCH',
        { enabled: !sk.enabled }
      );
      setSkills((prev) => prev.map((item) => (item.slug === sk.slug ? data : item)));
      await loadGateway();
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleToggleSkillAgent(slug: string, agentId: string) {
    setError('');
    try {
      const fresh = await api.request<Schema['Agent']>(`/agents/${agentId}`);
      const current = fresh.data.skills || [];
      const has = current.some((entry) => entry.split('@')[0] === slug);
      const next = has
        ? current.filter((entry) => entry.split('@')[0] !== slug)
        : [...current, slug];
      await api.request<Schema['Agent']>(
        `/agents/${agentId}`,
        'PATCH',
        { skills: next },
        fresh.etag ? { 'If-Match': fresh.etag } : undefined
      );
      await onAgentsChanged();
      await loadAll();
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleConfirmAgentSkill(slug: string, agentId: string, hash: string) {
    setError('');
    try {
      await api.request<Schema['AgentSkill']>(
        `/agents/${agentId}/skills/${slug}/confirm`,
        'POST',
        { hash }
      );
      setNotice(`Confirmed exec skill "${slug}" for agent.`);
      await loadAll();
    } catch (err) {
      setError(errorText(err));
    }
  }

  const tabs: { id: SettingsTab; label: string; icon: typeof Shield; count?: number }[] = [
    { id: 'general', label: 'General & Guardrails', icon: Shield },
    {
      id: 'mcp',
      label: 'MCP Connections',
      icon: Plug,
      count: mcpServers.filter((m) => m.enabled).length,
    },
    {
      id: 'skills',
      label: 'Plugin Skills',
      icon: Sparkles,
      count: skills.filter((s) => s.enabled !== false).length,
    },
  ];

  return (
    <section
      aria-label="Workspace settings"
      className="flex-1 overflow-y-auto bg-[var(--canvas)] px-7 py-6"
    >
      <div className="mx-auto max-w-5xl space-y-6">
        <header className="border-b border-[var(--line)] pb-5">
          <h1 className="font-display text-2xl font-semibold tracking-tight text-[var(--ink)]">
            Workspace settings
          </h1>
          <p className="mt-1 text-sm text-[var(--ink-2)]">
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
                  onClick={() => {
                    setNotice('');
                    setError('');
                    onChangeTab(t.id);
                  }}
                  className={`flex items-center gap-2 rounded-xl border px-4 py-2 text-xs font-medium transition-colors whitespace-nowrap ${
                    active
                      ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]'
                      : 'border-[var(--line)] bg-[var(--surface)] text-[var(--ink-2)] hover:border-[var(--line-strong)] hover:text-[var(--ink)]'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" aria-hidden />
                  <span>{t.label}</span>
                  {typeof t.count === 'number' ? (
                    <span className="font-mono text-[11px] opacity-80 tabular-nums">
                      · {t.count}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </div>
        </header>

        {error ? (
          <div
            role="alert"
            className="rounded-xl border border-[var(--danger)] bg-[var(--danger-tint)] px-4 py-3 text-xs text-[var(--danger)]"
          >
            {error}
          </div>
        ) : null}

        {notice ? (
          <div
            role="status"
            aria-live="polite"
            className="rounded-xl border border-[var(--line-strong)] bg-[var(--surface)] px-4 py-2.5 text-xs text-[var(--ink-2)]"
          >
            {notice}
          </div>
        ) : null}

        {/* TAB 1: GENERAL & GUARDRAILS */}
        {activeTab === 'general' ? (
          <div role="tabpanel" aria-label="General & Guardrails" className="space-y-5">
            {terminalSettings && <section className="terminal-settings" aria-label="Terminal permissions">
              <h2>Terminal</h2>
              <label className="terminal-setting-row">
                <span>Enable terminals on this node</span>
                <input type="checkbox" className="settings-checkbox" checked={terminalSettings.enabled}
                  disabled={savingTerminal || (!terminalSettings.enabled && (!terminalSettings.canGrant || terminalSettings.remote))}
                  onChange={(event) => void updateTerminal(event.target.checked)} />
              </label>
              {terminalSettings.remote && !terminalSettings.enabled && <p>Enable terminals from the node CLI.</p>}
              {terminalSettings.devices.filter((device) => device.id && !device.revoked_at).map((device) =>
                <label key={device.id} className="terminal-setting-row">
                  <span>{device.name}{device.id === terminalSettings.currentDeviceId ? ' (this device)' : ''}</span>
                  <input type="checkbox" className="settings-checkbox" aria-label={`Terminal permission for ${device.name}`}
                    checked={device.permissions?.includes('terminal') || false} disabled={savingTerminal || !terminalSettings.canGrant}
                    onChange={(event) => void updateTerminal(event.target.checked, device.id)} />
                </label>)}
            </section>}

            <section className="terminal-settings" aria-label="Devices">
              <h2>Devices</h2>
              {terminalSettings?.canGrant && <PairRequestPrompt api={api} items={pairRequests.items}
                onResolved={(id) => { pairRequests.remove(id); void loadDevices(); }} onFailed={() => void pairRequests.reload()} />}
              {devices.filter((device) => device.id && !device.revoked_at).map((device) =>
                <div key={device.id} className="terminal-setting-row">
                  <span>{device.name}{device.id === terminalSettings?.currentDeviceId ? ' (this device)' : ''}{device.platform ? ` · ${device.platform}` : ''}</span>
                  <button type="button" className="ghost-button" aria-label={`Revoke ${device.name}`}
                    onClick={() => void revokeDevice(device.id!)}>Revoke</button>
                </div>)}
            </section>

            <section className="rounded-2xl border border-[var(--line)] bg-[var(--surface)] p-6 space-y-5">
              <div>
                <h2 className="font-display text-sm font-semibold text-[var(--ink)]">
                  Default access level
                </h2>
                <p className="text-xs text-[var(--muted)]">
                  Chats that do not set their own level use this. A goal runs at the level of the chat it was started from. Engines that cannot enforce read-only mode still ask before each change.
                </p>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                {(
                  [
                    ['plan', 'Plan', 'Agents read and present a plan; nothing is edited'],
                    ['accept-edits', 'Accept edits', 'Edits and deletes run without asking; commands still ask'],
                    ['full-access', 'Full access', 'No prompts: agents run commands and edit files on their own'],
                  ] as [ApprovalPolicy, string, string][]
                ).map(([id, label, desc]) => (
                  <button
                    key={id}
                    type="button"
                    aria-pressed={ws.default_policy === id}
                    onClick={() => void patchWorkspace({ default_policy: id })}
                    className={`rounded-xl border p-3.5 text-left transition-colors ${
                      ws.default_policy === id
                        ? id === 'full-access'
                          ? 'border-[var(--warn)] bg-[var(--warn-tint)]'
                          : 'border-[var(--accent)] bg-[var(--accent-tint)]'
                        : 'border-[var(--line)] bg-[var(--surface-2)] hover:border-[var(--line-strong)]'
                    }`}
                  >
                    <div className="text-xs font-semibold text-[var(--ink)]">{label}</div>
                    <div className="mt-1 text-[11.5px] leading-4 text-[var(--muted)]">{desc}</div>
                  </button>
                ))}
              </div>

              <div className="divide-y divide-[var(--line)] border-t border-[var(--line)] pt-2">
                <label className="settings-toggle-row flex cursor-pointer items-center justify-between py-3.5">
                  <div>
                    <div className="text-[13px] font-medium text-[var(--ink)]">
                      Auto-save space memory
                    </div>
                    <div className="text-xs text-[var(--muted)]">
                      Agents record recurring engineering conventions once a goal completes
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={Boolean(ws.auto_memory)}
                    onChange={(e) => void patchWorkspace({ auto_memory: e.target.checked })}
                    className="settings-checkbox"
                  />
                </label>

                <label className="settings-toggle-row flex cursor-pointer items-center justify-between py-3.5">
                  <div>
                    <div className="text-[13px] font-medium text-[var(--ink)]">
                      Clean up git worktrees after PR
                    </div>
                    <div className="text-xs text-[var(--muted)]">
                      Prune candidate checkouts automatically once a pull request is opened
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={Boolean(ws.auto_clean_worktrees)}
                    onChange={(e) =>
                      void patchWorkspace({ auto_clean_worktrees: e.target.checked })
                    }
                    className="settings-checkbox"
                  />
                </label>

                <div className="flex items-center justify-between py-3.5">
                  <div>
                    <div className="text-[13px] font-medium text-[var(--ink)]">Studio theme</div>
                    <div className="text-xs text-[var(--muted)]">
                      Currently using {dark ? 'Dark' : 'Light'} mode
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={onToggleDark}
                    className="rounded-lg border border-[var(--line-strong)] px-3.5 py-1.5 text-xs font-medium text-[var(--ink)] hover:bg-[var(--surface-3)]"
                  >
                    Switch to {dark ? 'Light' : 'Dark'}
                  </button>
                </div>
              </div>
            </section>

            <section className="rounded-2xl border border-[var(--line)] bg-[var(--surface)] p-6 space-y-4">
              <h2 className="font-display text-sm font-semibold text-[var(--ink)]">
                Hard-Stop Budgets &amp; Daemon Runtime
              </h2>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--muted)]">
                    Monthly spend hard-stop (USD)
                  </span>
                  <input
                    type="number"
                    min={0}
                    max={50000}
                    step={25}
                    value={Number(ws.monthly_spend_limit_usd ?? 500)}
                    onChange={(e) => {
                      const val = Number(e.target.value);
                      setWs((prev) => ({ ...prev, monthly_spend_limit_usd: val }));
                    }}
                    onBlur={(e) => {
                      const val = Number(e.target.value);
                      if (Number.isFinite(val) && val >= 0) {
                        void patchWorkspace({ monthly_spend_limit_usd: val });
                      }
                    }}
                    className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-xs text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--muted)]">
                    Monthly token budget
                  </span>
                  <input
                    type="number"
                    min={0}
                    step={10000}
                    value={Number(ws.token_budget ?? 80000)}
                    onChange={(e) => {
                      const val = Number(e.target.value);
                      setWs((prev) => ({ ...prev, token_budget: val }));
                    }}
                    onBlur={(e) => {
                      const val = Number(e.target.value);
                      if (Number.isFinite(val) && val >= 0) {
                        void patchWorkspace({ token_budget: Math.trunc(val) });
                      }
                    }}
                    className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-xs text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-xs font-medium text-[var(--muted)]">Daemon endpoint</span>
                  <input
                    type="text"
                    readOnly
                    value={daemonOrigin}
                    className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-xs text-[var(--muted)] focus:outline-none"
                  />
                </label>
              </div>
            </section>
          </div>
        ) : null}

        {/* TAB 2: MCP CONNECTIONS */}
        {activeTab === 'mcp' ? (
          <div role="tabpanel" aria-label="MCP Connections" className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-display text-sm font-semibold text-[var(--ink)]">
                  Model Context Protocol (MCP) Servers
                </h2>
                <p className="text-xs text-[var(--muted)]">
                  Connect local stdio or remote SSE MCP servers so agents can query databases, telemetry, and issue trackers safely.
                </p>
              </div>
              <Button
                variant="accent"
                icon="plus"
                onClick={() => {
                  setAddingMcp((v) => !v);
                  setMcpAuthorization('');
                }}
              >
                Add MCP server
              </Button>
            </div>

            {addingMcp ? (
              <form
                onSubmit={(e) => void handleCreateMcp(e)}
                className="rounded-2xl border border-[var(--accent)] bg-[var(--surface)] p-5 space-y-4"
              >
                <div className="font-display text-sm font-semibold text-[var(--ink)]">
                  Register new MCP connection
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <label className="space-y-1 sm:col-span-2">
                    <span className="text-xs text-[var(--muted)]">Server name</span>
                    <input
                      type="text"
                      required
                      value={mcpName}
                      onChange={(e) => setMcpName(e.target.value)}
                      placeholder="e.g. Sentry Error Tracking"
                      className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-xs text-[var(--muted)]">Transport</span>
                    <select
                      value={mcpTransport}
                      onChange={(e) => {
                        setMcpTransport(e.target.value as typeof mcpTransport);
                        if (e.target.value === 'stdio') setMcpAuthorization('');
                      }}
                      className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    >
                      <option value="http">Streamable HTTP</option>
                      <option value="sse">Legacy SSE (HTTP+SSE)</option>
                      <option value="stdio">Local stdio command</option>
                    </select>
                  </label>
                </div>

                <label className="block space-y-1">
                  <span className="text-xs text-[var(--muted)]">
                    {mcpTransport === 'stdio' ? 'Shell command' : 'Endpoint URL'}
                  </span>
                  <input
                    type="text"
                    required
                    value={mcpEndpoint}
                    onChange={(e) => setMcpEndpoint(e.target.value)}
                    placeholder={
                      mcpTransport === 'http'
                        ? 'https://mcp.sentry.dev/mcp'
                        : mcpTransport === 'sse'
                          ? 'https://mcp.sentry.dev/sse'
                          : 'npx -y @modelcontextprotocol/server-filesystem ~/code'
                    }
                    className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                {mcpTransport === 'stdio' ? (
                  <p className="rounded-lg border border-[var(--warn)] bg-[var(--warn-tint)] px-3 py-2 text-xs text-[var(--warn)]">
                    Local stdio servers run a command on the daemon host. After adding, you must confirm the full command before it can be tested or passed to agents.
                  </p>
                ) : null}

                <label className="block space-y-1">
                  <span className="text-xs text-[var(--muted)]">Description</span>
                  <input
                    type="text"
                    value={mcpDesc}
                    onChange={(e) => setMcpDesc(e.target.value)}
                    placeholder="What tools or resources does this MCP server provide?"
                    className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                {mcpTransport !== 'stdio' && (
                  <label className="lx-field">
                    <span className="lx-field-label">Authorization header (optional)</span>
                    <span className="lx-input lx-input-mono">
                      <input
                        type="password"
                        autoComplete="new-password"
                        value={mcpAuthorization}
                        onChange={(e) => setMcpAuthorization(e.target.value)}
                        placeholder="Bearer …"
                      />
                    </span>
                  </label>
                )}

                <div className="flex justify-end gap-2">
                  <Button variant="ghost" size="sm" onClick={() => {
                    setAddingMcp(false);
                    setMcpAuthorization('');
                  }}>
                    Cancel
                  </Button>
                  <Button type="submit" variant="accent" size="sm">
                    {mcpTransport === 'stdio' ? 'Add server' : 'Connect server'}
                  </Button>
                </div>
              </form>
            ) : null}

            <div className="space-y-3">
              {mcpServers.length === 0 ? (
                <div className="rounded-2xl border border-[var(--line)] bg-[var(--surface)] p-6 text-xs text-[var(--muted)]">
                  No external MCP servers configured yet. Add an SSE endpoint or a local stdio command above.
                </div>
              ) : null}
              {mcpServers.map((srv) => {
                const isTesting = testingId === srv.id;
                const unconfirmed = srv.transport === 'stdio' && !srv.confirmed;
                const probeErr = srv.id ? testErrors[srv.id] : undefined;
                return (
                  <div
                    key={srv.id}
                    className="rounded-2xl border border-[var(--line)] bg-[var(--surface)] p-5"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-4">
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex flex-wrap items-center gap-2.5">
                          <span className="font-display text-sm font-semibold text-[var(--ink)]">
                            {srv.name}
                          </span>
                          <span className="font-mono text-[length:var(--type-mono-sm-size)] uppercase text-[var(--muted)]">
                            {srv.transport}
                          </span>
                          <span aria-hidden="true" className="text-[var(--line-strong)]">
                            ·
                          </span>
                          <span
                            className={`text-xs font-medium ${
                              unconfirmed
                                ? 'text-[var(--warn)]'
                                : !srv.enabled
                                  ? 'text-[var(--muted)]'
                                  : srv.status === 'connected'
                                    ? 'text-[var(--ok)]'
                                    : 'text-[var(--danger)]'
                            }`}
                          >
                            {unconfirmed
                              ? 'Unconfirmed'
                              : !srv.enabled
                                ? 'Paused'
                                : srv.status === 'connected'
                                  ? typeof srv.latency_ms === 'number'
                                    ? `Connected · ${srv.latency_ms} ms`
                                    : 'Connected'
                                  : 'Connection error'}
                          </span>
                        </div>
                        {srv.description ? (
                          <p className="text-xs text-[var(--ink-2)]">{srv.description}</p>
                        ) : null}
                        <div className="pt-1 font-mono text-[length:var(--type-label-size)] text-[var(--muted)] truncate">
                          {srv.endpoint}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2">
                        <Button
                          size="sm"
                          icon={isTesting ? 'spinner' : 'refresh'}
                          onClick={() => void handleTestMcp(srv)}
                          disabled={isTesting || unconfirmed}
                          title={
                            unconfirmed
                              ? 'Confirm this stdio command before testing'
                              : `Test ${srv.name}`
                          }
                        >
                          Test
                        </Button>

                        <button
                          type="button"
                          onClick={() => void handleToggleMcp(srv)}
                          className={`rounded-[var(--ds-radius-radius-pill)] border px-3 py-1.5 text-xs font-medium transition-colors whitespace-nowrap ${
                            srv.enabled
                              ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]'
                              : 'border-[var(--line-strong)] text-[var(--muted)] hover:text-[var(--ink)]'
                          }`}
                        >
                          {srv.enabled ? 'Enabled' : 'Disabled'}
                        </button>

                        <button
                          type="button"
                          onClick={() => void handleDeleteMcp(srv)}
                          aria-label={`Remove ${srv.name}`}
                          title={`Remove ${srv.name}`}
                          className="rounded-lg p-1.5 text-[var(--muted)] hover:bg-[var(--danger-tint)] hover:text-[var(--danger)]"
                        >
                          <Trash2 className="h-4 w-4" aria-hidden />
                        </button>
                      </div>
                    </div>

                    {unconfirmed ? (
                      <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[var(--warn)] bg-[var(--warn-tint)] px-3.5 py-2.5">
                        <div className="min-w-0 flex-1 space-y-0.5">
                          <div className="flex items-center gap-1.5 text-xs font-medium text-[var(--warn)]">
                            <AlertTriangle className="h-3.5 w-3.5 shrink-0" aria-hidden />
                            <span>Confirmation required before starting local command</span>
                          </div>
                          <div className="font-mono text-[length:var(--type-mono-sm-size)] text-[var(--ink)] break-all">
                            {srv.endpoint}
                          </div>
                        </div>
                        <Button variant="accent" size="sm" onClick={() => void handleConfirmMcp(srv)}>
                          Confirm command
                        </Button>
                      </div>
                    ) : null}

                    {probeErr ? (
                      <div className="mt-2 font-mono text-[length:var(--type-mono-sm-size)] text-[var(--danger)]">
                        {probeErr}
                      </div>
                    ) : null}

                    <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-[var(--line)] pt-3 text-[length:var(--type-label-size)] text-[var(--muted)]">
                      <span className="font-medium text-[var(--ink-2)]">Exposed tools:</span>
                      {srv.tools && srv.tools.length > 0 ? (
                        srv.tools.map((tool) => (
                          <span key={tool} className="font-mono text-[var(--muted)]">
                            {tool}
                          </span>
                        ))
                      ) : (
                        <span>None discovered yet</span>
                      )}
                    </div>
                    {srv.id && (
                      <HarnessAssignments
                        name={srv.name || srv.id}
                        states={gateway?.servers[srv.id]}
                        blockEnable={unconfirmed}
                        onChange={(harness, enabled) => syncHarness(`/mcp-servers/${srv.id}`, harness, enabled)}
                      />
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        ) : null}

        {/* TAB 3: PLUGIN SKILLS */}
        {activeTab === 'skills' ? (
          <div role="tabpanel" aria-label="Plugin Skills" className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-display text-sm font-semibold text-[var(--ink)]">
                  Plugin Skills Registry
                </h2>
                <p className="text-xs text-[var(--muted)]">
                  Reusable capability modules that survive engine swaps. Assign skills to specific agents below.
                </p>
              </div>
              <button
                type="button"
                onClick={() => setAddingSkill((v) => !v)}
                className="flex items-center gap-1.5 rounded-xl bg-[var(--accent)] px-3.5 py-2 text-xs font-medium text-[var(--on-accent)] transition-opacity hover:opacity-90 whitespace-nowrap"
              >
                <Plus className="h-3.5 w-3.5" aria-hidden />
                Install / create skill
              </button>
            </div>

            {addingSkill ? (
              <form
                onSubmit={(e) => void handleCreateSkill(e)}
                className="rounded-2xl border border-[var(--accent)] bg-[var(--surface)] p-5 space-y-4"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="font-display text-sm font-semibold text-[var(--ink)]">
                    Install or author a plugin skill
                  </div>
                  <div className="flex items-center gap-1 rounded-lg bg-[var(--surface-2)] p-1 text-xs">
                    <button
                      type="button"
                      onClick={() => setSkillMode('create')}
                      className={`rounded-md px-2.5 py-1 font-medium ${
                        skillMode === 'create'
                          ? 'bg-[var(--surface)] text-[var(--ink)]'
                          : 'text-[var(--muted)]'
                      }`}
                    >
                      Create skill
                    </button>
                    <button
                      type="button"
                      onClick={() => setSkillMode('import')}
                      className={`rounded-md px-2.5 py-1 font-medium ${
                        skillMode === 'import'
                          ? 'bg-[var(--surface)] text-[var(--ink)]'
                          : 'text-[var(--muted)]'
                      }`}
                    >
                      Import folder
                    </button>
                  </div>
                </div>

                {skillMode === 'import' ? (
                  <label className="block space-y-1">
                    <span className="text-xs text-[var(--muted)]">
                      Absolute folder path containing SKILL.md
                    </span>
                    <input
                      type="text"
                      required
                      value={importPath}
                      onChange={(e) => setImportPath(e.target.value)}
                      placeholder="/path/to/my-skill"
                      className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>
                ) : (
                  <>
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                      <label className="space-y-1 sm:col-span-2">
                        <span className="text-xs text-[var(--muted)]">Skill name</span>
                        <input
                          type="text"
                          required
                          value={skillName}
                          onChange={(e) => setSkillName(e.target.value)}
                          placeholder="e.g. Terraform Plan Diff Checker"
                          className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                        />
                      </label>
                      <label className="space-y-1">
                        <span className="text-xs text-[var(--muted)]">Category</span>
                        <select
                          value={skillCategory}
                          onChange={(e) => setSkillCategory(e.target.value)}
                          className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                        >
                          {SKILL_CATEGORIES.map((cat) => (
                            <option key={cat} value={cat}>
                              {cat}
                            </option>
                          ))}
                        </select>
                      </label>
                    </div>

                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <label className="space-y-1">
                        <span className="text-xs text-[var(--muted)]">Trigger rule</span>
                        <input
                          type="text"
                          value={skillTrigger}
                          onChange={(e) => setSkillTrigger(e.target.value)}
                          placeholder="e.g. When infra/*.tf changes"
                          className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                        />
                      </label>

                      <label className="settings-toggle-row flex cursor-pointer items-center gap-2 pt-5 text-xs text-[var(--ink)]">
                        <input
                          type="checkbox"
                          checked={skillApproval}
                          onChange={(e) => setSkillApproval(e.target.checked)}
                          className="settings-checkbox"
                        />
                        Require human approval before execution (exec skill)
                      </label>
                    </div>

                    <label className="block space-y-1">
                      <span className="text-xs text-[var(--muted)]">Description</span>
                      <input
                        type="text"
                        value={skillDesc}
                        onChange={(e) => setSkillDesc(e.target.value)}
                        placeholder="Instructions and invariants this skill enforces…"
                        className="w-full rounded-lg border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                      />
                    </label>
                  </>
                )}

                <div className="flex justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => setAddingSkill(false)}
                    className="rounded-lg px-3 py-1.5 text-xs text-[var(--muted)] hover:text-[var(--ink)]"
                  >
                    Cancel
                  </button>
                  <button
                    type="submit"
                    className="rounded-lg bg-[var(--accent)] px-4 py-1.5 text-xs font-medium text-[var(--on-accent)] hover:opacity-90"
                  >
                    Install skill
                  </button>
                </div>
              </form>
            ) : null}

            {skills.length === 0 ? (
              <div className="rounded-2xl border border-[var(--line)] bg-[var(--surface)] p-6 text-xs text-[var(--muted)]">
                No plugin skills installed yet. Create a skill or import a SKILL.md folder above.
              </div>
            ) : null}

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              {skills.map((sk) => {
                const slug = sk.slug || '';
                const assignedIds = sk.assigned_agent_ids || [];
                const enabled = sk.enabled !== false;
                return (
                  <section
                    key={slug}
                    className="flex flex-col justify-between rounded-2xl border border-[var(--line)] bg-[var(--surface)] p-5"
                  >
                    <div className="space-y-2.5">
                      <div className="flex items-start justify-between gap-3">
                        <div>
                          <h3 className="font-display text-sm font-semibold text-[var(--ink)]">
                            {sk.name}
                          </h3>
                          <div className="mt-0.5 text-[11px] text-[var(--muted)]">
                            {sk.category || 'General'} · v{sk.version || '1.0.0'} ·{' '}
                            {sk.requires_approval ? 'Asks approval' : 'Auto-runs'}
                          </div>
                        </div>

                        <button
                          type="button"
                          onClick={() => void handleToggleSkill(sk)}
                          className={`rounded-[var(--ds-radius-radius-pill)] border px-2.5 py-1 text-xs font-medium transition-colors whitespace-nowrap ${
                            enabled
                              ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]'
                              : 'border-[var(--line-strong)] text-[var(--muted)]'
                          }`}
                        >
                          {enabled ? 'Enabled' : 'Disabled'}
                        </button>
                      </div>

                      <p className="text-xs leading-5 text-[var(--ink-2)]">{sk.description}</p>

                      <div className="text-[11px] text-[var(--muted)]">
                        Trigger:{' '}
                        <span className="font-mono text-[var(--ink-2)]">
                          {sk.trigger || 'On agent invocation'}
                        </span>
                      </div>
                    </div>

                    <div className="mt-4 space-y-1.5 border-t border-[var(--line)] pt-3">
                      <div className="text-[11px] text-[var(--muted)]">Assigned agents</div>
                      <div className="flex flex-wrap gap-1.5">
                        {agents.map((ag) => {
                          const agId = ag.id || '';
                          const assigned = assignedIds.includes(agId);
                          const resolved = agentSkills[agId]?.find((item) => item.slug === slug);
                          const needsConfirm =
                            assigned && sk.trust === 'exec' && resolved && !resolved.confirmed;
                          return (
                            <div key={agId} className="inline-flex items-center gap-1">
                              <button
                                type="button"
                                onClick={() => void handleToggleSkillAgent(slug, agId)}
                                className={`flex items-center gap-1 rounded-[var(--ds-radius-radius-pill)] border px-2 py-1 text-[11px] transition-colors ${
                                  assigned
                                    ? 'border-[var(--accent)] bg-[var(--accent-tint)] font-medium text-[var(--accent)]'
                                    : 'border-[var(--line)] text-[var(--muted)] hover:text-[var(--ink)]'
                                }`}
                              >
                                {assigned ? <Check className="h-3 w-3" aria-hidden /> : null}
                                {ag.name}
                              </button>
                              {needsConfirm && resolved?.hash ? (
                                <button
                                  type="button"
                                  onClick={() =>
                                    void handleConfirmAgentSkill(slug, agId, resolved.hash!)
                                  }
                                  className="rounded-md border border-[var(--warn)] bg-[var(--warn-tint)] px-2 py-1 text-[11px] font-medium text-[var(--warn)] hover:opacity-90"
                                >
                                  Confirm exec
                                </button>
                              ) : null}
                            </div>
                          );
                        })}
                      </div>
                    </div>
                    {slug && (
                      <HarnessAssignments
                        name={sk.name || slug}
                        states={gateway?.skills[slug]}
                        blockEnable={!enabled || sk.trust === 'exec'}
                        onChange={(harness, enabled) => syncHarness(`/skills/${slug}`, harness, enabled)}
                      />
                    )}
                  </section>
                );
              })}
            </div>
          </div>
        ) : null}
      </div>
    </section>
  );
}
