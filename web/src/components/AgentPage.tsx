import { useEffect, useState, type ReactNode } from 'react';
import { Button, Icon, IconButton } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Page, type Schema } from '../lib/client';
import { AgentIcon } from './AgentIcon';
import { AgentFiles, InstructionReview, useInstructionProposals, type AgentFileName } from './AgentFiles';
import { AgentSettings, useAgentRoutines, type AgentSettingsTarget, type AgentTransition } from './AgentSettings';
import { MemoryPanel } from './MemoryPanel';

type Agent = Schema['Agent'];
type Session = Schema['SessionSummary'];
type Run = Schema['Run'];
type Capability = { id?: string; name?: string; label?: string; delivery?: string | null; reason?: string | null; kind?: string; source?: string };
type MemorySource = { chat_id: string; chat_kind: 'session' | 'agent' | 'issue'; turn_id: string; goal_id?: string };
type PanelTab = 'home' | 'chats' | 'tools' | 'files' | 'settings';
const TABS = [
  { id: 'home', label: 'Home', icon: 'home' },
  { id: 'chats', label: 'Chats', icon: 'chat' },
  { id: 'tools', label: 'Tools', icon: 'plug' },
  { id: 'files', label: 'Files', icon: 'folder' },
] as const;
const row = 'rounded-ds-md border border-[var(--border-subtle)] p-3';

export function AgentPage({ api, agent, agents, engines, spaces, sessions, chat, needs, refresh, memoryRefresh, local,
  archived, protectedAgent, initialTarget, selectedMemoryNote, onBack, onEdit, onReload, onTransition, onSettings, onSession, onRun, onMemorySource, onError }: {
  api: Client;
  agent: Agent & { identity_folder?: string; soul_hash?: string; instructions_hash?: string };
  agents: Agent[];
  engines: Schema['Engine'][];
  spaces: Schema['Space'][];
  sessions: Session[];
  chat: ReactNode;
  needs: ReactNode[];
  refresh: number;
  memoryRefresh: number;
  local: boolean;
  archived: boolean;
  protectedAgent: boolean;
  initialTarget?: AgentSettingsTarget;
  selectedMemoryNote?: string;
  onBack: () => void;
  onEdit: () => void;
  onReload: () => Promise<void>;
  onTransition: (action: AgentTransition) => Promise<void>;
  onSettings: (tab: 'mcp' | 'skills') => void;
  onSession: (session: Session) => void;
  onRun: (run: Run) => void;
  onMemorySource: (source: MemorySource) => void;
  onError: (message: string) => void;
}) {
  const id = agent.id!;
  const tabFor = (target?: AgentSettingsTarget) => target === 'tools' || target === 'skills' ? 'tools' : target ? 'files' : 'home';
  const [tab, setTab] = useState<PanelTab>(() => tabFor(initialTarget));
  const [file, setFile] = useState<AgentFileName>(initialTarget === 'instructions' ? 'AGENTS.md' : 'SOUL.md');
  const [memoryFocus, setMemoryFocus] = useState(initialTarget === 'memory');
  const [visitedFiles, setVisitedFiles] = useState(tab === 'files');
  const [runs, setRuns] = useState<Run[]>();
  const [runsError, setRunsError] = useState('');
  const [runsRetry, setRunsRetry] = useState(0);
  const [capabilities, setCapabilities] = useState<Capability[]>();
  const [toolsError, setToolsError] = useState('');
  const [toolsRetry, setToolsRetry] = useState(0);
  const routineList = useAgentRoutines(api, id, spaces, refresh);
  const proposals = useInstructionProposals(api, id, refresh);
  const needsCount = needs.length + proposals.pending.length;
  const soulLine = (agent.soul ?? '').split('\n').find((line) => line.trim() && !line.startsWith('#'));

  useEffect(() => {
    let active = true;
    api.request<Page<Run>>(`/runs?agent_id=${id}&limit=20`).then(({ data }) => {
      if (active) { setRuns(data.items ?? []); setRunsError(''); }
    }).catch((err) => { if (active) setRunsError(errorText(err)); });
    return () => { active = false; };
  }, [api, id, refresh, runsRetry]);

  useEffect(() => {
    if (tab !== 'tools') return;
    let active = true;
    setToolsError('');
    api.request<{ items?: Capability[] }>(`/agents/${id}/capabilities`).then(({ data }) => {
      if (active) setCapabilities(data.items);
    }).catch((err) => {
      if (!active) return;
      setCapabilities(undefined);
      setToolsError(err instanceof ApiError && err.status === 404 ? '' : errorText(err));
    });
    return () => { active = false; };
  }, [api, id, refresh, tab, toolsRetry]);

  useEffect(() => {
    if (tab === 'files' && memoryFocus) document.getElementById(`agent-memory-${id}`)?.scrollIntoView({ block: 'start' });
  }, [id, memoryFocus, tab, visitedFiles]);

  useEffect(() => {
    if (selectedMemoryNote) { setVisitedFiles(true); setTab('files'); setMemoryFocus(true); }
  }, [selectedMemoryNote]);

  function select(next: PanelTab) {
    if (next === 'files') setVisitedFiles(true);
    setMemoryFocus(false);
    setTab(next);
  }

  function openTarget(target: AgentSettingsTarget) {
    select(tabFor(target));
    if (target === 'soul' || target === 'instructions') setFile(target === 'soul' ? 'SOUL.md' : 'AGENTS.md');
    if (target === 'memory') setMemoryFocus(true);
  }

  function runList(items: Run[]) {
    return <ul className="space-y-2">{items.map((run) => <li key={run.id}>
      <button type="button" onClick={() => onRun(run)} className={`${row} flex w-full items-center justify-between gap-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]`}>
        <span>{sessions.find((item) => item.id === run.session_id)?.title || (run.goal_id ? 'Goal job' : 'Home chat turn')}</span>
        <span className="text-label text-[var(--ink-muted)]">{run.state ?? 'Unknown'}</span>
      </button>
    </li>)}</ul>;
  }

  const activeRuns = runs?.filter((run) => ['queued', 'starting', 'running', 'awaiting_permission', 'cancelling'].includes(run.state ?? '')) ?? [];
  const recentRuns = runs?.filter((run) => !activeRuns.includes(run)) ?? [];
  return <main className="flex min-h-0 min-w-0 flex-1 flex-col" aria-label={`${agent.name} agent page`}>
    <header className="flex items-center justify-between border-b border-[var(--border-subtle)] px-4 py-3">
      <Button variant="quiet" size="sm" icon="arrowLeft" onClick={onBack}>Agents</Button>
      {archived ? <span className="text-label text-[var(--ink-muted)]">Archived</span> :
        <Button variant="quiet" size="sm" onClick={onEdit}>Edit {agent.name}</Button>}
    </header>
    <div className="flex min-h-0 flex-1 flex-col md:flex-row">
      <section aria-label={`Chat with ${agent.name}`} className="conversation min-h-0 min-w-0 flex-1">{chat}</section>
      <aside aria-label={`${agent.name} panel`} className="flex min-h-0 w-full flex-1 flex-col border-l border-[var(--border-subtle)] bg-[var(--surface)] md:w-[380px] md:flex-none">
        <div role="tablist" aria-label="Agent panel" className="flex gap-1 border-b border-[var(--border-subtle)] p-2">
          {TABS.map(({ id, label, icon }) => <button key={id} type="button" role="tab" aria-selected={tab === id}
            onClick={() => select(id)} className="flex items-center gap-1 rounded-ds-sm px-2 py-1 text-label text-[var(--ink-muted)] hover:text-[var(--ink)] aria-selected:text-[var(--ink)]">
            <Icon name={icon} size={14} />{label}
            {id === 'home' && needsCount > 0 && <span className="rounded-full bg-[var(--warn-tint)] px-1 text-[var(--warn)]">{needsCount}</span>}
          </button>)}
        </div>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4">
          {tab === 'settings' && <>
            <div role="navigation" aria-label="Breadcrumb" className="flex items-center gap-2 text-label text-[var(--ink-muted)]">
              <IconButton icon="arrowLeft" label="Back to agent home" onClick={() => select('home')} />
              {agent.name} / <span className="font-medium text-[var(--ink)]">Settings</span>
            </div>
            <AgentSettings api={api} agent={agent} agents={agents} engines={engines} routineList={routineList} archived={archived}
              protectedAgent={protectedAgent} onOpen={openTarget} onReload={onReload} onTransition={onTransition} />
          </>}
          {tab === 'home' && <>
            <div className="flex items-start gap-3">
              <AgentIcon agent={agent} size="md" />
              <div className="min-w-0 flex-1">
                <div className="text-body font-semibold text-[var(--ink)]">{agent.name}</div>
                {soulLine && <p className="truncate text-label text-[var(--ink-muted)]" title={soulLine}>{soulLine}</p>}
              </div>
              <IconButton icon="settings" label={`${agent.name} settings`} onClick={() => select('settings')} />
            </div>
            <section className="space-y-2">
              <h3 className="text-label font-medium text-[var(--ink-muted)]">Needs you</h3>
              {proposals.pending.map((proposal) => <InstructionReview key={proposal.id} api={api} id={id}
                proposal={proposal} onResolved={() => { proposals.refresh(); void onReload().catch((err) => onError(errorText(err))); }} />)}
              {needs}
              {!needsCount && !proposals.error && <p className="text-label text-[var(--ink-muted)]">Nothing needs you</p>}
              {proposals.error && <div className="text-label text-[var(--danger)]"><p role="alert">{proposals.error}</p>
                <Button variant="quiet" size="sm" onClick={proposals.refresh}>Retry proposals</Button></div>}
            </section>
            <section className="space-y-2">
              <h3 className="text-label font-medium text-[var(--ink-muted)]">Working on</h3>
              {runsError ? <div className="text-label text-[var(--danger)]"><p role="alert">{runsError}</p>
                <Button variant="quiet" size="sm" onClick={() => setRunsRetry((count) => count + 1)}>Retry work</Button></div>
                : runs ? activeRuns.length ? runList(activeRuns) : <p className="text-label text-[var(--ink-muted)]">No running work</p>
                  : <p role="status" className="text-label text-[var(--ink-muted)]">Loading work…</p>}
              {recentRuns.length > 0 && <><h3 className="text-label font-medium text-[var(--ink-muted)]">Recent work</h3>
                {runList(recentRuns.slice(0, 5))}</>}
            </section>
            <section className="space-y-2">
              <h3 className="text-label font-medium text-[var(--ink-muted)]">Routines</h3>
              {routineList.error ? <div className="text-label text-[var(--danger)]"><p role="alert">{routineList.error}</p>
                <Button variant="quiet" size="sm" onClick={routineList.reload}>Retry routines</Button></div>
                : routineList.routines?.length ? routineList.routines.map((routine) =>
                  <div key={routine.id} className={`${row} flex items-center justify-between gap-2 text-body text-[var(--ink)]`}>
                    {routine.title}<span className="text-label text-[var(--ink-muted)]">{routine.enabled ? routine.cron : 'Off'}</span>
                  </div>) : <p className="text-label text-[var(--ink-muted)]">{routineList.routines ? 'No routines yet' : 'Loading routines…'}</p>}
            </section>
          </>}
          {tab === 'chats' && <section className="space-y-2">
            <div className={`${row} flex items-center justify-between gap-2 text-body text-[var(--ink)]`}>
              <span className="flex items-center gap-2"><Icon name="chat" size={14} />Home chat</span>
              <span className="text-label text-[var(--ink-muted)]">Pinned</span>
            </div>
            {sessions.filter((item) => item.lead_agent_id === id).map((item) => <button key={item.id} type="button"
              className={`${row} w-full text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]`} onClick={() => onSession(item)}>
              {item.title || 'Session'}
            </button>)}
            {runList((runs ?? []).filter((run) => run.goal_id || run.wake_reason === 'routine'))}
          </section>}
          {tab === 'tools' && <section className="space-y-2">
            <h3 className="text-label font-medium text-[var(--ink-muted)]">Effective capabilities</h3>
            {capabilities ? capabilities.map((item) => <div key={item.id || item.name} className={`${row} text-body text-[var(--ink)]`}>
              {item.name || item.label || item.id}
              {(item.delivery || item.reason) && <p className="text-label text-[var(--ink-muted)]">{item.delivery || item.reason}</p>}
            </div>) : <p className="text-label text-[var(--ink-muted)]">Effective capabilities unavailable.</p>}
            {capabilities?.length === 0 && <p className="text-label text-[var(--ink-muted)]">No capabilities reported.</p>}
            {toolsError && <div className="text-label text-[var(--danger)]"><p role="alert">{toolsError}</p>
              <Button variant="quiet" size="sm" onClick={() => setToolsRetry((count) => count + 1)}>Retry</Button></div>}
            <Button variant="quiet" size="sm" trailing="arrowRight" onClick={() => onSettings('mcp')}>MCP settings</Button>
            <Button variant="quiet" size="sm" trailing="arrowRight" onClick={() => onSettings('skills')}>Skills settings</Button>
          </section>}
          {visitedFiles && <div hidden={tab !== 'files'} className="space-y-4">
            <AgentFiles api={api} id={id} folder={agent.identity_folder} local={local} archived={archived} file={file}
              refresh={`${refresh}:${agent.soul_hash}:${agent.instructions_hash}`} onOpen={setFile} onSaved={onReload} />
            <div id={`agent-memory-${id}`}>
              <MemoryPanel readOnly={archived} key={`agent:${id}`} api={api} target={{ scope: 'agent', id, label: 'Agent memory' }} agents={agents}
                refresh={memoryRefresh} onError={onError} spaces={spaces} onSource={onMemorySource} selectedNoteId={selectedMemoryNote} />
            </div>
          </div>}
        </div>
      </aside>
    </div>
  </main>;
}
