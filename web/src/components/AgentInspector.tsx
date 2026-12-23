import { BookOpen, Brain, CircleCheck, Clock, FileClock, ListChecks, MessageSquare, Plug, UserRound } from 'lucide-react';
import { shortTime } from '../lib/conversations';
import { createPortal } from 'react-dom';
import { invoke } from '@tauri-apps/api/core';
import { useEffect, useId, useRef, useState, type ChangeEvent, type MouseEvent, type ReactNode } from 'react';
import { Button, Field, Icon, IconButton } from 'virtual:legos-design-system';
import { ApiError, errorText, setAgentAccess, type Client, type Page, type Schema } from '../lib/client';
import { AgentCapabilityList, HARNESS_NAMES } from './CapabilitiesSettings';
import { ConnectorCatalog } from './ConnectorCatalog';
import { AgentIcon } from './AgentIcon';
import { AGENT_FILES, AgentFileEditor, AgentSkillFiles, InstructionReview, useInstructionProposals, type AgentFileName } from './AgentFiles';
import { AgentProfileEditor, AgentSettings, describeSchedule, useAgentRoutines, type AgentSettingsTarget, type AgentTransition } from './AgentSettings';
import { ExplorerFileRow } from './Explorer';
import { MemoryPanel } from './MemoryPanel';

type Agent = Schema['Agent'];
type Session = Schema['SessionSummary'];
type Run = Schema['Run'];
type MemorySource = { chat_id: string; chat_kind: 'session' | 'agent' | 'issue'; turn_id: string; goal_id?: string };
type PanelTab = 'home' | 'tools' | 'chats' | 'files';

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

type AgentContext = {
  api: Client;
  agent: Agent;
  agents: Agent[];
  refresh: number;
  chatKind?: Schema['CapabilityChatKind'];
  archived?: boolean;
  onSettings?: (tab: 'mcp' | 'skills', trigger?: HTMLButtonElement) => void;
};

type AgentMemoryContext = {
  spaces: Schema['Space'][];
  memoryRefresh: number;
  selectedMemoryNote?: string;
  onMemorySource?: (source: MemorySource) => void;
  onError: (message: string) => void;
};

export function AgentInspector({ chatKind = 'session', header = null, lastRequest, api, agent, agents, spaces, sessions = [], needs = [], refresh, memoryRefresh, local = false,
  archived = false, selectedMemoryNote, onReload, onSettings, onOpenAgentSettings,
  onHomeChat, onSession, onRun, onMemorySource, onError }: AgentContext & AgentMemoryContext & {
  lastRequest?: string;
  header?: HTMLDivElement | null;
  sessions?: Session[];
  needs?: ReactNode[];
  local?: boolean;
  onReload: () => Promise<void>;
  onOpenAgentSettings: (target?: AgentSettingsTarget, trigger?: HTMLButtonElement) => void;
  onHomeChat?: () => void;
  onSession?: (session: Session) => void;
  onRun?: (run: Run) => void;
}) {
  const id = agent.id!;
  const harness = agent.engine_id?.replace(/^eng_/, '') as Schema['CapabilityHarness'];
  const [tab, setTab] = useState<PanelTab>('home');
  const [memoryOpen, setMemoryOpen] = useState(Boolean(selectedMemoryNote));
  const [runs, setRuns] = useState<Run[]>();
  const [runsError, setRunsError] = useState('');
  const [runsRetry, setRunsRetry] = useState(0);
  const [query, setQuery] = useState('');
  const [folderStatus, setFolderStatus] = useState('');
  const queryId = useId();
  const routineList = useAgentRoutines(api, id, spaces, refresh);
  const proposals = useInstructionProposals(api, id, refresh);
  const needsCount = needs.length + proposals.pending.length;

  useEffect(() => {
    let active = true;
    api.request<Page<Run>>(`/runs?agent_id=${id}&limit=20`).then(({ data }) => {
      if (active) { setRuns(data.items ?? []); setRunsError(''); }
    }).catch((err) => { if (active) setRunsError(errorText(err)); });
    return () => { active = false; };
  }, [api, id, refresh, runsRetry]);

  useEffect(() => {
    if (selectedMemoryNote) { setTab('files'); setMemoryOpen(true); }
  }, [selectedMemoryNote]);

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
  const memory = <MemoryPanel readOnly={archived} key={`agent:${id}`} api={api} target={{ scope: 'agent', id, label: 'Agent memory' }} agents={agents}
    refresh={memoryRefresh} onError={onError} spaces={spaces} onSource={onMemorySource} selectedNoteId={selectedMemoryNote} />;
  const match = (text?: string) => !q || (text ?? '').toLowerCase().includes(q);
  const led = sessions.filter((item) => item.lead_agent_id === id && match(item.title));
  const background = (runs ?? []).filter((run) => (run.goal_id || run.wake_reason === 'routine') && match(sessionTitle(run)));

  return <div className="flex min-h-0 flex-1 flex-col" aria-label={`${agent.name} inspector`}>
    {header && createPortal(<div role="tablist" aria-label="Agent inspector" className="flex items-center gap-1">
      {TABS.map(({ id: key, label, icon }) => <button key={key} type="button" role="tab" aria-selected={tab === key}
        onClick={() => setTab(key)} aria-label={label} title={label} className="flex shrink-0 items-center gap-1 rounded-ds-sm px-1 py-1 text-body-sm text-[var(--ink-muted)] hover:text-[var(--ink)] aria-selected:bg-[var(--surface-hover)] aria-selected:text-[var(--ink)]">
        <Icon name={icon} size={16} />
        {key === 'home' && needsCount > 0 && <span className="rounded-full bg-[var(--warn-tint)] px-1 text-[var(--warn)]">{needsCount}</span>}
      </button>)}
    </div>, header)}
    <div className="min-h-0 flex-1 space-y-6 overflow-y-auto p-4">
      <header className="flex items-center gap-2">
        <AgentIcon agent={agent} size="sm" working={Boolean(activeRuns.length)} />
        <div className="min-w-0 flex-1">
          <h2 className="text-body font-semibold">{TABS.find(item => item.id === tab)?.label}</h2>
          <p className="truncate text-label text-[var(--ink-secondary)]">{[agent.name, HARNESS_NAMES[harness] ?? harness].filter(Boolean).join(' · ')}</p>
        </div>
        <IconButton icon="settings" label={`${agent.name} settings`} onClick={(event?: MouseEvent<HTMLButtonElement>) => onOpenAgentSettings('overview', event?.currentTarget)} />
      </header>
      {tab === 'home' && <>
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
              <Clock size={15} className="shrink-0 text-[var(--ink-muted)]" aria-hidden /><span className="flex-1 truncate">{routine.title}</span><span className={muted}>{routine.enabled ? describeSchedule(routine.cron) : 'Off'}</span>
            </li>)}</ul> : <p className={muted}>{routineList.routines ? 'No routines yet' : 'Loading routines…'}</p>}
        </section>
      </>}
      {tab === 'tools' && <Button size="sm" variant="quiet" icon="plug"
        onClick={(event?: MouseEvent<HTMLButtonElement>) => onOpenAgentSettings('tools', event?.currentTarget)}>Manage apps &amp; skills</Button>}
      {tab === 'tools' && <InspectorTools api={api} agent={agent} agents={agents} chatKind={chatKind}
        refresh={refresh} archived={archived} onSettings={onSettings} />}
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
          <span className="truncate text-mono-sm text-[var(--ink-secondary)]" title={agent.identity_folder}>{agent.identity_folder || "Agent folder"}</span>
          {(local || agent.identity_folder) && <IconButton icon={local ? 'folder' : 'copy'} size="sm"
            label={local ? 'Show agent folder in Finder' : 'Copy agent folder path'} onClick={() => void folderAction()} />}
        </div>
        {folderStatus && <p role="status" className={muted}>{folderStatus}</p>}
        <ul className="explorer-list" aria-label="Agent folder">
          <li><button type="button" className="explorer-row" aria-expanded={memoryOpen} onClick={() => setMemoryOpen((open) => !open)}>
            <Icon name={memoryOpen ? 'chevronDown' : 'chevronRight'} size={14} /><Icon name="folder" size={14} /><span>memory/</span>
          </button></li>
          <li><button type="button" className="explorer-row" onClick={() => onOpenAgentSettings('skillFile')}>
            <Icon name="chevronRight" size={14} /><Icon name="folder" size={14} /><span>skills/</span>
          </button></li>
          {AGENT_FILES.map((name) => <ExplorerFileRow key={name} name={name} path={name} onOpen={() => onOpenAgentSettings(name === 'SOUL.md' ? 'soul' : 'instructions')} />)}
        </ul>
        {memoryOpen && <div id={`agent-memory-${id}`}>
          {memory}
        </div>}
      </section>}
    </div>
  </div>;
}

function InspectorTools({ api, agent, agents, chatKind = 'session', refresh, onSettings, archived }: AgentContext) {
  const id = agent.id!;
  const [report, setReport] = useState<Schema['AgentCapabilities']>();
  const capabilities = report?.items;
  const [available, setAvailable] = useState<Schema['ConnectorCatalogEntry'][]>([]);
  const [adding, setAdding] = useState(false);
  const [loadingTools, setLoadingTools] = useState(false);
  const [toolsError, setToolsError] = useState('');
  const [toolsRetry, setToolsRetry] = useState(0);
  const setAccess = (serverId: string, allow: boolean) => {
    setAgentAccess(api, { id: serverId }, id, allow)
      .then(() => setToolsRetry((count) => count + 1), (err) => setToolsError(errorText(err)));
  };

  useEffect(() => {
    let active = true;
    setLoadingTools(true);
    setReport(undefined);
    setAvailable([]);
    setToolsError('');
    api.request<Schema['AgentCapabilities']>(`/agents/${id}/capabilities?chat_kind=${chatKind}`).then(({ data }) => {
      if (data.agent_id !== id || data.chat_kind !== chatKind) throw new Error('The reported access belongs to a different agent or chat.');
      if (active) setReport(data);
    }).catch((err) => {
      if (!active) return;
      setReport(undefined);
      setToolsError(err instanceof ApiError && err.status === 404 ? '' : errorText(err));
    }).finally(() => { if (active) setLoadingTools(false); });
    api.request<{ items: Schema['ConnectorCatalogEntry'][] }>(`/connectors/catalog?agent_id=${id}`).then(({ data }) => {
      if (active) setAvailable(data.items.filter((entry) => entry.server_id && entry.state === 'connected' && !entry.allowed));
    }).catch(() => { if (active) setAvailable([]); });
    return () => { active = false; };
  }, [api, id, chatKind, agent.engine_id, agent.skills?.join(), refresh, toolsRetry]);

  return <section className="space-y-1">
    <div className="flex items-center justify-between gap-2 pb-2">
      <Heading>Tools and skills</Heading>
      {!archived && <Button variant="quiet" size="sm" icon="plus" onClick={() => setAdding(true)}>Add apps</Button>}
    </div>
    {adding && <ConnectorCatalog api={api} agents={agents} agent={agent} onChanged={() => setToolsRetry((count) => count + 1)} onClose={() => setAdding(false)} />}
    <p className={muted}>{chatKind === 'session' ? 'Workspace session' : chatKind === 'home' ? 'Home chat' : 'Direct chat'} · Predicted access</p>
    {capabilities || available.length ? <AgentCapabilityList report={report} onRetry={() => setToolsRetry((count) => count + 1)} agentName={agent.name} available={available} onAccess={archived ? undefined : setAccess} /> : !toolsError && <div className="flex flex-col items-center gap-3 pt-8 text-center">
      <Plug size={24} className="text-[var(--ink-muted)]" aria-hidden />
      <p role="status" className="text-body font-medium">{loadingTools ? 'Loading capabilities…' : 'Tool list unavailable'}</p>
      {!loadingTools && <p className="text-body-sm text-[var(--ink-muted)]">Manage connections and skills in Settings until this node can show which tools {agent.name} can use.</p>}
    </div>}
    {capabilities?.length === 0 && !available.length && <p className={muted}>No capabilities reported.</p>}
    {toolsError && <Retry message={toolsError} onRetry={() => setToolsRetry((count) => count + 1)} />}
    <div className="flex flex-wrap justify-center gap-2 pt-3">
      <Button variant="accent" size="sm" icon="plug" onClick={(event?: MouseEvent<HTMLButtonElement>) => onSettings?.('mcp', event?.currentTarget)}>MCP settings</Button>
      <Button variant="quiet" size="sm" trailing="arrowRight" onClick={(event?: MouseEvent<HTMLButtonElement>) => onSettings?.('skills', event?.currentTarget)}>Skills settings</Button>
    </div>
  </section>;
}

const SECTIONS = [
  { id: 'overview', label: 'Overview', icon: UserRound },
  { id: 'instructions', label: 'Instructions', icon: BookOpen },
  { id: 'memory', label: 'Memory', icon: Brain },
  { id: 'tools', label: 'Apps & skills', icon: Plug },
] as const;
type Section = typeof SECTIONS[number]['id'];

function sectionFor(target: AgentSettingsTarget): Section {
  if (target === 'soul' || target === 'skillFile') return 'instructions';
  if (target === 'skills') return 'tools';
  return target;
}

export function AgentSettingsPanel({ api, agent, agents, engines, spaces, refresh, memoryRefresh, protectedAgent, archived = false,
  initialTarget = 'overview', selectedMemoryNote, onMemorySource, onOpenOrganization, onOpenBudget,
  appsAndSkills, spaceId, onReload, onTransition, onCloseSettings, onError }: AgentContext & AgentMemoryContext & {
  engines: Schema['Engine'][];
  protectedAgent: boolean;
  initialTarget?: AgentSettingsTarget;
  onOpenOrganization?: () => void;
  onOpenBudget?: () => void;
  appsAndSkills: ReactNode;
  spaceId?: string;
  onReload: () => Promise<void>;
  onTransition: (action: AgentTransition) => Promise<void>;
  onCloseSettings: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const title = useId();
  const [section, setSection] = useState<Section>(() => sectionFor(initialTarget));
  const [file, setFile] = useState<AgentFileName | 'skills'>(() => initialTarget === 'instructions' ? 'AGENTS.md' : initialTarget === 'skillFile' ? 'skills' : 'SOUL.md');
  const [overview, setOverview] = useState<'main' | 'profile' | 'model'>('main');
  const [instructionsVisited, setInstructionsVisited] = useState(section === 'instructions');
  const [selectedSpace, setSelectedSpace] = useState('');
  const id = agent.id!;
  const memberships = spaces.filter((space) => space.id && (space.id === spaceId || agent.space_ids?.includes(space.id) || space.agent_ids?.includes(id)));
  const memorySpace = memberships.find((space) => space.id === selectedSpace);
  const routineList = useAgentRoutines(api, id, spaces, refresh);

  useEffect(() => {
    const current = dialog.current;
    current?.showModal();
    return () => current?.close();
  }, []);

  useEffect(() => {
    const next = sectionFor(initialTarget);
    setSection(next);
    setOverview('main');
    if (next === 'instructions') {
      setFile(initialTarget === 'soul' ? 'SOUL.md' : initialTarget === 'skillFile' ? 'skills' : 'AGENTS.md');
      setInstructionsVisited(true);
    }
  }, [initialTarget]);

  useEffect(() => { if (content.current) content.current.scrollTop = 0; }, [section, overview]);

  function changeSection(next: Section) {
    setSection(next);
    setOverview('main');
    if (next === 'instructions') setInstructionsVisited(true);
  }

  function close() {
    dialog.current?.close();
    onCloseSettings();
  }

  const sectionLabel = SECTIONS.find(item => item.id === section)?.label;
  return <dialog ref={dialog} aria-labelledby={title} onCancel={event => { event.preventDefault(); close(); }}
    className="fixed inset-0 m-auto max-h-[92dvh] w-[min(940px,calc(100%_-_var(--space-8)))]! max-w-full overflow-hidden rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-pop)]">
    <div className="flex max-h-[91dvh] min-h-0 flex-col md:flex-row">
      <h2 id={title} className="sr-only">{agent.name} settings</h2>
      <nav aria-label="Agent settings sections" className="flex shrink-0 flex-wrap gap-1 border-b border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-2 md:w-[204px] md:flex-col md:border-b-0 md:border-r md:px-4 md:py-3">
        <div className="mb-2 hidden items-center gap-2 md:flex">
          <AgentIcon agent={agent} size="lg" />
          <div className="min-w-0"><div className="break-words text-title font-semibold">{agent.name}</div><div className={muted}>{agent.role}</div></div>
        </div>
        {SECTIONS.map(({ id: key, label, icon: SectionIcon }) => <button key={key} type="button" data-ds-raw="section navigation"
          aria-current={section === key ? 'page' : undefined} onClick={() => changeSection(key)}
          className={`flex items-center gap-2 rounded-ds-sm px-2 py-2 text-left text-body-sm font-medium focus-visible:outline-2 focus-visible:outline-[var(--accent)] md:px-3 ${section === key ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'}`}>
          <SectionIcon size={16} aria-hidden />{label}
        </button>)}
      </nav>
      <div ref={content} className="min-h-0 min-w-0 flex-1 overflow-y-auto px-4 pb-4 md:h-[510px] md:px-6">
        <header className="sticky top-0 z-10 flex items-center justify-between gap-2 bg-[var(--surface)] py-2">
          <div className="flex min-w-0 items-center gap-2">
            {section === 'overview' && overview !== 'main' && <IconButton icon="arrowLeft" label="Back to Overview" onClick={() => setOverview('main')} />}
            <h3 className="text-title font-semibold">{section === 'overview' && overview !== 'main' ? overview === 'profile' ? 'Edit profile' : 'Harness and model' : sectionLabel}</h3>
            {archived && <span className={muted}>Archived</span>}
          </div>
          <IconButton icon="x" label="Close agent settings" onClick={close} />
        </header>
        {section === 'overview' && (overview === 'profile' ? <AgentProfileEditor api={api} agent={agent} onReload={onReload} />
          : <AgentSettings api={api} agent={agent} agents={agents} engines={engines} routineList={routineList}
              archived={archived} protectedAgent={protectedAgent} modelPage={overview === 'model'}
              onOpenModel={() => setOverview('model')} onEditProfile={() => setOverview('profile')}
              onOpenOrganization={onOpenOrganization} onOpenBudget={onOpenBudget}
              onReload={onReload} onTransition={onTransition} />)}
        {instructionsVisited && <div hidden={section !== 'instructions'} className="space-y-3">
          <div className="flex flex-wrap gap-2" role="group" aria-label="Instruction files">
            {AGENT_FILES.map(name => <Button key={name} variant={file === name ? 'primary' : 'quiet'} size="sm"
              aria-pressed={file === name} onClick={() => setFile(name)}>{name}</Button>)}
            <Button variant={file === 'skills' ? 'primary' : 'quiet'} size="sm" aria-pressed={file === 'skills'}
              onClick={() => setFile('skills')}>Skill files</Button>
          </div>
          {AGENT_FILES.map(name => <div key={name} hidden={file !== name} className={file === name ? 'flex flex-col overflow-hidden rounded-ds-md border border-[var(--border-subtle)]' : ''}>
            <AgentFileEditor api={api} id={id} file={name} archived={archived} refresh={String(refresh)} onSaved={onReload} reviewChanges roleDefaults />
          </div>)}
          {file === 'skills' && <AgentSkillFiles api={api} id={id} refresh={refresh} readOnly={archived} />}
        </div>}
        {section === 'memory' && <section className="space-y-3">
          <label className="block max-w-xs space-y-1 text-body-sm"><span>Memory scope</span>
            <select value={memorySpace?.id ?? ''} onChange={event => setSelectedSpace(event.target.value)}
              className="block w-full rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface)] p-2">
              <option value="">Personal memory</option>
              {memberships.map(space => <option key={space.id} value={space.id}>{space.name}</option>)}
            </select>
          </label>
          <MemoryPanel api={api} target={memorySpace?.id
            ? { scope: 'space', id: memorySpace.id, label: memorySpace.name }
            : { scope: 'agent', id, label: 'Agent memory' }}
            agents={agents} spaces={spaces} refresh={memoryRefresh} onError={onError} onSource={onMemorySource}
            selectedNoteId={memorySpace ? undefined : selectedMemoryNote} readOnly={archived} includeOutgoingReviews={false} />
        </section>}
        {section === 'tools' && appsAndSkills}
      </div>
    </div>
  </dialog>;
}
