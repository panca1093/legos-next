import { useEffect, useRef, useState } from 'react';
import { ArrowLeft } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { connectionHealth, errorText, patchMcpServer, scopeGrantsAgent, setAgentTools, type Client, type Schema } from '../lib/client';
import { AppTile, McpOAuthSignIn } from './ConnectorSteps';
import { originalLine, ScopeEditor, SourceComparison, type AgentLink, type SourceScan } from './CapabilitiesSettings';
import { HarnessAssignments } from './HarnessAssignments';

const sections = ['Connection', 'Agent access', 'Harness sync'] as const;
type Review = 'Confirm command' | 'Save changes' | 'Confirm sign out' | 'Confirm removal' | { server: Server; enabled: boolean };
type Server = Schema['McpServer'];

export function ConnectionDetails({ initialAgentId, onViewAgent, api, server, agents, states, nativeSource, scanStatus, scan, onRefreshScan, onChange, onBack, syncHarness }: AgentLink & {
  api: Client;
  server: Server;
  agents: Schema['Agent'][];
  nativeSource?: Schema['HarnessFoundSource'];
  scanStatus?: Schema['DiscoveryObservation']['status'];
  scan?: SourceScan;
  onRefreshScan: () => void;
  states?: Schema['HarnessState'][];
  onChange: () => void;
  onBack: () => void;
  syncHarness: (resource: string, harness: Schema['HarnessState']['harness'], enabled: boolean) => Promise<void>;
}) {
  const [section, setSection] = useState<typeof sections[number]>(initialAgentId ? 'Agent access' : 'Connection');
  const [review, setReview] = useState<Review>();
  const [draft, setDraft] = useState<{ original: Server; name: string; endpoint: string }>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, []);
  const { id, name, endpoint, transport, sign_in: auth } = server;
  const resource = `/mcp-servers/${id}`;
  const unconfirmed = transport === 'stdio' && !server.confirmed;
  const affected = agents.filter((agent) => scopeGrantsAgent(server.scope, agent)).map((agent) => agent.name);
  const installed = states?.filter((state) => state.enabled || state.status === 'drift').map((state) => state.harness);
  const health = connectionHealth(server);
  const changes: { name?: string; endpoint?: string } = {};
  const draftName = draft?.name.trim();
  const draftEndpoint = draft?.endpoint.trim();
  if (draftName && draftName !== draft.original.name?.trim()) changes.name = draftName;
  if (draftEndpoint && draftEndpoint !== draft.original.endpoint?.trim()) changes.endpoint = draftEndpoint;
  const draftConflict = draft && (['name', 'endpoint'] as const)
    .find((field) => field in changes && server[field] !== draft.original[field]);
  const canSaveDraft = Boolean(draftName && draftEndpoint && (changes.name || changes.endpoint) && !draftConflict);

  async function run(action: Review | 'Test') {
    if (!id || busy) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      if (action === 'Test') {
        const { data } = await api.request<{ ok: boolean; error?: string }>(resource + '/test', 'POST');
        if (!data.ok) setError(data.error || 'The server did not respond.');
      } else if (action === 'Confirm sign out') {
        await api.request(resource + '/sign-in', 'DELETE');
      } else if (action === 'Confirm removal') {
        await api.request(resource, 'DELETE');
        onBack();
      } else if (action === 'Confirm command') {
        const fresh = await api.request<Server>(resource);
        await api.request(resource + '/confirm', 'POST', { endpoint, transport }, fresh.etag ? { 'If-Match': fresh.etag } : undefined);
        setNotice('Confirmed stdio command.');
      } else if (action === 'Save changes' && draft) {
        if (!canSaveDraft) return;
        await patchMcpServer(api, id, changes, draft.original);
        setDraft(undefined);
      } else if (typeof action === 'object') {
        await patchMcpServer(api, id, { enabled: action.enabled }, action.server);
      }
      setReview(undefined);
      onChange();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  return <div className="space-y-4">
    <button type="button" data-ds-raw="Back to managed connections" className="flex items-center gap-2 text-body-sm text-[var(--ink-secondary)] hover:text-[var(--accent)]" onClick={onBack}>
      <ArrowLeft size={16} aria-hidden />Back to Apps &amp; MCP
    </button>
    <div className="flex items-center gap-3"><AppTile name={name || ''} /><h3 ref={heading} tabIndex={-1} className="break-all text-heading font-semibold">{name}</h3></div>
    <p className="text-body-sm text-[var(--ink-secondary)]">{originalLine(nativeSource?.harness ?? server.provenance?.harness,
      nativeSource ? 'observed' : server.provenance && scanStatus === 'complete' ? 'missing' : undefined)}. {nativeSource
      ? 'A second installation may duplicate access. Studio grants do not limit the original.'
      : 'Studio grants apply only to Studio sessions.'}</p>
    {id && <SourceComparison resource={{ kind: 'server', id }} name={name || id} provenance={server.provenance} scan={scan} onRefresh={onRefreshScan} />}
    <nav aria-label="Connection sections" className="flex flex-wrap gap-2">
      {sections.map((tab) => <button key={tab} data-ds-raw="Connection section" type="button" aria-current={tab === section ? 'page' : undefined}
        className="rounded-ds-sm px-3 py-2 text-body-sm font-medium hover:bg-[var(--surface-hover)] aria-[current=page]:bg-[var(--accent-tint)] aria-[current=page]:text-[var(--accent)]"
        onClick={() => { setSection(tab); setReview(undefined); setError(''); setNotice(''); }}>{tab}</button>)}
    </nav>
    {error && <p role="alert" className="break-words text-body-sm text-[var(--danger)]">{error}</p>}
    {notice && <p role="status" className="text-body-sm">{notice}</p>}
    {section === 'Connection' && <section aria-label="Connection" className="space-y-4 rounded-ds-md border border-[var(--border-subtle)] p-4 text-body-sm">
      {draftConflict && <p role="alert" className="text-[var(--danger)]">The saved {draftConflict} changed while you were editing. Reopen the editor to review the saved value.</p>}
      {review ? <>
        <h4 className="text-body font-semibold">{typeof review === 'object' ? review.enabled ? 'Resume connection' : 'Pause connection' : review === 'Confirm command' ? 'Review local command' : review === 'Save changes' ? 'Review connection changes' : review === 'Confirm removal' ? 'Remove connection' : 'Sign out'}</h4>
        {review === 'Save changes' && changes.name && <p className="break-all">Name · {changes.name}</p>}
        {review === 'Save changes' && changes.endpoint && <>
          <p className="break-all">Endpoint or command · {changes.endpoint}</p>
          <p>Changing the endpoint clears saved credentials and test results. Local commands require confirmation again.</p>
        </>}
        {review === 'Confirm command' && <pre className="whitespace-pre-wrap break-all text-mono">{endpoint}</pre>}
        <p>Agents in scope · {affected.join(', ') || 'None'}</p>
        <p>Harness installations and drift · {installed ? installed.join(', ') || 'None' : 'Unknown'}</p>
        <div className="flex flex-wrap gap-2">
          <Button variant="quiet" disabled={busy} onClick={() => { setReview(undefined); setError(''); }}>Cancel</Button>
          <Button variant="accent" disabled={busy || (review === 'Save changes' && !canSaveDraft)} onClick={() => void run(review)}>{typeof review === 'object' ? 'Confirm change' : review}</Button>
        </div>
      </> : draft ? <>
        <Field label="Name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
        <Field label="Endpoint or command" value={draft.endpoint} onChange={(e) => setDraft({ ...draft, endpoint: e.target.value })} />
        <div className="flex gap-2">
          <Button variant="quiet" onClick={() => { setDraft(undefined); setError(''); }}>Cancel</Button>
          <Button variant="accent" disabled={!canSaveDraft} onClick={() => { setReview('Save changes'); setError(''); }}>Review changes</Button>
        </div>
      </> : <>
        <p className="break-all"><strong className="uppercase">{transport}</strong> · {endpoint}</p>
        {server.description && <p className="break-words text-[var(--ink-secondary)]">{server.description}</p>}
        <p>{auth === 'signed_in' ? 'Signed in' : server.has_authorization || server.has_env || server.has_headers ? 'Credential present' : 'No credential recorded'}</p>
        <p role="status" className="font-medium">{health}</p>
        <p className="break-words">{server.tools?.length ? <>Tools · {server.tools.map((tool) => <span key={tool} className="mr-2 text-mono-sm">{tool}</span>)}</> : server.status === 'connected' && server.latency_ms != null ? 'No tools returned' : 'Tool inventory unavailable'}</p>
        {unconfirmed && <p className="text-[var(--warn)]">Confirmation required before starting local command</p>}
        {id && (auth === 'needs_sign_in' || auth === 'sign_in_again' || auth === 'waiting') &&
          <McpOAuthSignIn api={api} name={name || id} label={auth === 'needs_sign_in' ? 'Sign in' : 'Sign in again'}
            ensureServer={async () => id} busy={busy} setBusy={setBusy}
            onStart={() => { setError(''); setNotice(''); }} onSignedIn={onChange} />}
        <div className="flex flex-wrap gap-2">
          {unconfirmed && <Button variant="accent" onClick={() => setReview('Confirm command')}>Review command</Button>}
          <Button variant="quiet" disabled={busy || unconfirmed || !server.enabled || Boolean(auth && auth !== 'signed_in')} onClick={() => void run('Test')}>Test connection</Button>
          {auth === 'signed_in' && <Button variant="quiet" onClick={() => setReview('Confirm sign out')}>Sign out</Button>}
          <Button variant="quiet" onClick={() => setDraft({ original: server, name: name || '', endpoint: endpoint || '' })}>Edit connection</Button>
          <Button variant="quiet" onClick={() => setReview({ server, enabled: !server.enabled })}>{server.enabled ? 'Pause' : 'Resume'}</Button>
          <Button variant="quiet" onClick={() => setReview('Confirm removal')}>Remove connection</Button>
        </div>
      </>}
    </section>}
    {id && section === 'Agent access' && <ScopeEditor initialAgentId={initialAgentId} onViewAgent={onViewAgent} disabled={!server.enabled} installStates={states} scope={server.scope} agents={agents} tools={server.tools} toolsAllowed={server.tools_allowed}
      onScope={async (scope) => { await patchMcpServer(api, id, { scope }, server); onChange(); }}
      onTools={async (agentId, next, reviewed) => {
        try { await setAgentTools(api, id, agentId, next, reviewed); }
        finally { onChange(); }
      }} />}
    {id && section === 'Harness sync' && <HarnessAssignments name={name || id} states={states} blockEnable={unconfirmed || !server.enabled} enableBlockedReason={unconfirmed ? 'Confirm the local command before installation.' : 'Resume the connection before installation.'}
      onChange={(harness, enabled) => syncHarness(resource, harness, enabled)} />}
  </div>;
}
