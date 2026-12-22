import { PairRequestPrompt, type usePendingPairRequests } from './PairRequestPrompt';
import { Activity, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button, Field, Icon, IconButton, Segmented } from 'virtual:legos-design-system';
import {
  AlertTriangle,
  Check,
  Plug,
  Settings2,
  BookOpen,
  Trash2,
} from 'lucide-react';
import { Client, errorText, openAuthorization, patchMcpServer, type Page, type Schema } from '../lib/client';
import { ConnectorCatalog } from './ConnectorCatalog';
import { FoundInHarnesses, ScopeEditor } from './CapabilitiesSettings';
import { HarnessAssignments } from './HarnessAssignments';
import { UpdateRow, type AppUpdate } from './AppUpdate';
import { ACCESS_LEVELS, type AccessLevel } from '../lib/accessLevels';

export type SettingsTab = 'general' | 'mcp' | 'skills';

type ApprovalPolicy = AccessLevel;

interface SettingsViewProps {
  onBack: () => void;
  openCatalog?: boolean;
  initialServerId?: string;
  onOrganization?: () => void;
  api: Client;
  daemonOrigin: string;
  update: AppUpdate;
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

const APP_SECTIONS = ['Found in harnesses', 'Studio managed', 'Add app'] as const;
type AppSection = (typeof APP_SECTIONS)[number];
const APP_SECTION_KEY = 'legos.settings.apps.section';
const MCP_KINDS: Schema['HarnessFoundItem']['kind'][] = ['server', 'connector'];
const SKILL_KINDS: Schema['HarnessFoundItem']['kind'][] = ['skill', 'plugin'];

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
  onBack, openCatalog = false, initialServerId,
  onOrganization,
  api,
  daemonOrigin,
  update,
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
  const [appSection, setAppSection] = useState<AppSection>(() => {
    if (openCatalog) return 'Add app';
    if (initialServerId) return 'Studio managed';
    return APP_SECTIONS.find((item) => item === sessionStorage.getItem(APP_SECTION_KEY)) ?? 'Found in harnesses';
  });
  const [foundCount, setFoundCount] = useState<number>();
  function chooseAppSection(next: AppSection) {
    setAppSection(next);
    sessionStorage.setItem(APP_SECTION_KEY, next);
    setNotice('');
    setError('');
  }
  const [catalogOpen, setCatalogOpen] = useState(openCatalog);
  const targetServer = useRef<HTMLDivElement>(null);
  const scroll = useRef<Partial<Record<SettingsTab, number>>>({});
  const content = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (content.current) content.current.scrollTop = scroll.current[activeTab] ?? 0;
  }, [activeTab]);
  const [loaded, setLoaded] = useState(false);
  useEffect(() => {
    if (loaded && initialServerId && targetServer.current) {
      targetServer.current.focus();
      targetServer.current.scrollIntoView({ block: 'nearest' });
    }
  }, [loaded, initialServerId]);
  const [foundRefresh, setFoundRefresh] = useState(0);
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
      setLoaded(true);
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

  const reloadCapabilities = useCallback(() => {
    void loadAll();
    void loadGateway();
  }, [loadAll, loadGateway]);

  function capabilitiesChanged() {
    setFoundRefresh((n) => n + 1);
    reloadCapabilities();
  }

  useEffect(() => {
    if (activeTab !== 'mcp') return;
    window.addEventListener('focus', loadAll);
    return () => window.removeEventListener('focus', loadAll);
  }, [activeTab, loadAll]);

  async function handleSignIn(srv: Schema['McpServer']) {
    setError('');
    try {
      const { data } = await api.request<Schema['McpSignInStart']>(`/mcp-servers/${srv.id}/sign-in`, 'POST');
      openAuthorization(data.authorization_url);
      setNotice(`Finish signing in to ${srv.name} in your browser, then return here.`);
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function handleSignOut(srv: Schema['McpServer']) {
    setError('');
    try {
      const { data } = await api.request<Schema['McpServer']>(`/mcp-servers/${srv.id}/sign-in`, 'DELETE');
      setMcpServers((prev) => prev.map((m) => (m.id === srv.id ? data : m)));
      capabilitiesChanged();
    } catch (err) {
      setError(errorText(err));
    }
  }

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
      chooseAppSection('Studio managed');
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

  const tabs = [
    { id: 'general', label: 'General', icon: Settings2 },
    { id: 'mcp', label: 'Apps & MCP', icon: Plug },
    { id: 'skills', label: 'Skills', icon: BookOpen },
  ] as const;

  return (
    <section aria-label="Workspace settings" className="flex min-h-0 min-w-0 flex-1 flex-col bg-[var(--surface)] md:flex-row">
      <aside className="shrink-0 border-b border-[var(--border-subtle)] bg-[var(--surface-2)] p-3 md:w-[var(--sidebar-width)] md:border-r md:border-b-0 md:p-4">
        <div className="mb-3 flex items-center gap-2 md:mb-6">
          <IconButton icon="arrowLeft" label="Back from settings" onClick={onBack} />
          <h1 className="text-title font-semibold">Settings</h1>
        </div>
        <div role="navigation" aria-label="Settings sections" className="flex flex-wrap gap-1 md:flex-col">
          {tabs.map(({ id, label, icon: TabIcon }) => (
            <button key={id} type="button" aria-current={activeTab === id ? 'page' : undefined}
              data-ds-raw="Settings navigation destination"
              onClick={() => {
                if (id === activeTab) return;
                scroll.current[activeTab] = content.current?.scrollTop ?? 0;
                setNotice('');
                if (loaded) setError('');
                onChangeTab(id);
              }}
              className="flex items-center gap-3 rounded-ds-sm px-2 py-2 text-body-sm font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-[var(--accent)] aria-[current=page]:bg-[var(--accent-tint)] aria-[current=page]:text-[var(--accent)] md:px-3 md:text-body">
              <TabIcon size={16} className="hidden sm:block" aria-hidden />{label}
            </button>
          ))}
        </div>
      </aside>
      <div ref={content} className="min-h-0 min-w-0 flex-1 overflow-y-auto">
      <div className="mx-auto max-w-[844px] space-y-4 px-4 py-5 md:p-8">
        <header className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-title font-semibold">{tabs.find((tab) => tab.id === activeTab)?.label}</h2>
          {activeTab === 'general' && onOrganization && <Button variant="quiet" onClick={onOrganization}>Org chart &amp; A2A</Button>}
        </header>
        {!loaded && !error && <p role="status" className="text-body-sm text-[var(--ink-secondary)]">Loading settings…</p>}
        {!loaded && error && <Button variant="quiet" onClick={() => { setError(''); void loadAll(); }}>Retry settings</Button>}
        {loaded && initialServerId && activeTab === 'mcp' && !mcpServers.some((server) => server.id === initialServerId) &&
          <p role="status">This connection is unavailable.</p>}
        {error ? (
          <div
            role="alert"
            className="rounded-ds-md border border-[var(--danger)] bg-[var(--danger-tint)] px-4 py-3 text-label text-[var(--danger)]"
          >
            {error}
          </div>
        ) : null}

        {notice ? (
          <div
            role="status"
            aria-live="polite"
            className="rounded-ds-md border border-[var(--line-strong)] bg-[var(--surface)] px-4 py-3 text-label text-[var(--ink-2)]"
          >
            {notice}
          </div>
        ) : null}

        {/* TAB 1: GENERAL & GUARDRAILS */}
        {loaded && activeTab === 'general' ? (
          <div role="region" aria-label="General" className="space-y-5">
            <UpdateRow u={update} />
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

            <section className="home-card space-y-5">
              <div>
                <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                  Default access level
                </h2>
                <p className="text-label text-[var(--muted)]">
                  Chats that do not set their own level use this. A goal runs at the level of the chat it was started from. Engines that cannot enforce read-only mode still ask before each change.
                </p>
              </div>

              <div className="space-y-2">
                <Segmented
                  label="Default access level"
                  options={ACCESS_LEVELS.map(({ id, label, icon }) => ({ value: id, label, icon }))}
                  value={ws.default_policy}
                  onChange={(value) => void patchWorkspace({ default_policy: value as ApprovalPolicy })}
                />
                <p className="access-note" data-level={ws.default_policy}>
                  {ws.default_policy === 'full-access' && <Icon name="alert" size={13} />}
                  {ACCESS_LEVELS.find((item) => item.id === ws.default_policy)?.desc}
                </p>
              </div>

              <div className="divide-y divide-[var(--line)] border-t border-[var(--line)] pt-2">
                <label className="settings-toggle-row flex cursor-pointer items-center justify-between py-4">
                  <div>
                    <div className="text-body font-medium text-[var(--ink)]">
                      Auto-save space memory
                    </div>
                    <div className="text-label text-[var(--muted)]">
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

                <label className="settings-toggle-row flex cursor-pointer items-center justify-between py-4">
                  <div>
                    <div className="text-body font-medium text-[var(--ink)]">
                      Clean up git worktrees after PR
                    </div>
                    <div className="text-label text-[var(--muted)]">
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

                <div className="flex items-center justify-between py-4">
                  <div>
                    <div className="text-body font-medium text-[var(--ink)]">Studio theme</div>
                    <div className="text-label text-[var(--muted)]">
                      Currently using {dark ? 'Dark' : 'Light'} mode
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={onToggleDark}
                    className="rounded-ds-md border border-[var(--line-strong)] px-4 py-2 text-label font-medium text-[var(--ink)] hover:bg-[var(--surface-3)]"
                  >
                    Switch to {dark ? 'Light' : 'Dark'}
                  </button>
                </div>
              </div>
            </section>

            <section className="home-card space-y-4">
              <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                Hard-Stop Budgets &amp; Daemon Runtime
              </h2>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--muted)]">
                    Monthly spend hard-stop (USD)
                  </span>
                  <input data-ds-raw="number"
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
                    className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-mono text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--muted)]">
                    Monthly token budget
                  </span>
                  <input data-ds-raw="number"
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
                    className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-mono text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-label font-medium text-[var(--muted)]">Daemon endpoint</span>
                  <input data-ds-raw="readOnly"
                    type="text"
                    readOnly
                    value={daemonOrigin}
                    className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-mono text-[var(--muted)] focus:outline-none"
                  />
                </label>
              </div>
            </section>
          </div>
        ) : null}

        {/* TAB 2: MCP CONNECTIONS */}
        {loaded && <Activity mode={activeTab === 'mcp' ? 'visible' : 'hidden'}>
          <div role="region" aria-label="Apps &amp; MCP" className="space-y-4">
            <nav aria-label="Apps &amp; MCP sections" className="flex flex-wrap gap-2">
              {APP_SECTIONS.map((name) => {
                const count = name === 'Found in harnesses' ? foundCount : name === 'Studio managed' ? mcpServers.length : undefined;
                return (
                  <button key={name} type="button" aria-current={appSection === name ? 'page' : undefined}
                    data-ds-raw="App subsection navigation" onClick={() => chooseAppSection(name)}
                    className="flex items-center gap-2 rounded-ds-sm px-3 py-2 text-body-sm font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-[var(--accent)] aria-[current=page]:bg-[var(--accent-tint)] aria-[current=page]:text-[var(--accent)]">
                    {name}{count !== undefined && <span aria-hidden className="text-label tabular-nums">{count}</span>}
                  </button>
                );
              })}
            </nav>
            <div hidden={appSection !== 'Found in harnesses'}>
              <FoundInHarnesses api={api} kinds={MCP_KINDS} refresh={foundRefresh} onChanged={reloadCapabilities}
                importedSources={mcpServers.flatMap((server) => server.provenance ? [server.provenance.source_id] : [])}
                onCount={setFoundCount} />
            </div>
            {appSection === 'Add app' && <div className="flex flex-wrap items-center gap-2">
              <Button variant="accent" icon="plus" onClick={() => setCatalogOpen(true)}>Add apps</Button>
              <Button variant="quiet" onClick={() => { setAddingMcp((v) => !v); setMcpAuthorization(''); }}>Add MCP server</Button>
            </div>}
            {catalogOpen ? <ConnectorCatalog api={api} agents={agents} onChanged={capabilitiesChanged} onClose={() => { setCatalogOpen(false); if (openCatalog) onBack(); }} /> : null}
            {appSection === 'Add app' && addingMcp ? (
              <form
                onSubmit={(e) => void handleCreateMcp(e)}
                className="home-card border-[var(--accent)] space-y-4"
              >
                <div className="font-display text-body font-semibold text-[var(--ink)]">
                  Register new MCP connection
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <label className="space-y-1 sm:col-span-2">
                    <span className="text-label text-[var(--muted)]">Server name</span>
                    <input data-ds-raw="required"
                      type="text"
                      required
                      value={mcpName}
                      onChange={(e) => setMcpName(e.target.value)}
                      placeholder="e.g. Sentry Error Tracking"
                      className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-label text-[var(--muted)]">Transport</span>
                    <select
                      value={mcpTransport}
                      onChange={(e) => {
                        setMcpTransport(e.target.value as typeof mcpTransport);
                        if (e.target.value === 'stdio') setMcpAuthorization('');
                      }}
                      className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    >
                      <option value="http">Streamable HTTP</option>
                      <option value="sse">Legacy SSE (HTTP+SSE)</option>
                      <option value="stdio">Local stdio command</option>
                    </select>
                  </label>
                </div>

                <label className="block space-y-1">
                  <span className="text-label text-[var(--muted)]">
                    {mcpTransport === 'stdio' ? 'Shell command' : 'Endpoint URL'}
                  </span>
                  <input data-ds-raw="required"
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
                    className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>

                {mcpTransport === 'stdio' ? (
                  <p className="rounded-ds-md border border-[var(--warn)] bg-[var(--warn-tint)] px-3 py-2 text-label text-[var(--warn)]">
                    Local stdio servers run a command on the daemon host. After adding, you must confirm the full command before it can be tested or passed to agents.
                  </p>
                ) : null}

                <Field label="Description" value={mcpDesc} onChange={(e) => setMcpDesc(e.target.value)} placeholder="What tools or resources does this MCP server provide?" />

                {mcpTransport !== 'stdio' && (
                  <label className="lx-field">
                    <span className="lx-field-label">Authorization header (optional)</span>
                    <span className="lx-input lx-input-mono">
                      <input data-ds-raw="password"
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

            <div className="space-y-3" hidden={appSection !== 'Studio managed'}>
              {mcpServers.length === 0 ? (
                <div className="home-card text-label text-[var(--muted)]">
                  No Studio apps yet. Copy a connection from a harness or choose Add app.
                </div>
              ) : null}
              {mcpServers.map((srv) => {
                const isTesting = testingId === srv.id;
                const unconfirmed = srv.transport === 'stdio' && !srv.confirmed;
                const probeErr = srv.id ? testErrors[srv.id] : undefined;
                return (
                  <div
                    key={srv.id}
                    ref={initialServerId && srv.id === initialServerId ? targetServer : undefined}
                    tabIndex={-1}
                    className="home-card focus:outline-2 focus:outline-[var(--accent)]"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-4">
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex flex-wrap items-center gap-3">
                          <span className="font-display text-body font-semibold text-[var(--ink)]">
                            {srv.name}
                          </span>
                          <span className="font-mono text-[length:var(--type-mono-sm-size)] uppercase text-[var(--muted)]">
                            {srv.transport}
                          </span>
                          <span aria-hidden="true" className="text-[var(--line-strong)]">
                            ·
                          </span>
                          <span
                            className={`text-label font-medium ${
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
                          <p className="text-label text-[var(--ink-2)]">{srv.description}</p>
                        ) : null}
                        <div className="pt-1 font-mono text-[length:var(--type-label-size)] text-[var(--muted)] truncate">
                          {srv.endpoint}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2">
                        {srv.sign_in === 'signed_in' ? (
                          <Button size="sm" onClick={() => void handleSignOut(srv)}>Sign out</Button>
                        ) : srv.sign_in === 'needs_sign_in' || srv.sign_in === 'sign_in_again' ? (
                          <Button size="sm" variant="accent" onClick={() => void handleSignIn(srv)}>{srv.sign_in === 'sign_in_again' ? 'Sign in again' : 'Sign in'}</Button>
                        ) : null}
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
                          className={`rounded-ds-pill border px-3 py-2 text-label font-medium transition-colors whitespace-nowrap ${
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
                          className="rounded-ds-md p-2 text-[var(--muted)] hover:bg-[var(--danger-tint)] hover:text-[var(--danger)]"
                        >
                          <Trash2 className="h-4 w-4" aria-hidden />
                        </button>
                      </div>
                    </div>

                    {unconfirmed ? (
                      <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-ds-md border border-[var(--warn)] bg-[var(--warn-tint)] px-4 py-3">
                        <div className="min-w-0 flex-1 space-y-1">
                          <div className="flex items-center gap-2 text-label font-medium text-[var(--warn)]">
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
                    {srv.id && (
                      <ScopeEditor
                        scope={srv.scope}
                        agents={agents}
                        tools={srv.tools}
                        toolsAllowed={srv.tools_allowed}
                        onScope={async (scope) => { await patchMcpServer(api, srv.id!, { scope }); capabilitiesChanged(); }}
                        onTools={async (agentId, next) => { await patchMcpServer(api, srv.id!, { tools_allowed: { ...srv.tools_allowed, [agentId]: next } }); capabilitiesChanged(); }}
                      />
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </Activity>}

        {/* TAB 3: PLUGIN SKILLS */}
        {loaded && <Activity mode={activeTab === 'skills' ? 'visible' : 'hidden'}>
          <div role="region" aria-label="Skills" className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                  Plugin Skills Registry
                </h2>
                <p className="text-label text-[var(--muted)]">
                  Reusable capability modules that survive engine swaps. Assign skills to specific agents below.
                </p>
              </div>
              <Button variant="accent" icon="plus" onClick={() => setAddingSkill((v) => !v)}>Install / create skill</Button>
            </div>
            <FoundInHarnesses api={api} kinds={SKILL_KINDS} refresh={foundRefresh} onChanged={reloadCapabilities}
              importedSources={skills.flatMap((skill) => skill.provenance ? [skill.provenance.source_id] : [])} />

            {addingSkill ? (
              <form
                onSubmit={(e) => void handleCreateSkill(e)}
                className="home-card border-[var(--accent)] space-y-4"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="font-display text-body font-semibold text-[var(--ink)]">
                    Install or author a plugin skill
                  </div>
                  <div className="flex items-center gap-1 rounded-ds-md bg-[var(--surface-2)] p-1 text-label">
                    <button
                      type="button"
                      onClick={() => setSkillMode('create')}
                      className={`rounded-ds-sm px-3 py-1 font-medium ${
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
                      className={`rounded-ds-sm px-3 py-1 font-medium ${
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
                    <span className="text-label text-[var(--muted)]">
                      Absolute folder path containing SKILL.md
                    </span>
                    <input data-ds-raw="required"
                      type="text"
                      required
                      value={importPath}
                      onChange={(e) => setImportPath(e.target.value)}
                      placeholder="/path/to/my-skill"
                      className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                    />
                  </label>
                ) : (
                  <>
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                      <label className="space-y-1 sm:col-span-2">
                        <span className="text-label text-[var(--muted)]">Skill name</span>
                        <input data-ds-raw="required"
                          type="text"
                          required
                          value={skillName}
                          onChange={(e) => setSkillName(e.target.value)}
                          placeholder="e.g. Terraform Plan Diff Checker"
                          className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                        />
                      </label>
                      <label className="space-y-1">
                        <span className="text-label text-[var(--muted)]">Category</span>
                        <select
                          value={skillCategory}
                          onChange={(e) => setSkillCategory(e.target.value)}
                          className="w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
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
                      <Field label="Trigger rule" value={skillTrigger} onChange={(e) => setSkillTrigger(e.target.value)} placeholder="e.g. When infra/*.tf changes" />

                      <label className="settings-toggle-row flex cursor-pointer items-center gap-2 pt-5 text-label text-[var(--ink)]">
                        <input
                          type="checkbox"
                          checked={skillApproval}
                          onChange={(e) => setSkillApproval(e.target.checked)}
                          className="settings-checkbox"
                        />
                        Require human approval before execution (exec skill)
                      </label>
                    </div>

                    <Field label="Description" value={skillDesc} onChange={(e) => setSkillDesc(e.target.value)} placeholder="Instructions and invariants this skill enforces…" />
                  </>
                )}

                <div className="flex justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => setAddingSkill(false)}
                    className="rounded-ds-md px-3 py-2 text-label text-[var(--muted)] hover:text-[var(--ink)]"
                  >
                    Cancel
                  </button>
                  <Button variant="accent" type="submit">Install skill</Button>
                </div>
              </form>
            ) : null}

            {skills.length === 0 ? (
              <div className="home-card text-label text-[var(--muted)]">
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
                    className="flex flex-col justify-between home-card"
                  >
                    <div className="space-y-3">
                      <div className="flex items-start justify-between gap-3">
                        <div>
                          <h3 className="font-display text-body font-semibold text-[var(--ink)]">
                            {sk.name}
                          </h3>
                          <div className="mt-1 text-label text-[var(--muted)]">
                            {sk.category || 'General'} · v{sk.version || '1.0.0'} ·{' '}
                            {sk.requires_approval ? 'Asks approval' : 'Auto-runs'}
                          </div>
                        </div>

                        <button
                          type="button"
                          onClick={() => void handleToggleSkill(sk)}
                          className={`rounded-ds-pill border px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                            enabled
                              ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]'
                              : 'border-[var(--line-strong)] text-[var(--muted)]'
                          }`}
                        >
                          {enabled ? 'Enabled' : 'Disabled'}
                        </button>
                      </div>

                      <p className="text-label leading-5 text-[var(--ink-2)]">{sk.description}</p>

                      <div className="text-label text-[var(--muted)]">
                        Trigger:{' '}
                        <span className="font-mono text-[var(--ink-2)]">
                          {sk.trigger || 'On agent invocation'}
                        </span>
                      </div>
                    </div>

                    <div className="mt-4 space-y-2 border-t border-[var(--line)] pt-3">
                      <div className="text-label text-[var(--muted)]">Assigned agents</div>
                      <div className="flex flex-wrap gap-2">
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
                                className={`flex items-center gap-1 rounded-ds-pill border px-2 py-1 text-label transition-colors ${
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
                                  className="rounded-ds-sm border border-[var(--warn)] bg-[var(--warn-tint)] px-2 py-1 text-label font-medium text-[var(--warn)] hover:opacity-90"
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
                    {slug && (
                      <ScopeEditor
                        scope={sk.scope}
                        agents={agents}
                        onScope={async (scope) => { await api.request(`/skills/${slug}`, 'PATCH', { scope }); capabilitiesChanged(); }}
                      />
                    )}
                  </section>
                );
              })}
            </div>
          </div>
        </Activity>}
      </div>
      </div>
    </section>
  );
}
