import { type usePendingPairRequests } from './PairRequestPrompt';
import { Activity, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button, Field, IconButton } from 'virtual:legos-design-system';
import {
  Plug,
  Settings2,
  BookOpen,
} from 'lucide-react';
import { Client, connectionHealth, errorText, scopeGrantsAgent, type Page, type Schema } from '../lib/client';
import { AppTile } from './ConnectorSteps';
import { ConnectionDetails } from './ConnectionDetails';
import { ConnectorCatalog } from './ConnectorCatalog';
import { FoundInHarnesses } from './CapabilitiesSettings';
import { SkillLibrary } from './SkillLibrary';
import type { AppUpdate } from './AppUpdate';
import { GeneralSettings } from './GeneralSettings';

export type SettingsTab = 'general' | 'mcp' | 'skills';

interface SettingsViewProps {
  onBack: () => void;
  openCatalog?: boolean;
  initialServerId?: string;
  returnToOrganization?: boolean;
  onOrganization?: () => void;
  api: Client;
  daemonOrigin: string;
  daemonConnection?: 'connecting' | 'connected' | 'offline';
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
export function SettingsView({
  onBack, openCatalog = false, initialServerId,
  returnToOrganization, onOrganization,
  api,
  daemonOrigin,
  daemonConnection,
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
  const [serverId, setServerId] = useState(initialServerId);
  const selected = mcpServers.find((server) => server.id === serverId);
  function openServer(id?: string) {
    setCatalogOpen(false);
    chooseAppSection('Studio managed');
    setServerId(id);
    if (!id) void loadAll();
  }
  const [addingMcp, setAddingMcp] = useState(false);
  const [appSection, setAppSection] = useState<AppSection>(() => {
    if (openCatalog) return 'Add app';
    if (initialServerId) return 'Studio managed';
    return APP_SECTIONS.find((item) => item === sessionStorage.getItem(APP_SECTION_KEY)) ?? 'Found in harnesses';
  });
  const [sources, setSources] = useState<Schema['HarnessFoundSource'][]>([]);
  const [foundCount, setFoundCount] = useState<number>();
  function chooseAppSection(next: AppSection) {
    setServerId(undefined);
    setAppSection(next);
    sessionStorage.setItem(APP_SECTION_KEY, next);
    setNotice('');
    setError('');
  }
  const [catalogOpen, setCatalogOpen] = useState(openCatalog);
  const scroll = useRef<Partial<Record<SettingsTab, number>>>({});
  const content = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (content.current) content.current.scrollTop = scroll.current[activeTab] ?? 0;
  }, [activeTab]);
  const [loaded, setLoaded] = useState(false);
  const [foundRefresh, setFoundRefresh] = useState(0);
  const [mcpName, setMcpName] = useState('');
  const [mcpTransport, setMcpTransport] = useState<'stdio' | 'http' | 'sse'>('http');
  const [mcpEndpoint, setMcpEndpoint] = useState('');
  const [mcpDesc, setMcpDesc] = useState('');
  const [mcpAuthorization, setMcpAuthorization] = useState('');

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
    try {
      await api.request(`${resource}/sync/${harness}`, 'PUT', { enabled });
    } finally {
      await loadGateway();
    }
  }

  const loadAll = useCallback(async () => {
    try {
      const [wsSnap, mcpSnap] = await Promise.all([
        api.request<Schema['WorkspaceSettings']>('/workspace/settings'),
        api.request<Page<Schema['McpServer']>>('/mcp-servers'),
      ]);
      setLoaded(true);
      setWs(wsSnap.data);
      setWsEtag(wsSnap.etag);
      setMcpServers(mcpSnap.data.items || []);
    } catch (err) {
      setError(errorText(err));
    }
  }, [api]);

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
      return true;
    } catch (err) {
      setError(errorText(err));
      void loadAll();
      return false;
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
      openServer(data.id);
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
          {activeTab === 'general' && <p className="basis-full text-body-sm text-[var(--ink-muted)]">Set workspace defaults and manage this node.</p>}
        </header>
        {!loaded && !error && <p role="status" className="text-body-sm text-[var(--ink-secondary)]">Loading settings…</p>}
        {!loaded && error && <Button variant="quiet" onClick={() => { setError(''); void loadAll(); }}>Retry settings</Button>}
        {loaded && serverId && activeTab === 'mcp' && !selected &&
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
          <GeneralSettings api={api} daemonOrigin={daemonOrigin} daemonConnection={daemonConnection}
            update={update} dark={dark} onToggleDark={onToggleDark} onOrganization={onOrganization} returnToOrganization={returnToOrganization}
            policy={ws.default_policy} onPolicyChange={(default_policy) => patchWorkspace({ default_policy })}
            terminalSettings={terminalSettings} onTerminalChanged={onTerminalChanged} pairRequests={pairRequests}
            limits={
            <section className="home-card space-y-4">
              <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                Hard-Stop Budgets
              </h2>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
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

              </div>
            </section>
            }
          />
        ) : null}

        {/* TAB 2: MCP CONNECTIONS */}
        {loaded && <Activity mode={activeTab === 'mcp' ? 'visible' : 'hidden'}>
          <div role="region" aria-label="Apps &amp; MCP" className="space-y-4">
            {!selected && <nav aria-label="Apps &amp; MCP sections" className="flex flex-wrap gap-2">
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
            </nav>}
            <div hidden={appSection !== 'Found in harnesses'}>
              <FoundInHarnesses api={api} kinds={MCP_KINDS} refresh={foundRefresh} onChanged={reloadCapabilities}
                importedSources={mcpServers.flatMap((server) => server.provenance ? [server.provenance.source_id] : [])}
                onCount={setFoundCount} onSources={setSources} />
            </div>
            {appSection === 'Add app' && <div className="flex flex-wrap items-center gap-2">
              <Button variant="accent" icon="plus" onClick={() => setCatalogOpen(true)}>Add apps</Button>
              <Button variant="quiet" onClick={() => { setAddingMcp((v) => !v); setMcpAuthorization(''); }}>Add MCP server</Button>
            </div>}
            {catalogOpen ? <ConnectorCatalog api={api} agents={agents} onChanged={capabilitiesChanged} onManage={openServer} onClose={() => { setCatalogOpen(false); if (openCatalog) onBack(); }} /> : null}
            {appSection === 'Add app' && addingMcp ? (
              <form
                onSubmit={(e) => void handleCreateMcp(e)}
                className="home-card border-[var(--accent)] space-y-4"
              >
                <div className="font-display text-body font-semibold text-[var(--ink)]">
                  Register new MCP connection
                </div>
                <p className="text-body-sm text-[var(--ink-secondary)]">Initial Studio scope: all harnesses. Review a local command before testing or installing it.</p>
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

            {appSection === 'Studio managed' && (selected ?
              <ConnectionDetails key={selected.id} api={api} server={selected} agents={agents}
                nativeSource={sources.find((source) => source.source_id === selected.provenance?.source_id)}
                states={gateway?.servers[selected.id!]} syncHarness={syncHarness} onChange={capabilitiesChanged} onBack={() => openServer()} />
              : <ul className="space-y-2">
                {!mcpServers.length && <li className="text-body-sm text-[var(--ink-secondary)]">No Studio apps yet. Copy a connection from a harness or choose Add app.</li>}
                {mcpServers.map((server) => (
                  <li key={server.id} className="flex flex-wrap items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
                    <AppTile name={server.name || ''} />
                    <div className="min-w-0 flex-1">
                      <strong className="block break-all text-body font-semibold">{server.name}</strong>
                      <span className="text-body-sm text-[var(--ink-secondary)]">{server.transport?.toUpperCase()} · {connectionHealth(server)} · {agents.filter((agent) => scopeGrantsAgent(server.scope, agent)).length} agents in scope</span>
                    </div>
                    <Button variant="quiet" size="sm" onClick={() => openServer(server.id)}>Review<span className="sr-only"> {server.name}</span></Button>
                  </li>
                ))}
              </ul>)}
          </div>
        </Activity>}

        {loaded && <Activity mode={activeTab === 'skills' ? 'visible' : 'hidden'}>
          <SkillLibrary api={api} agents={agents} onAgentsChanged={onAgentsChanged}
            revision={revision} gateway={gateway} loadGateway={loadGateway} syncHarness={syncHarness} />
        </Activity>}
      </div>
      </div>
    </section>
  );
}
