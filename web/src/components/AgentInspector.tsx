import { CircleCheck, Clock, FileClock, ListChecks, MessageSquare, Plug } from 'lucide-react';
import { shortTime } from '../lib/conversations';
import { createPortal } from 'react-dom';
import { invoke } from '@tauri-apps/api/core';
import { useEffect, useId, useState, type ChangeEvent, type MouseEvent, type ReactNode } from 'react';
import { Button, Field, Icon, IconButton } from 'virtual:legos-design-system';
import { ApiError, errorText, setAgentAccess, type Client, type Page, type Schema } from '../lib/client';
import { AgentCapabilityList } from './CapabilitiesSettings';
import { ConnectorCatalog } from './ConnectorCatalog';
import { AgentIcon } from './AgentIcon';
import { AGENT_FILES, AgentFileEditor, AgentSkillFiles, InstructionReview, useInstructionProposals, type AgentFileName } from './AgentFiles';
import { AgentProfileEditor, AgentSettings, useAgentRoutines, type AgentSettingsTarget, type AgentTransition } from './AgentSettings';
import { ExplorerFileRow } from './Explorer';
import { MemoryPanel } from './MemoryPanel';

type Agent = Schema['Agent'];
type Session = Schema['SessionSummary'];
type Run = Schema['Run'];
type MemorySource = { chat_id: string; chat_kind: 'session' | 'agent' | 'issue'; turn_id: string; goal_id?: string };
type PanelTab = 'home' | 'tools' | 'chats' | 'files' | 'settings' | 'profile' | 'model' | 'soul' | 'instructions' | 'memory' | 'skills' | 'agent-tools';

const TABS = [
  { id: 'home', label: 'Home', icon: 'home' },
  { id: 'tools', label: 'Tools', icon: 'plug' },
  { id: 'chats', label: 'Chats', icon: 'chat' },
  { id: 'files', label: 'Files', icon: 'folder' },
] as const;
const ACTIVE = ['queued', 'starting', 'running', 'awaiting_permission', 'cancelling'];
const rowClass = 'flex w-full items-center justify-between gap-2 rounded-ds-sm px-2 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]';
const muted = 'text-body-sm text-[var(--ink-muted)]';

function Heading({ children }: { children: ReactNode }) {
  return <h3 className="mb-2 text-heading text-[var(--ink)]">{children}</h3>;
}

function Retry({ message, onRetry, label = 'Retry' }: { message: string; onRetry: () => void; label?: string }) {
  return <div className="text-body-sm text-[var(--danger)]"><p role="alert">{message}</p>
    <Button variant="quiet" size="sm" onClick={onRetry}>{label}</Button></div>;
}

// The agent's side of the workspace inspector: Home, Tools, Chats and Files for the active standing chat.
export function AgentInspector({ chatKind = 'session', header = null, lastRequest, api, agent, agents, engines, spaces, sessions = [], needs = [], refresh, memoryRefresh, local = false,
  archived = false, protectedAgent, onCloseSettings, onOpenOrganization, initialTarget, selectedMemoryNote, activeFile, onReload, onTransition, onSettings,
  onHomeChat, onSession, onRun, onFile, onMemorySource, onError }: {
  chatKind?: Schema['CapabilityChatKind'];
  lastRequest?: string;
  header?: HTMLDivElement | null;
  api: Client;
  agent: Agent & { identity_folder?: string };
  agents: Agent[];
  engines: Schema['Engine'][];
  spaces: Schema['Space'][];
  sessions?: Session[];
  needs?: ReactNode[];
  refresh: number;
  memoryRefresh: number;
  local?: boolean;
  archived?: boolean;
  protectedAgent: boolean;
  onCloseSettings?: () => void;
  onOpenOrganization?: () => void;
  initialTarget?: AgentSettingsTarget;
  selectedMemoryNote?: string;
  activeFile?: AgentFileName;
  onReload: () => Promise<void>;
  onTransition: (action: AgentTransition) => Promise<void>;
  onSettings?: (tab: 'mcp' | 'skills', trigger?: HTMLButtonElement) => void;
  onHomeChat?: () => void;
  onSession?: (session: Session) => void;
  onRun?: (run: Run) => void;
  onFile?: (file: AgentFileName) => void;
  onMemorySource?: (source: MemorySource) => void;
  onError: (message: string) => void;
}) {
  const id = agent.id!;
  const tabFor = (target?: AgentSettingsTarget): PanelTab => target === 'tools' || target === 'skills' ? 'tools' : target ? 'files' : 'home';
  const [tab, setTab] = useState<PanelTab>(() => onCloseSettings ? 'settings' : tabFor(initialTarget));
  const [skillsOpen, setSkillsOpen] = useState(false);
  const [memoryOpen, setMemoryOpen] = useState(initialTarget === 'memory');
  const [runs, setRuns] = useState<Run[]>();
  const [runsError, setRunsError] = useState('');
  const [runsRetry, setRunsRetry] = useState(0);
  const [capabilities, setCapabilities] = useState<Schema['AgentCapability'][]>();
  const [available, setAvailable] = useState<Schema['ConnectorCatalogEntry'][]>([]);
  const [adding, setAdding] = useState(false);
  const [loadingTools, setLoadingTools] = useState(false);
  const [toolsError, setToolsError] = useState('');
  const [toolsRetry, setToolsRetry] = useState(0);
  const [query, setQuery] = useState('');
  const [folderStatus, setFolderStatus] = useState('');
  const queryId = useId();
  const routineList = useAgentRoutines(api, id, spaces, refresh);
  const proposals = useInstructionProposals(api, id, refresh);
  const needsCount = needs.length + proposals.pending.length;
  const soulLine = (agent.soul ?? '').split('\n').find((line) => line.trim() && !line.startsWith('#'));

  useEffect(() => {
    if (onCloseSettings) return;
    let active = true;
    api.request<Page<Run>>(`/runs?agent_id=${id}&limit=20`).then(({ data }) => {
      if (active) { setRuns(data.items ?? []); setRunsError(''); }
    }).catch((err) => { if (active) setRunsError(errorText(err)); });
    return () => { active = false; };
  }, [api, id, refresh, runsRetry, onCloseSettings]);

  const setAccess = (serverId: string, allow: boolean) => {
    setAgentAccess(api, { id: serverId }, id, allow)
      .then(() => setToolsRetry((count) => count + 1), (err) => setToolsError(errorText(err)));
  };

  useEffect(() => {
    if (tab !== 'tools' && tab !== 'agent-tools') return;
    let active = true;
    setLoadingTools(true);
    setCapabilities(undefined);
    setAvailable([]);
    setToolsError('');
    api.request<Schema['AgentCapabilities']>(`/agents/${id}/capabilities?chat_kind=${chatKind}`).then(({ data }) => {
      if (data.agent_id !== id || data.chat_kind !== chatKind) throw new Error('The reported access belongs to a different agent or chat.');
      if (active) setCapabilities(data.items);
    }).catch((err) => {
      if (!active) return;
      setCapabilities(undefined);
      setToolsError(err instanceof ApiError && err.status === 404 ? '' : errorText(err));
    }).finally(() => { if (active) setLoadingTools(false); });
    api.request<{ items: Schema['ConnectorCatalogEntry'][] }>(`/connectors/catalog?agent_id=${id}`).then(({ data }) => {
      if (active) setAvailable(data.items.filter((entry) => entry.server_id && entry.state === 'connected' && !entry.allowed));
    }).catch(() => { if (active) setAvailable([]); });
    return () => { active = false; };
  }, [api, id, chatKind, refresh, tab, toolsRetry]);

  useEffect(() => {
    if (selectedMemoryNote) { setTab('files'); setMemoryOpen(true); }
  }, [selectedMemoryNote]);

  function openTarget(target: AgentSettingsTarget) {
    setTab(target === 'tools' ? 'agent-tools' : target);
  }

  async function folderAction() {
    try {
      if (local) await invoke('reveal_agent_folder', { id });
      else if (agent.identity_folder) await navigator.clipboard.writeText(agent.identity_folder);
      setFolderStatus(local ? '' : 'Path copied');
    } catch (err) { setFolderStatus(errorText(err)); }
  }

  const sessionTitle = (run: Run) => sessions.find((item) => item.id === run.session_id)?.title || (run.goal_id ? 'Goal job' : 'Home chat');
  const runRows = (items: Run[]) => items.map((run) => <li key={run.id}>
    <button type="button" className={rowClass} onClick={() => onRun?.(run)}>
      {run.state === 'ended' ? <CircleCheck size={15} className="shrink-0 text-[var(--accent)]" aria-label="Completed" />
        : <FileClock size={15} className="shrink-0 text-[var(--ink-muted)]" aria-hidden />}
      <span className="flex-1 truncate">{sessionTitle(run)}</span>
      <span className={muted}>{run.state === 'ended' ? shortTime(run.created_at) : run.state?.replaceAll('_', ' ')}</span>
    </button>
  </li>);
  const activeRuns = runs?.filter((run) => ACTIVE.includes(run.state ?? '')) ?? [];
  const recentRuns = runs?.filter((run) => !activeRuns.includes(run)) ?? [];
  const q = query.trim().toLowerCase();
  const modelPage = tab === 'model' && !archived;
  const settingsSection = { profile: 'Your agent', model: 'Harness and model', soul: 'Soul', instructions: 'Instructions',
    memory: 'Memory', skills: 'Skills', 'agent-tools': 'Tools' }[tab as 'profile' | 'model' | 'soul' | 'instructions' | 'memory' | 'skills' | 'agent-tools'];
  const inSettings = tab === 'settings' || Boolean(settingsSection);
  const identity = tab === 'soul' ? 'SOUL.md' : tab === 'instructions' ? 'AGENTS.md' : undefined;
  const memory = <MemoryPanel readOnly={archived} key={`agent:${id}`} api={api} target={{ scope: 'agent', id, label: 'Agent memory' }} agents={agents}
    refresh={memoryRefresh} onError={onError} spaces={spaces} onSource={onMemorySource} selectedNoteId={selectedMemoryNote} />;
  const match = (text?: string) => !q || (text ?? '').toLowerCase().includes(q);
  const led = sessions.filter((item) => item.lead_agent_id === id && match(item.title));
  const background = (runs ?? []).filter((run) => (run.goal_id || run.wake_reason === 'routine') && match(sessionTitle(run)));

  return <div className="flex min-h-0 flex-1 flex-col" aria-label={`${agent.name} inspector`}>
    {header && createPortal(<div role="tablist" aria-label="Agent inspector" className="flex items-center gap-1">
      {TABS.map(({ id: key, label, icon }) => <button key={key} type="button" role="tab" aria-selected={tab === key || (key === 'home' && inSettings)}
        onClick={() => setTab(key)} aria-label={label} title={label} className="flex shrink-0 items-center gap-1 rounded-ds-sm px-1 py-1 text-body-sm text-[var(--ink-muted)] hover:text-[var(--ink)] aria-selected:bg-[var(--surface-hover)] aria-selected:text-[var(--ink)]">
        <Icon name={icon} size={16} />
        {key === 'home' && needsCount > 0 && <span className="rounded-full bg-[var(--warn-tint)] px-1 text-[var(--warn)]">{needsCount}</span>}
      </button>)}
    </div>, header)}
    <div className="min-h-0 flex-1 space-y-6 overflow-y-auto p-4">
      {inSettings && <>
        <header className="space-y-2 border-b border-[var(--border-subtle)] pb-3">
          <div role="navigation" aria-label="Breadcrumb" className="flex items-center gap-2 text-body-sm text-[var(--ink-muted)]">
            <IconButton icon="arrowLeft" label={settingsSection ? 'Back to settings' : onCloseSettings ? 'Close drawer' : 'Back to agent home'}
              onClick={() => { if (!settingsSection && onCloseSettings) onCloseSettings(); else setTab(settingsSection ? 'settings' : 'home'); }} />
            <span className="truncate">{agent.name}</span>
            {settingsSection && <>
              <span aria-hidden>/</span>
              <button type="button" className="shrink-0 hover:text-[var(--ink)]" onClick={() => setTab('settings')}>Settings</button>
            </>}
            {archived && <span className="ml-auto">Archived</span>}
          </div>
          <h2 className="text-title text-[var(--ink)]">{settingsSection || 'Settings'}</h2>
        </header>
        {(tab === 'settings' || modelPage) && <AgentSettings modelPage={modelPage} onOpenOrganization={onOpenOrganization} onEditProfile={() => setTab('profile')} onOpenModel={() => setTab('model')} api={api} agent={agent} agents={agents} engines={engines} routineList={routineList} archived={archived}
          protectedAgent={protectedAgent} onOpen={openTarget} onReload={onReload} onTransition={onTransition} />}
        {tab === 'profile' && !archived && <AgentProfileEditor api={api} agent={agent} onReload={onReload} />}
        {identity && <div className="flex flex-col overflow-hidden rounded-ds-md border border-[var(--border-subtle)]"><AgentFileEditor key={identity} api={api} id={id} file={identity} archived={archived} refresh={String(refresh)} onSaved={onReload} /></div>}
        {tab === 'skills' && <AgentSkillFiles api={api} id={id} refresh={refresh} />}
        {tab === 'memory' && memory}
      </>}
      {tab === 'home' && <>
        <div className="flex items-start gap-3">
          <AgentIcon agent={agent} size="lg" working={Boolean(activeRuns.length)} />
          <div className="min-w-0 flex-1">
            <div className="truncate text-title text-[var(--ink)]">{agent.name}</div>
            {soulLine && <p className="mt-1 line-clamp-2 text-body-sm text-[var(--ink-muted)]" title={soulLine}>{soulLine}</p>}
          </div>
          <IconButton icon="settings" label={`${agent.name} settings`} onClick={() => setTab('settings')} />
        </div>
        <section className="space-y-1">
          {needsCount > 0 && <Heading>Needs you</Heading>}
          {proposals.pending.map((proposal) => <InstructionReview key={proposal.id} api={api} id={id} proposal={proposal}
            onResolved={() => { proposals.refresh(); void onReload().catch((err) => onError(errorText(err))); }} />)}
          {needs}
          {!needsCount && !proposals.error && <div className="flex items-center gap-2 text-body-sm text-[var(--ink-secondary)]"><ListChecks size={16} aria-hidden />Nothing needs you right now</div>}
          {proposals.error && <Retry message={proposals.error} onRetry={proposals.refresh} label="Retry proposals" />}
        </section>
        <section className="space-y-1">
          <Heading>Activity</Heading>
          {runsError ? <Retry message={runsError} onRetry={() => setRunsRetry((count) => count + 1)} label="Retry work" />
            : !runs ? <p role="status" className={muted}>Loading work…</p>
              : !runs.length ? <p className={muted}>No work yet</p>
                : <ul>{runRows([...activeRuns, ...recentRuns.slice(0, 5)])}</ul>}
        </section>
        <section className="space-y-1">
          <Heading>Routines</Heading>
          {routineList.error ? <Retry message={routineList.error} onRetry={routineList.reload} label="Retry routines" />
            : routineList.routines?.length ? <ul>{routineList.routines.map((routine) => <li key={routine.id} className={rowClass}>
              <Clock size={15} className="shrink-0 text-[var(--ink-muted)]" aria-hidden /><span className="flex-1 truncate">{routine.title}</span><span className={muted}>{routine.enabled ? routine.cron : 'Off'}</span>
            </li>)}</ul> : <p className={muted}>{routineList.routines ? 'No routines yet' : 'Loading routines…'}</p>}
        </section>
      </>}
      {(tab === 'tools' || tab === 'agent-tools') && <section className="space-y-1">
        <div className="flex items-center justify-between gap-2 pb-2">
          <Heading>Tools and skills</Heading>
          <Button variant="quiet" size="sm" icon="plus" onClick={() => setAdding(true)}>Add apps</Button>
        </div>
        {adding && <ConnectorCatalog api={api} agents={agents} agent={agent} onChanged={() => setToolsRetry((count) => count + 1)} onClose={() => setAdding(false)} />}
        <p className={muted}>{chatKind === 'session' ? 'Workspace session' : chatKind === 'home' ? 'Home chat' : 'Direct chat'} · Predicted access</p>
        {capabilities || available.length ? <AgentCapabilityList items={capabilities ?? []} agentName={agent.name} available={available} onAccess={setAccess} /> : !toolsError && <div className="flex flex-col items-center gap-3 pt-8 text-center">
          <Plug size={24} className="text-[var(--ink-muted)]" aria-hidden />
          <p role="status" className="text-body font-medium">{loadingTools ? 'Loading capabilities…' : 'Tool list unavailable'}</p>
          {!loadingTools && tab === 'tools' && <p className="text-body-sm text-[var(--ink-muted)]">Manage connections and skills in Settings until this node can show which tools {agent.name} can use.</p>}
        </div>}
        {capabilities?.length === 0 && !available.length && <p className={muted}>No capabilities reported.</p>}
        {toolsError && <Retry message={toolsError} onRetry={() => setToolsRetry((count) => count + 1)} />}
        {tab === 'tools' && <div className="flex flex-wrap justify-center gap-2 pt-3">
          <Button variant="accent" size="sm" icon="plug" onClick={(event?: MouseEvent<HTMLButtonElement>) => onSettings?.('mcp', event?.currentTarget)}>MCP settings</Button>
          <Button variant="quiet" size="sm" trailing="arrowRight" onClick={(event?: MouseEvent<HTMLButtonElement>) => onSettings?.('skills', event?.currentTarget)}>Skills settings</Button>
        </div>}
      </section>}
      {tab === 'chats' && <section className="space-y-2">
        <Field id={queryId} className="explorer-filter" label="Search chats" icon="search" placeholder="Search chats and workers" value={query}
          onChange={(event: ChangeEvent<HTMLInputElement>) => setQuery(event.currentTarget.value)} />
        <ul>
          {match('Home chat') && <li><button type="button" className={rowClass} onClick={onHomeChat}>
            <Icon name="home" size={16} />
            <span className="min-w-0 flex-1"><span className="block font-medium">Home chat</span>
              {lastRequest && <span className="block truncate text-body-sm text-[var(--ink-muted)]">{lastRequest}</span>}
            </span><span className={muted}>Pinned</span>
          </button></li>}
          {led.map((item) => <li key={item.id}><button type="button" className={rowClass} onClick={() => onSession?.(item)}>
            <MessageSquare size={15} className="shrink-0 text-[var(--ink-muted)]" aria-hidden />
            <span className="min-w-0 flex-1"><span className="block truncate">{item.title || 'Session'}</span>
              {item.snippet && <span className="block truncate text-body-sm text-[var(--ink-muted)]">{item.snippet}</span>}
            </span><span className={muted}>{shortTime(item.last_message_at)}</span></button></li>)}
          {runRows(background)}
        </ul>
        {q && !match('Home chat') && !led.length && !background.length && <p className={muted}>No matching chats</p>}
        {!q && !led.length && !background.length && <p className={muted}>Side chats, goal work and routine runs show up here.</p>}
      </section>}
      {tab === 'files' && <section className="space-y-2" aria-label="Agent files">
        <div className="flex items-center justify-between gap-2">
          <span className="truncate text-title text-[var(--ink)]" title={agent.identity_folder}>{agent.name}</span>
          {(local || agent.identity_folder) && <IconButton icon={local ? 'folder' : 'copy'} size="sm"
            label={local ? 'Show agent folder in Finder' : 'Copy agent folder path'} onClick={() => void folderAction()} />}
        </div>
        {folderStatus && <p role="status" className={muted}>{folderStatus}</p>}
        <ul className="explorer-list" aria-label="Agent folder">
          <li><button type="button" className="explorer-row" aria-expanded={memoryOpen} onClick={() => setMemoryOpen((open) => !open)}>
            <Icon name={memoryOpen ? 'chevronDown' : 'chevronRight'} size={14} /><Icon name="folder" size={14} /><span>memory/</span>
          </button></li>
          <li><button type="button" className="explorer-row" aria-expanded={skillsOpen} onClick={() => setSkillsOpen(open => !open)}>
            <Icon name={skillsOpen ? 'chevronDown' : 'chevronRight'} size={14} /><Icon name="folder" size={14} /><span>skills/</span>
          </button>{skillsOpen && <div className="py-2 pl-4"><AgentSkillFiles api={api} id={id} refresh={refresh} /></div>}</li>
          {AGENT_FILES.map((name) => <ExplorerFileRow key={name} name={name} path={name} selected={activeFile} onOpen={() => onFile?.(name)} />)}
        </ul>
        {memoryOpen && <div id={`agent-memory-${id}`}>
          {memory}
        </div>}
      </section>}
    </div>
  </div>;
}
