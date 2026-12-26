import { useEffect, useRef, useState, type ReactNode } from 'react';
import { BookOpen, Plug } from 'lucide-react';
import { Button, IconButton, Select } from 'virtual:legos-design-system';
import { errorText, patchMcpServer, scopeGrantsAgent, setAgentAccess, type Client, type Page, type Schema } from '../../lib/client';
import { DELIVERY, installLine, nativeEvidence, NativeSources } from '../connections/CapabilitiesSettings';
import { AppTile } from '../connections/ConnectorSteps';
import { EmptyState, SettingsGroup, SettingsRow, SettingsTile } from '../ui/SettingsControls';

type Resource = Schema['ManagedCapabilityRef'];
type Server = Schema['McpServer'];
type Skill = Schema['SkillVersion'] & { private_agent_id?: string | null };
type Agent = Schema['Agent'];
type Capabilities = Schema['AgentCapabilities'];
type Evidence = {
  servers?: Server[];
  skills?: Skill[];
  resolvedSkills?: Schema['AgentSkill'][];
  report?: Capabilities;
  gateway?: Schema['GatewayState'];
};

const muted = 'text-body-sm text-[var(--ink-muted)]';
const chatNames: Record<Schema['CapabilityChatKind'], string> = {
  home: 'Home chat', agent_chat: 'Direct chat', session: 'Workspace session', issue: 'Goal job',
};
function evidenceValue<T>(result: PromiseSettledResult<{ data: T }>) {
  return result.status === 'fulfilled' ? result.value.data : undefined;
}

function NextSession({ item, installed }: { item?: Schema['AgentCapability']; installed?: Schema['AgentCapability'] }) {
  return <p>Next session · {item ? DELIVERY[item.delivery] : installed ? 'Harness installation reported · loading depends on the harness' : 'Unknown'}
    {(item?.reason || installed?.reason) && ` · ${item?.reason || installed?.reason}`}</p>;
}

const GRANTS = [
  { id: 'default', label: 'Default', note: 'Follows the app’s own setting' },
  { id: 'include', label: 'Allowed', note: 'Can use it in Studio' },
  { id: 'exclude', label: 'Blocked', note: 'Cannot use it in Studio' },
];

export function AgentApps({ api, agent, chatKind: initialKind, refresh, resource, onManage, onAdd }: {
  api: Client;
  agent: Agent;
  chatKind: Schema['CapabilityChatKind'];
  refresh: number;
  resource?: Resource;
  onManage: (resource: Resource) => void;
  onAdd: () => void;
}) {
  const id = agent.id;
  const [chatKind, onChatKind] = useState(initialKind);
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
    ]).then(([servers, skills, resolvedSkills, report, gateway]) => {
      if (!active) return;
      setLoaded({ owner: id, engine: agent.engine_id, chat: chatKind, evidence: {
        servers: evidenceValue(servers)?.items,
        skills: evidenceValue(skills)?.items?.filter((skill) => !skill.private_agent_id || skill.private_agent_id === id),
        resolvedSkills: evidenceValue(resolvedSkills)?.items,
        report: evidenceValue(report),
        gateway: evidenceValue(gateway),
      } });
    });
    return () => { active = false; };
  }, [api, id, chatKind, agent.engine_id, agent.skills?.join(), refresh, retry]);

  const { report, gateway } = evidence ?? {};
  const scan = report?.native_observation?.status;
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
  const paths = (ref: Resource, name: string, provenance?: Schema['CapabilityProvenance']) => {
    const item = byResource(ref)[0];
    const install = item?.installation
      ?? gateway?.[ref.kind === 'server' ? 'servers' : 'skills'][ref.id]?.find((state) => state.harness === harness);
    const original = item?.source_observation
      ?? reportedNative.find((found) => provenance && found.source_id === provenance.source_id)?.source_observation;
    // A completed scan that found nothing says nothing; missing evidence still reads as unknown.
    return [installLine(install, ref.kind), ...nativeEvidence(report ?? {}, ref, name, original).filter((line) => !/^No .* native source found$/.test(line))]
      .map((line) => line && <p key={line}>{line}</p>);
  };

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

  function row(ref: Resource, name: string, media: ReactNode, detail: ReactNode, control?: ReactNode, privateSkill = false) {
    const selected = !privateSkill && ref.kind === resource?.kind && ref.id === resource.id;
    return <section key={`${ref.kind}:${ref.id}`} aria-label={name} ref={selected ? selectedRow : undefined}
      className={`rounded-ds-sm transition-colors ${selected ? 'bg-[var(--accent-tint)]' : 'hover:bg-[var(--surface-hover)]'}`}>
      <SettingsRow media={media} detail={detail} label={privateSkill ? name
        : <button type="button" data-ds-raw="name that opens Studio settings" aria-label={`Manage ${name} in Studio`} title={`Manage ${name} in Studio`} onClick={() => onManage(ref)}
          className="break-words rounded-ds-xs text-left font-medium hover:underline focus-visible:outline-2 focus-visible:outline-[var(--accent)]">{name}</button>}>
        {control}
      </SettingsRow>
    </section>;
  }

  if (!id) return <p role="status" className={muted}>Agent capabilities unavailable.</p>;
  return <section className="space-y-4" aria-label="Apps &amp; skills">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <Select label="Chat" align="left" value={chatKind} onChange={(next: string) => onChatKind(next as typeof chatKind)}
        options={[initialKind, 'session' as const, 'issue' as const].map((kind) => ({ id: kind, label: chatNames[kind] }))} />
      {!agent.archived && <IconButton icon="plus" label="Add apps" reveal onClick={onAdd} />}
    </div>
    <p className={muted}>Applies to {agent.name}’s next session. Studio grants don’t change the harness’s own access.</p>
    {error && <p role="alert" className={muted}>{error}</p>}
    {!evidence ? <p role="status" className={muted}>Loading apps and skills…</p> : <>
      {(!evidence.servers || !evidence.skills || !report || !gateway || scan === 'partial' || scan === 'unavailable') &&
        <div className="flex flex-wrap items-center gap-2">
          <p role="status" className={muted}>{[
            !evidence.servers && 'Connections unavailable',
            !evidence.skills && 'Skills unavailable',
            !report && 'Next-session delivery unavailable',
            !gateway && 'Shared installation status unavailable',
            scan === 'unavailable' && 'Native discovery unavailable',
            scan === 'partial' && 'Native discovery incomplete',
          ].filter(Boolean).join(' · ')}</p>
          <Button variant="quiet" size="sm" onClick={() => setRetry((count) => count + 1)}>Retry apps and skills</Button>
        </div>}
      {resource && !selectedAvailable && <p className={muted}>The selected resource is unavailable.</p>}
      <div className="space-y-5">
      <SettingsGroup title="Apps">
      {evidence.servers && !servers.length && <EmptyState icon={Plug} title="No apps yet" detail={`Add one and ${agent.name} can use it.`} />}
      {servers.map((server) => {
        const serverId = server.id!;
        const name = server.name || 'Unnamed connection';
        const ref = { kind: 'server', id: serverId } as const;
        const allowed = scopeGrantsAgent(server.scope, scopedAgent);
        const routes = byResource(ref);
        const policy = routes[0]?.tool_policy;
        const tools = policy === 'all' ? undefined : policy ?? server.tools_allowed?.[id];
        const override = server.scope?.agents?.[id];
        return row(ref, name, <AppTile name={name} />, <>
          <p>{!allowed ? 'Not in Studio' : !Array.isArray(tools) ? 'All tools'
            : !tools.length ? 'No tools' : `${tools.length} selected ${tools.length === 1 ? 'tool' : 'tools'}`}
            {server.enabled === false ? ' · Paused' : ''}</p>
          {allowed && Array.isArray(tools) && tools.length > 0 && <p className="break-words text-mono-sm">{tools.join(', ')}</p>}
          <NextSession item={routes.find((item) => item.delivery !== 'harness_install')} installed={routes.find((item) => item.delivery === 'harness_install')} />
          {paths(ref, name, server.provenance)}
        </>, <Select label={`Studio grant for ${name}`} value={override ?? 'default'} options={GRANTS} disabled={Boolean(saving) || agent.archived}
          onChange={(next: string) => void saveGrant(server, next as 'include' | 'exclude' | 'default')} />);
      })}
      </SettingsGroup>
      <SettingsGroup title="Skills">
      {evidence.skills && !skills.length && <p className={`px-1 py-2 ${muted}`}>No skills assigned.</p>}
      {namedSkills.map(({ skill, resolved, name, owned }) => {
        const slug = skill.slug!;
        const ref = { kind: 'skill', id: slug } as const;
        const assigned = skill.assigned_agent_ids?.includes(id);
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
        return row(ref, item?.name ?? installed?.name ?? name, <SettingsTile icon={BookOpen} />, <>
          <p>{owned ? `Only ${agent.name} has this` : assigned ? 'Shared' : 'Not assigned'}
            {' · '}{trust === 'exec' ? 'Executable' : trust === 'text' ? 'Text only' : 'Trust unknown'}
            {resolved?.trust === 'exec' ? resolved.confirmed ? ' · Version approved' : ' · Version approval required' : ''}
            {skill.enabled === false ? ' · Paused' : ''}
            {!owned && !scopeGrantsAgent(skill.scope, scopedAgent) ? ' · Not in Studio' : ''}</p>
          {reviewedHash && <p className="break-all">Version <span className="text-mono-sm">{reviewedHash}</span></p>}
          <NextSession item={item} installed={installed} />
          {!owned && paths(ref, name, skill.provenance)}
        </>, undefined, owned);
      })}
      </SettingsGroup>
      </div>
      <NativeSources items={reportedNative} />
      {builtIn.length > 0 && <details>
        <summary className="cursor-pointer text-body-sm font-semibold text-[var(--ink-muted)]">Built-in tools ({builtIn.length})</summary>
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
