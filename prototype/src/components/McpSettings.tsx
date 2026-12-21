import { useEffect, useRef, useState } from 'react';
import { ArrowLeft } from 'lucide-react';
import { AppTile, ConnectorCatalog } from './ConnectorCatalog';
import { FoundInHarnesses, type SourceOutcome } from './CapabilitiesSettings';
import { BTN, FOCUS } from './OnboardingV3';
import { FOUND_IN_HARNESSES, type FoundItem, type FoundSource } from '../data/agentHome';
import { ENGINES } from '../data/initialData';
import type { AgentProfile, EngineId, McpServer } from '../types/studio';
import type { SettingsViewProps } from './SettingsView';

type Section = 'Found in harnesses' | 'Studio managed' | 'Add app';
type Detail = 'Connection' | 'Agent access' | 'Harness sync';
type Confirmation = { title: string; description: string; label: string; apply: () => void };
const sections: Section[] = ['Found in harnesses', 'Studio managed', 'Add app'];
const details: Detail[] = ['Connection', 'Agent access', 'Harness sync'];
const harnesses = Object.keys(ENGINES) as EngineId[];
const found = FOUND_IN_HARNESSES.filter(({ kind }) => kind === 'mcp');
const sectionKey = 'legos.settings.apps.section';
let simulatedSourceOutcomes: Record<string, SourceOutcome> = {};
const activeSection = `rounded-ds-sm bg-[var(--accent-tint)] px-3 py-2 text-body-sm font-medium text-[var(--accent)] ${FOCUS}`;
const panel = 'space-y-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-4';
const field = `min-w-0 rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-2 text-body-sm ${FOCUS}`;

function applies(server: McpServer, agent: AgentProfile) {
  return !server.agentsOff?.includes(agent.id) &&
    (server.agentsOn?.includes(agent.id) || (server.harnesses ?? harnesses).includes(agent.engine));
}

export function McpSettings({
  initialServerId, openCatalog, onViewAgent, agents, mcpServers, onAddMcp, onUpdateMcp, onDeleteMcp,
}: SettingsViewProps) {
  const [section, setSection] = useState<Section>(() => {
    const deepLink = new URLSearchParams(location.search).get('app');
    if (deepLink === 'add') return 'Add app';
    return sections.find((entry) => entry === sessionStorage.getItem(sectionKey)) ?? 'Found in harnesses';
  });
  const [serverId, setServerId] = useState(initialServerId);
  const [detail, setDetail] = useState<Detail>(initialServerId ? 'Agent access' : 'Connection');
  const [outcomes, setOutcomes] = useState(simulatedSourceOutcomes);
  const [confirmation, setConfirmation] = useState<Confirmation>();
  const [manual, setManual] = useState(false);
  const [editing, setEditing] = useState<{ name: string; endpoint: string }>();
  const [testing, setTesting] = useState(false);
  const [notice, setNotice] = useState('');
  const focusHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (initialServerId) {
      setServerId(initialServerId);
      setDetail('Agent access');
    } else if (openCatalog) {
      setServerId(undefined);
      setManual(false);
      setSection('Add app');
    }
    setConfirmation(undefined);
  }, [initialServerId, openCatalog]);

  const selected = mcpServers.find((server) => server.id === serverId);
  const chooseSection = (next: Section) => {
    setSection(next);
    sessionStorage.setItem(sectionKey, next);
    setServerId(undefined);
    setConfirmation(undefined);
  };
  const open = (id: string) => {
    setServerId(id);
    setDetail('Connection');
    setNotice('');
    setEditing(undefined);
    requestAnimationFrame(() => focusHeading.current?.focus());
  };
  const importServer = (item: FoundItem, source: FoundSource, mode: 'copy' | 'move') => {
    const transport = item.detail.startsWith('stdio') ? 'stdio' : 'http';
    onAddMcp({
      id: item.id, name: item.name, transport,
      endpoint: transport === 'stdio' ? 'npx -y @sentry/mcp-server' : 'https://mcp.example.test/mcp',
      status: 'paused', latencyMs: 0, enabled: true, tools: [],
      probeTools: ['search', 'read', 'create_issue'],
      description: `Imported from ${ENGINES[source.harness].name}`,
      harnesses: [source.harness], source: source.location,
      credentialPresent: item.detail.includes('credential'), commandConfirmed: false,
    });
    if (mode === 'copy') open(item.id);
  };
  const update = (patch: Partial<McpServer>) => {
    if (selected) onUpdateMcp({ ...selected, ...patch });
  };
  const nativeSources = found.find((item) => item.id === selected?.id)?.sources.filter((source) => outcomes[source.id] !== 'moved') ?? [];
  const affected = selected ? agents.filter((agent) => applies(selected, agent)).map((agent) => agent.name) : [];
  const summary = `Studio agents: ${affected.join(', ') || 'none'}. Harness installations: ${selected?.installedIn?.map((entry) => ENGINES[entry].name).join(', ') || 'none'}.`;
  const review = (title: string, label: string, action: () => void, description = summary) =>
    setConfirmation({ title, label, description, apply: action });

  const sync = (harness: EngineId, operation: 'install' | 'remove' | 're-sync' | 'cleanup') => {
    if (!selected) return;
    const name = ENGINES[harness].name;
    const install = operation === 'install' || operation === 're-sync';
    const installedIn = (selected.installedIn ?? []).filter((entry) => entry !== harness);
    const installDrift = (selected.installDrift ?? []).filter((entry) => entry !== harness);
    const delayedCleanup = operation === 'remove' && selected.id === 'mcp-f2' && harness === 'claude';
    review(`${name} · ${operation}`, {
      install: 'Confirm install', remove: 'Confirm removal', 're-sync': 'Confirm re-sync', cleanup: 'Confirm cleanup',
    }[operation], () => {
      update({
        installedIn: install ? [...installedIn, harness] : installedIn,
        installDrift: delayedCleanup ? [...installDrift, harness] : installDrift,
      });
      setNotice(delayedCleanup ? 'Original proxy still present. Retry cleanup.' : install ? `Synced in ${name}` : `Installation off in ${name}`);
    }, `${install ? 'Write' : 'Remove'} the shared Studio proxy studio-${selected.id} in the ${name} configuration. Agent-specific tool rules do not apply through a shared proxy. Native originals stay in place.`);
  };

  return (
    <div className="space-y-4">
      <header>
        <h2 className="text-display font-semibold">Apps &amp; MCP</h2>
        {!selected && <p className="text-body-sm text-[var(--ink-muted)]">Find connections on this node or manage the apps shared with your agents.</p>}
      </header>
      {selected ? (
        <div className="space-y-4">
          <button type="button" className={BTN.ghost} onClick={() => { setServerId(undefined); setConfirmation(undefined); }}>
            <ArrowLeft size={16} aria-hidden /> Back to Apps &amp; MCP
          </button>
          <div className="flex items-center gap-3">
            <AppTile name={selected.name} />
            <h3 tabIndex={-1} ref={focusHeading} className="text-heading font-semibold">{selected.name}</h3>
          </div>
          {nativeSources.map((source) => <p key={source.id} className="text-body-sm text-[var(--warn)]">{ENGINES[source.harness].name} original detected · access may be broader</p>)}
          <nav aria-label="Connection sections" className="flex flex-wrap gap-2">
            {details.map((tab) => <button key={tab} type="button" className={detail === tab ? activeSection : BTN.ghost} aria-current={detail === tab ? 'page' : undefined}
              onClick={() => { setDetail(tab); setConfirmation(undefined); setNotice(''); }}>{tab}</button>)}
          </nav>
          {notice ? <p role="status" className="text-body-sm">{notice}</p> : null}
          {confirmation ? (
            <section className={panel} aria-label={confirmation.title}>
              <h4 className="text-heading font-semibold">{confirmation.title}</h4>
              <p className="break-words text-body-sm text-[var(--ink-secondary)]">{confirmation.description}</p>
              <div className="flex flex-wrap gap-2">
                <button type="button" className={BTN.ghost} onClick={() => setConfirmation(undefined)}>Cancel</button>
                <button type="button" className={BTN.accent} onClick={() => { confirmation.apply(); setConfirmation(undefined); }}>{confirmation.label}</button>
              </div>
            </section>
          ) : detail === 'Connection' && editing ? (
            <form className={panel} onSubmit={(event) => {
              event.preventDefault();
              const form = new FormData(event.currentTarget);
              const name = String(form.get('name')).trim();
              const endpoint = String(form.get('endpoint')).trim();
              if (!name || !endpoint) return;
              const endpointChanged = endpoint !== selected.endpoint;
              review('Review connection changes', 'Save changes', () => {
                update(endpointChanged ? { name, endpoint, tools: [], testedAt: undefined, status: 'paused', commandConfirmed: false } : { name });
                setEditing(undefined);
              });
            }}>
              <h4 className="text-heading font-semibold">Edit connection</h4>
              <label className="grid gap-1">Name<input className={field} name="name" value={editing.name} onChange={(event) => setEditing({ ...editing, name: event.target.value })} required /></label>
              <label className="grid gap-1">Endpoint or command<input className={field} name="endpoint" value={editing.endpoint} onChange={(event) => setEditing({ ...editing, endpoint: event.target.value })} required /></label>
              <div className="flex flex-wrap gap-2">
                <button type="button" className={BTN.ghost} onClick={() => setEditing(undefined)}>Cancel</button>
                <button type="submit" className={BTN.accent}>Review changes</button>
              </div>
            </form>
          ) : detail === 'Connection' ? (
            <section className={panel} aria-label="Connection">
              <p className="break-words text-body"><strong className="uppercase">{selected.transport}</strong> · {selected.endpoint}</p>
              <p className="text-body-sm text-[var(--ink-secondary)]">{selected.credentialPresent ? 'Credential present' : 'No credential recorded'}</p>
              <p className="text-body-sm">{!selected.enabled ? 'Paused' : selected.status === 'error' ? 'Test failed' : selected.status === 'connected' ? `Connected · ${selected.latencyMs} ms` : 'Untested'}</p>
              {selected.testedAt ? <p className="text-body-sm text-[var(--ink-secondary)]">Last tested {new Date(selected.testedAt).toLocaleTimeString()}</p> : null}
              <p className="text-body-sm">{selected.tools.length ? `Tools: ${selected.tools.join(', ')}` : selected.status === 'connected' ? 'No tools returned' : 'Tool inventory unavailable'}</p>
              <div className="flex flex-wrap gap-2">
                {selected.transport === 'stdio' && selected.commandConfirmed === false ? (
                  <button type="button" className={BTN.accent} onClick={() => review('Review local command', 'Confirm command', () => update({ commandConfirmed: true }), selected.endpoint)}>Review command</button>
                ) : (
                  <button type="button" className={BTN.accent} disabled={testing || !selected.enabled} onClick={() => {
                    setTesting(true);
                    window.setTimeout(() => {
                      update({ status: selected.endpoint.endsWith('.invalid') ? 'error' : 'connected', latencyMs: 42, testedAt: Date.now(), tools: selected.probeTools ?? selected.tools });
                      setTesting(false);
                    }, 250);
                  }}> {testing ? 'Testing…' : 'Test connection'}</button>
                )}
                {selected.signIn === 'signed_in' ? <button type="button" className={BTN.quiet} onClick={() => review('Sign out', 'Confirm sign out', () => update({ signIn: 'needs_sign_in', credentialPresent: false }))}>Sign out</button> : null}
                {selected.signIn && selected.signIn !== 'signed_in' ? <button type="button" className={BTN.quiet} onClick={() => update({ signIn: 'signed_in', credentialPresent: true })}>{selected.signIn === 'sign_in_again' ? 'Sign in again' : 'Sign in'}</button> : null}
                <button type="button" className={BTN.quiet} onClick={() => setEditing({ name: selected.name, endpoint: selected.endpoint })}>Edit connection</button>
                <button type="button" className={BTN.quiet} onClick={() => review(selected.enabled ? 'Pause connection' : 'Resume connection', 'Confirm change', () => update({ enabled: !selected.enabled }))}>{selected.enabled ? 'Pause' : 'Resume'}</button>
                <button type="button" className={BTN.ghost} onClick={() => review('Remove connection', 'Confirm removal', () => { onDeleteMcp(selected.id); setServerId(undefined); })}>Remove connection</button>
              </div>
            </section>
          ) : detail === 'Agent access' ? (
            <section className={panel} aria-label="Agent access">
              <p className="text-body-sm text-[var(--ink-secondary)]">Studio gateway grants are separate from shared proxies and native access.</p>
              <fieldset className="space-y-2">
                <legend className="text-body font-semibold">Default harness scope</legend>
                <div className="flex flex-wrap gap-2">
                  {harnesses.map((harness) => {
                    const scope = selected.harnesses ?? harnesses;
                    return <label className="flex items-center gap-2 text-body-sm" key={harness}>
                      <input type="checkbox" checked={scope.includes(harness)} onChange={(event) => update({ harnesses: event.target.checked ? [...scope, harness] : scope.filter((entry) => entry !== harness) })} />
                      {ENGINES[harness].name}
                    </label>;
                  })}
                </div>
              </fieldset>
              {agents.map((agent) => {
                const grant = selected.agentsOff?.includes(agent.id) ? 'exclude' : selected.agentsOn?.includes(agent.id) ? 'include' : 'default';
                const allows = applies(selected, agent);
                const tools = selected.toolsAllowed?.[agent.id];
                const searchOnly = tools?.length === 1 && tools[0] === 'search';
                const setTools = (next?: string[]) => {
                  const toolsAllowed = { ...selected.toolsAllowed };
                  if (next) toolsAllowed[agent.id] = next;
                  else delete toolsAllowed[agent.id];
                  update({ toolsAllowed });
                };
                return (
                  <div className="space-y-2 border-t border-[var(--border-subtle)] pt-3" key={agent.id}>
                    {selected.installedIn?.includes(agent.engine) && <p className="text-body-sm text-[var(--warn)]">Shared proxy in {ENGINES[agent.engine].name} · individual tool limits apply only through the session gateway.</p>}
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-body font-semibold">{agent.name} · {ENGINES[agent.engine].name}</span>
                      <select className={field} aria-label={`Studio grant for ${agent.name}`} value={grant} onChange={(event) => {
                        const agentsOn = (selected.agentsOn ?? []).filter((id) => id !== agent.id);
                        const agentsOff = (selected.agentsOff ?? []).filter((id) => id !== agent.id);
                        if (event.target.value === 'include') agentsOn.push(agent.id);
                        if (event.target.value === 'exclude') agentsOff.push(agent.id);
                        update({ agentsOn, agentsOff });
                      }}>
                        <option value="default">Restore default</option><option value="include">Allow</option><option value="exclude">Exclude</option>
                      </select>
                    </div>
                    <p className="text-body-sm text-[var(--ink-secondary)]">{!allows || !selected.enabled ? 'Excluded from Studio sessions' : searchOnly ? 'Search only via Studio' : tools ? `${tools.length} tools via Studio` : 'All tools via Studio'}</p>
                    {allows && selected.tools.length ? (
                      <div className="flex flex-wrap gap-2">
                        <select className={field} aria-label={`Tools for ${agent.name}`} value={!tools ? 'all' : searchOnly ? 'search' : tools.length ? 'some' : 'none'} onChange={(event) => {
                          switch (event.target.value) {
                            case 'all': setTools(); break;
                            case 'none': setTools([]); break;
                            case 'search': setTools(['search']); break;
                            case 'some': setTools(selected.tools.slice(0, Math.max(1, selected.tools.length - 1))); break;
                          }
                        }}>
                          <option value="all">All tools</option>{selected.tools.includes('search') ? <option value="search">Search only</option> : null}<option value="some">Choose tools</option><option value="none">No tools</option>
                        </select>
                        {onViewAgent ? <button type="button" className={BTN.link} onClick={() => onViewAgent(agent.id, selected.id)}>View {agent.name}’s tools</button> : null}
                        {tools && tools.length > 0 ? selected.tools.map((tool) => <label key={tool} className="flex items-center gap-2 text-body-sm">
                          <input type="checkbox" checked={tools.includes(tool)} onChange={(event) => setTools(event.target.checked ? [...tools, tool] : tools.filter((entry) => entry !== tool))} />{tool}
                        </label>) : null}
                      </div>
                    ) : null}
                  </div>
                );
              })}
            </section>
          ) : (
            <section className={panel} aria-label="Harness sync">
              <p className="text-body-sm text-[var(--ink-secondary)]">Install a shared Studio proxy for use outside Studio. Each native original remains independent.</p>
              {harnesses.map((harness) => {
                const name = ENGINES[harness].name;
                const enabled = selected.installedIn?.includes(harness);
                const drift = selected.installDrift?.includes(harness);
                const unavailable = harness === 'gemini';
                return (
                  <div key={harness} className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-3">
                    <div><h4 className="text-body font-semibold">{name}</h4><p className={`text-body-sm ${drift ? 'text-[var(--warn)]' : enabled ? 'text-[var(--ok)]' : 'text-[var(--ink-secondary)]'}`}>{unavailable ? 'Unavailable' : drift ? (enabled ? 'Drift · managed entry changed' : 'Drift · cleanup pending') : enabled ? 'Synced' : 'Off'}</p></div>
                    {unavailable ? null : <div className="flex flex-wrap gap-2">
                      {drift ? <button type="button" className={BTN.accent} onClick={() => sync(harness, enabled ? 're-sync' : 'cleanup')}>{enabled ? `Re-sync ${name}` : `Retry cleanup in ${name}`}</button>
                        : <button type="button" className={BTN.quiet} disabled={!enabled && selected.commandConfirmed === false && selected.transport === 'stdio'} onClick={() => sync(harness, enabled ? 'remove' : 'install')}>{enabled ? `Remove from ${name}` : `Install in ${name}`}</button>}
                      {enabled && !drift ? <button type="button" className={BTN.ghost} onClick={() => { setNotice(''); update({ installDrift: [...(selected.installDrift ?? []), harness] }); }}>Simulate drift in {name}</button> : null}
                    </div>}
                  </div>
                );
              })}
              <p className="text-body-sm text-[var(--ink-muted)]">OpenCode, Kimi and Copilot support discovery only. Installation is unavailable.</p>
            </section>
          )}
        </div>
      ) : (
        <>
          <nav aria-label="Apps & MCP sections" className="flex flex-wrap gap-2">
            {sections.map((tab) => <button key={tab} type="button" className={tab === section ? activeSection : BTN.ghost} aria-current={tab === section ? 'page' : undefined} onClick={() => chooseSection(tab)}>{tab}</button>)}
          </nav>
          {section === 'Found in harnesses' ? (
            <FoundInHarnesses kind="mcp" studioIds={mcpServers.filter(({ source }) => source).map(({ id }) => id)} outcomes={outcomes} inlineReview
              studioMatches={found.filter((item) => mcpServers.some((server) => server.name.toLowerCase() === item.name.toLowerCase() || server.name.toLowerCase().startsWith(`${item.name.toLowerCase()} `))).map(({ id }) => id)}
              onOutcome={(id, outcome) => {
                simulatedSourceOutcomes = { ...simulatedSourceOutcomes, [id]: outcome };
                setOutcomes(simulatedSourceOutcomes);
              }} onImport={importServer} />
          ) : section === 'Studio managed' ? (
            <ul className="space-y-2" aria-label="Studio managed connections">
              {mcpServers.map((server) => (
                <li key={server.id} className="flex flex-wrap items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
                  <AppTile name={server.name} />
                  <span className="min-w-0 flex-1"><strong className="block text-body">{server.name}</strong><span className="text-body-sm text-[var(--ink-secondary)]">{server.transport.toUpperCase()} · {server.enabled ? server.status === 'paused' ? 'Untested' : server.status : 'Paused'}</span></span>
                  <button type="button" className={BTN.quiet} aria-label={`Review ${server.name}`} onClick={() => open(server.id)}>Review</button>
                </li>
              ))}
            </ul>
          ) : manual ? (
            <form className={panel} onSubmit={(event) => {
              event.preventDefault();
              const form = new FormData(event.currentTarget);
              const name = String(form.get('name')).trim();
              const endpoint = String(form.get('endpoint')).trim();
              if (!name || !endpoint) return;
              const id = `mcp-${Date.now()}`;
              onAddMcp({ id, name, endpoint, transport: form.get('transport') as McpServer['transport'], enabled: true, status: 'paused', latencyMs: 0, tools: [], probeTools: ['search'], commandConfirmed: false, description: '' });
              setManual(false);
              open(id);
            }}>
              <h3 className="text-heading font-semibold">Manual setup</h3>
              <p className="text-body-sm text-[var(--ink-secondary)]">Initial Studio scope: all harnesses. Review a local command before testing or installing it.</p>
              <label className="grid gap-1">Name<input className={field} name="name" required /></label>
              <label className="grid gap-1">Transport<select className={field} name="transport"><option value="http">HTTP</option><option value="sse">SSE</option><option value="stdio">Local stdio</option></select></label>
              <label className="grid gap-1">Endpoint or command<input className={field} name="endpoint" required /></label>
              <div className="flex flex-wrap gap-2"><button type="button" className={BTN.ghost} onClick={() => setManual(false)}>Back to apps</button><button type="submit" className={BTN.accent}>Save connection</button></div>
            </form>
          ) : (
            <div className="space-y-3">
              <ConnectorCatalog inline agents={agents} onClose={() => chooseSection('Studio managed')} onSaved={(app, allowed, tools) => {
                const existing = mcpServers.find((server) => server.id === `catalog-${app.id}`);
                const server: McpServer = { id: `catalog-${app.id}`, name: app.name, transport: 'http', endpoint: app.id.startsWith('custom-') ? app.line : 'https://mcp.example.test/mcp', enabled: true, status: 'paused', latencyMs: 0, tools: [], probeTools: app.tools, description: app.line, harnesses: [], agentsOn: allowed, toolsAllowed: Object.fromEntries(allowed.map((agentId) => [agentId, tools])), signIn: app.signIn === 'none' ? undefined : 'signed_in', credentialPresent: app.signIn !== 'none' };
                if (existing) onUpdateMcp({ ...server, ...existing, agentsOn: allowed, toolsAllowed: server.toolsAllowed });
                else onAddMcp(server);
                open(server.id);
              }} />
              <button type="button" className={BTN.quiet} onClick={() => setManual(true)}>Manual setup</button>
            </div>
          )}
        </>
      )}
    </div>
  );
}
