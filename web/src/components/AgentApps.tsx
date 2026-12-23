import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from 'virtual:legos-design-system';
import { errorText, patchMcpServer, scopeGrantsAgent, setAgentAccess, type Client, type Page, type Schema } from '../lib/client';
import { DELIVERY, HARNESS_NAMES } from './CapabilitiesSettings';

type Resource = Schema['ManagedCapabilityRef'];
type Server = Schema['McpServer'];
type Skill = Schema['SkillVersion'] & { private_agent_id?: string | null };
type Agent = Schema['Agent'];
type Capabilities = Schema['AgentCapabilities'];
type Discovery = Schema['HarnessDiscovery'];
type NativeSource = Pick<Schema['HarnessFoundSource'], 'source_id' | 'harness' | 'access'>;
type NativeItem = { name: string; sources: NativeSource[] };
type Evidence = {
  servers?: Server[];
  skills?: Skill[];
  resolvedSkills?: Schema['AgentSkill'][];
  report?: Capabilities;
  gateway?: Schema['GatewayState'];
  native?: NativeItem[];
};

const muted = 'text-body-sm text-[var(--ink-muted)]';
const chatNames: Record<Schema['CapabilityChatKind'], string> = {
  home: 'Home chat', agent_chat: 'Direct chat', session: 'Workspace session', issue: 'Goal job',
};
function evidenceValue<T>(result: PromiseSettledResult<{ data: T }>) {
  return result.status === 'fulfilled' ? result.value.data : undefined;
}

function NextSession({ item, installed }: { item?: Schema['AgentCapability']; installed?: Schema['AgentCapability'] }) {
  return <p className={muted}>Next session · {item ? DELIVERY[item.delivery] : installed ? 'Harness installation reported · loading depends on the harness' : 'Unknown'}
    {(item?.reason || installed?.reason) && ` · ${item?.reason || installed?.reason}`}</p>;
}

function Paths({ install, native, skill = false }: {
  install?: Schema['HarnessState']; native?: NativeSource; skill?: boolean;
}) {
  return <>
    {install && (install.enabled || install.status === 'drift') &&
      <p className={muted}>{HARNESS_NAMES[install.harness]} {skill ? 'shared skill directory' : 'shared proxy'} · {
        !install.enabled ? 'Cleanup pending' : install.status === 'synced' ? 'Installation synced' : install.status === 'drift' ? 'Installation drift'
          : install.status === 'unsupported' ? 'Installation unsupported' : 'Installation status unavailable'
      }</p>}
    <p className={muted}>{native ? `${HARNESS_NAMES[native.harness]} ${native.access === 'inherited' ? 'inherited source' : 'original'} detected · access may be broader`
      : 'Native access unknown'}</p>
  </>;
}

export function AgentApps({ api, agent, chatKind, refresh, resource, onManage, onAdd }: {
  api: Client;
  agent: Agent;
  chatKind: Schema['CapabilityChatKind'];
  refresh: number;
  resource?: Resource;
  onManage: (resource: Resource) => void;
  onAdd: () => void;
}) {
  const id = agent.id;
  const [loaded, setLoaded] = useState<{ owner: string; engine: Agent['engine_id']; chat: typeof chatKind; evidence: Evidence }>();
  const [retry, setRetry] = useState(0);
  const [saving, setSaving] = useState<string>();
  const [error, setError] = useState('');
  const selectedRow = useRef<HTMLElement>(null);
  const evidence = loaded?.owner === id && loaded.engine === agent.engine_id && loaded.chat === chatKind ? loaded.evidence : undefined;

  useEffect(() => {
    if (!id) return;
    let active = true;
    void Promise.allSettled([
      api.request<Page<Server>>('/mcp-servers'),
      api.request<Page<Skill>>('/skills'),
      api.request<Page<Schema['AgentSkill']>>(`/agents/${encodeURIComponent(id)}/skills`),
      api.request<Capabilities>(`/agents/${encodeURIComponent(id)}/capabilities?chat_kind=${chatKind}`).then((snapshot) => {
        if (snapshot.data.agent_id !== id || snapshot.data.chat_kind !== chatKind) {
          throw new Error('The reported access belongs to a different agent or chat.');
        }
        return snapshot;
      }),
      api.request<Schema['GatewayState']>('/gateway'),
      api.request<Discovery>('/harness/found'),
    ]).then(([servers, skills, resolvedSkills, report, gateway, native]) => {
      if (!active) return;
      setLoaded({ owner: id, engine: agent.engine_id, chat: chatKind, evidence: {
        servers: evidenceValue(servers)?.items,
        skills: evidenceValue(skills)?.items?.filter((skill) => !skill.private_agent_id || skill.private_agent_id === id),
        resolvedSkills: evidenceValue(resolvedSkills)?.items,
        report: evidenceValue(report),
        gateway: evidenceValue(gateway),
        native: evidenceValue(native)?.items.map(({ name, sources }) => ({
          name, sources: sources.map(({ source_id, harness, access }) => ({ source_id, harness, access })),
        })),
      } });
    });
    return () => { active = false; };
  }, [api, id, chatKind, agent.engine_id, refresh, retry]);

  const { report, gateway, native } = evidence ?? {};
  const items = report?.items ?? [];
  const harness = report?.harness;
  const servers = (evidence?.servers ?? []).filter((server) => server.id);
  const skills = (evidence?.skills ?? []).filter((skill) => skill.slug && (
    skill.assigned_agent_ids?.includes(id) ||
    skill.private_agent_id === id ||
    (resource?.kind === 'skill' && resource.id === skill.slug)
  ));
  const namedSkills = skills.map((skill) => {
    const resolved = evidence?.resolvedSkills?.find((entry) => entry.slug === skill.slug);
    return { skill, resolved, name: resolved?.name ?? skill.name ?? skill.slug!, owned: skill.private_agent_id === id };
  });
  const selectedAvailable = resource && (resource.kind === 'server'
    ? servers.some((server) => server.id === resource.id)
    : skills.some((skill) => !skill.private_agent_id && skill.slug === resource.id));

  useEffect(() => {
    if (selectedAvailable) selectedRow.current?.querySelector('button')?.focus();
  }, [selectedAvailable, resource?.kind, resource?.id]);

  const scopedAgent = harness ? { ...agent, engine_id: `eng_${harness}` } : agent;
  const byResource = (ref: Resource) => items.filter((item) => item.managed?.kind === ref.kind && item.managed.id === ref.id);
  const builtIn = items.filter((item) => item.origin === 'builtin');
  const reportedPrivate = items.filter((item) => item.origin === 'private');
  const reportedNative = items.filter((item) => item.origin === 'native');
  const original = (provenance?: Schema['CapabilityProvenance']) => native?.flatMap((item) => item.sources)
    .find((source) => source.source_id === provenance?.source_id);
  const matches = new Set([...servers, ...skills].map(({ provenance }) => provenance?.source_id));
  const independent = native?.flatMap(({ name, sources }) => sources
    .filter((source) => source.harness === harness && !matches.has(source.source_id))
    .map((source) => ({ ...source, name }))) ?? [];

  async function saveGrant(server: Server, grant: 'include' | 'exclude' | 'default') {
    if (!id || !server.id || saving) return;
    setSaving(server.id);
    setError('');
    try {
      if (grant === 'default') {
        const scope = server.scope ?? { harnesses: 'all' as const, agents: {} };
        const agents = { ...scope.agents };
        delete agents[id];
        await patchMcpServer(api, server.id, { scope: { ...scope, agents } }, server);
      } else {
        await setAgentAccess(api, server, id, grant === 'include');
      }
      setRetry((count) => count + 1);
    } catch (error) {
      setError(errorText(error));
    } finally {
      setSaving(undefined);
    }
  }

  function card(ref: Resource, name: string, children: ReactNode, privateSkill = false) {
    const selected = !privateSkill && ref.kind === resource?.kind && ref.id === resource.id;
    return <section key={`${ref.kind}:${ref.id}`} aria-label={name} ref={selected ? selectedRow : undefined}
      className={`space-y-2 rounded-ds-sm border p-3 ${selected ? 'border-[var(--accent)] bg-[var(--accent-tint)]' : 'border-[var(--border-subtle)]'}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="break-words text-body font-semibold">{name}</h4>
        {!privateSkill && <Button variant="quiet" size="sm"
          onClick={() => onManage(ref)}>Manage {name} in Studio</Button>}
      </div>
      {children}
    </section>;
  }

  if (!id) return <p role="status" className={muted}>Agent capabilities unavailable.</p>;
  return <section className="space-y-4" aria-label="Apps &amp; skills">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <p className={muted}>{chatNames[chatKind]} · Next session for {agent.name}</p>
      {!agent.archived && <Button variant="quiet" size="sm" icon="plus" onClick={onAdd}>Add apps</Button>}
    </div>
    <p className={muted}>Studio grants apply through the session gateway. Shared proxy and native access follow the harness configuration.</p>
    {error && <p role="alert" className={muted}>{error}</p>}
    {!evidence ? <p role="status" className={muted}>Loading apps and skills…</p> : <>
      {(!evidence.servers || !evidence.skills || !report || !gateway || !native) &&
        <div className="flex flex-wrap items-center gap-2">
          <p role="status" className={muted}>{[
            !evidence.servers && 'Connections unavailable',
            !evidence.skills && 'Skills unavailable',
            !report && 'Next-session delivery unavailable',
            !gateway && 'Shared installation status unavailable',
            !native && 'Native discovery unavailable',
          ].filter(Boolean).join(' · ')}</p>
          <Button variant="quiet" size="sm" onClick={() => setRetry((count) => count + 1)}>Retry apps and skills</Button>
        </div>}
      {resource && !selectedAvailable && <p className={muted}>The selected resource is unavailable.</p>}
      <h3 className="text-heading font-semibold">Apps &amp; MCP</h3>
      {evidence.servers && !servers.length && <p className={muted}>No Studio connections.</p>}
      {servers.map((server) => {
        const serverId = server.id!;
        const name = server.name || 'Unnamed connection';
        const ref = { kind: 'server', id: serverId } as const;
        const allowed = scopeGrantsAgent(server.scope, scopedAgent);
        const tools = server.tools_allowed?.[id];
        const override = server.scope?.agents?.[id];
        const install = gateway?.servers[serverId]?.find((state) => state.harness === harness);
        const routes = byResource(ref);
        return card(ref, name, <>
          <p className={muted}>{!allowed ? 'Excluded from Studio sessions' : !Array.isArray(tools) ? 'All tools via Studio'
            : !tools.length ? 'No tools via Studio' : `${tools.length} selected ${tools.length === 1 ? 'tool' : 'tools'} via Studio`}
            {' · '}{override ? 'Agent override' : 'Default harness scope'}
            {server.enabled === false ? ' · Paused' : ''}</p>
          {allowed && Array.isArray(tools) && tools.length > 0 && <p className="break-words text-mono-sm">{tools.join(', ')}</p>}
          <NextSession item={routes.find((item) => item.delivery !== 'harness_install')} installed={routes.find((item) => item.delivery === 'harness_install')} />
          <Paths install={install} native={original(server.provenance)} />
          {!agent.archived && <label className="flex flex-wrap items-center gap-2 text-body-sm">
            Studio grant
            <select aria-label={`Studio grant for ${name}`} value={override ?? 'default'} disabled={Boolean(saving)}
              className="rounded-ds-sm border border-[var(--line)] bg-[var(--surface)] px-2 py-1"
              onChange={(event) => void saveGrant(server, event.currentTarget.value as 'include' | 'exclude' | 'default')}>
              <option value="default">Restore default</option>
              <option value="include">Allow</option>
              <option value="exclude">Exclude</option>
            </select>
          </label>}
        </>);
      })}
      <h3 className="text-heading font-semibold">Skills</h3>
      {evidence.skills && !skills.length && <p className={muted}>No skills assigned.</p>}
      {namedSkills.map(({ skill, resolved, name, owned }) => {
        const slug = skill.slug!;
        const ref = { kind: 'skill', id: slug } as const;
        const assigned = skill.assigned_agent_ids?.includes(id);
        const install = !owned ? gateway?.skills[slug]?.find((state) => state.harness === harness) : undefined;
        let routes = byResource(ref);
        if (owned) {
          const matching = reportedPrivate.filter((candidate) => candidate.kind === 'skill' && candidate.name === name);
          const owners = namedSkills.filter((entry) => entry.owned && entry.name === name);
          routes = matching.length === 1 && owners.length === 1 ? matching : [];
        }
        const item = routes.find((entry) => entry.delivery !== 'harness_install');
        const installed = routes.find((entry) => entry.delivery === 'harness_install');
        const assignedHash = agent.skills?.find((entry) => entry.startsWith(`${slug}@`))?.split('@')[1];
        const reviewedHash = resolved?.hash ?? assignedHash;
        const trust = resolved?.trust ?? (assignedHash && assignedHash !== skill.hash ? undefined : skill.trust);
        return card(ref, item?.name ?? installed?.name ?? name, <>
          <p className={muted}>{owned ? 'Private · Agent folder' : assigned ? 'Shared assignment' : 'Not assigned'}
            {' · '}{trust === 'exec' ? 'Executable' : trust === 'text' ? 'Text only' : 'Trust unknown'}
            {reviewedHash && <> · Version <span className="break-all text-mono-sm">{reviewedHash}</span></>}
            {resolved?.trust === 'exec' ? resolved.confirmed ? ' · Version approved' : ' · Version approval required' : ''}
            {skill.enabled === false ? ' · Paused' : ''}</p>
          {!owned && <p className={muted}>{scopeGrantsAgent(skill.scope, scopedAgent) ? 'Allowed in Studio scope' : 'Excluded from Studio scope'}
            {' · '}{skill.scope?.agents?.[id] ? 'Agent override' : 'Default harness scope'}</p>}
          <NextSession item={item} installed={installed} />
          {!owned && <Paths skill install={install} native={original(skill.provenance)} />}
        </>, owned);
      })}
      {independent.length > 0 && <details>
        <summary className="cursor-pointer text-body font-semibold">Other sources in {harness && HARNESS_NAMES[harness]}</summary>
        <ul className="space-y-1 pt-2">
          {independent.map((source) => <li key={source.source_id} className={muted}>{source.name} · {source.access === 'inherited' ? 'Inherited' : 'Detected'} · Native access unknown</li>)}
        </ul>
      </details>}
      {reportedNative.length > 0 && <details>
        <summary className="cursor-pointer text-body font-semibold">Reported native sources</summary>
        <ul className="space-y-1 pt-2">
          {reportedNative.map((item, index) => <li key={item.source_id ?? index} className={muted}>{item.name} · {DELIVERY[item.delivery]}
            {item.reason && ` · ${item.reason}`}</li>)}
        </ul>
      </details>}
      {builtIn.length > 0 && <details>
        <summary className="cursor-pointer text-body font-semibold">Built-in tools</summary>
        <ul className="space-y-1 pt-2">
          {builtIn.map((item) => <li key={item.name}>
            <span className="text-body-sm font-medium">{item.name}</span>
            <NextSession item={item} />
            {item.tools?.length ? <p className="break-words text-mono-sm">{item.tools.join(', ')}</p> : null}
          </li>)}
        </ul>
      </details>}
    </>}
  </section>;
}
