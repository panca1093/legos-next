import { useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  BookOpen,
  Brain,
  ChevronRight,
  FileText,
  Fingerprint,
  FolderOpen,
  House,
  ListChecks,
  MessagesSquare,
  Pin,
  Plug,
  Search,
  Settings,
  ShieldAlert,
} from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { agentAppAccess, AGENT_NEEDS, AGENT_NOTES, nativeEvidence } from '../data/agentHome';
import { AGENT_DOCUMENTS, type AgentDocumentName } from './AgentDocument';
import { AppTile } from './ConnectorCatalog';
import { Reveal } from './SettingsControls';
import { AgentIcon } from './AgentIcon';
import { AgentSettings, type AgentLifecycleAction, type AgentSettingsTarget, type AgentStudioTarget } from './AgentSettings';
import type { AgentProfile, McpServer, SessionRecord, SettingsTab, WorkspaceSpace } from '../types/studio';

export type PanelTab = 'home' | 'chats' | 'tools' | 'files';

export const AGENT_TABS: { id: PanelTab; label: string; icon: typeof House }[] = [
  { id: 'home', label: 'Home', icon: House },
  { id: 'tools', label: 'Tools', icon: Plug },
  { id: 'chats', label: 'Chats', icon: MessagesSquare },
  { id: 'files', label: 'Files', icon: FolderOpen },
];

const muted = 'text-label text-[var(--ink-secondary)]';
const heading = 'mt-3 border-t border-[var(--border-subtle)] pt-3 pb-1 text-body-sm font-semibold';
const row = 'flex w-full items-center gap-2 rounded-ds-sm px-2 py-2 text-left hover:bg-[var(--surface-hover)] aria-[current=page]:bg-[var(--accent-soft)] aria-[current=page]:text-[var(--accent)]';

/** The agent page (G11 D45): an addition to the Edit panel, laid out like Orca's bot page. */
export function AgentPage({
  agent,
  archived,
  onLifecycle,
  agents,
  mcpServers,
  onBack,
  onBackFromSettings,
  onSave,
  onOpenSettings,
  initialTarget,
  files,
  onSaveFile,
  inspector, sessions, spaces, onChat, onOpenFile,
}: {
  onOpenFile?: (name: AgentDocumentName) => void;
  agent: AgentProfile;
  archived: boolean;
  onLifecycle?: (action: AgentLifecycleAction) => void;
  agents: AgentProfile[];
  initialTarget?: AgentSettingsTarget;
  files: Record<string, string>;
  onSaveFile: (name: string, value: string) => void;
  mcpServers: McpServer[];
  onBack?: () => void;
  sessions: SessionRecord[];
  spaces: WorkspaceSpace[];
  onChat: (id: string) => void;
  inspector?: {
    width: number;
    tab: PanelTab;
    onTab: (tab: PanelTab) => void;
    activeId: string;
  };
  onBackFromSettings?: () => void;
  onSave: (patch: Partial<AgentProfile>) => void;
  onOpenSettings: (tab: SettingsTab, target?: AgentStudioTarget) => void;
}) {
  const [pageTab, setPageTab] = useState<PanelTab>('home');
  const tab = inspector?.tab ?? pageTab;
  const setTab = inspector?.onTab ?? setPageTab;
  const [settings, setSettings] = useState(Boolean(initialTarget));
  const [target, setTarget] = useState<AgentSettingsTarget>(initialTarget ?? 'overview');
  const [query, setQuery] = useState('');
  const [showMemory, setShowMemory] = useState(false);
  const notes = agent.id === 'rhea' ? AGENT_NOTES : [];
  const led = sessions.filter((chat) => chat.leadAgentId === agent.id);
  const home = led.find((chat) => chat.spaceId === 'direct');
  const chats = led.map((chat) => {
    const direct = chat.spaceId === 'direct';
    const title = chat === home ? 'Home chat' : chat.title;
    const detail = direct ? chat.messages.at(-1)?.text || 'Direct chat'
      : [spaces.find((space) => space.id === chat.spaceId)?.name, chat.repoName].filter(Boolean).join(' · ');
    return { chat, title, detail, direct };
  }).filter(({ title, detail }) => `${title} ${detail}`.toLowerCase().includes(query.trim().toLowerCase()))
    .sort((a, b) => Number(b.direct) - Number(a.direct));
  const apps = mcpServers.map((server) => ({ server, ...agentAppAccess(server, agent) }));
  const needs = AGENT_NEEDS[agent.id] ?? [];
  const routines = agent.routines ?? [];
  const openSettings = (next: AgentSettingsTarget = 'overview') => {
    setTarget(next);
    setSettings(true);
  };

  const panel = (
    <>
      <aside style={inspector && { width: inspector.width }} aria-label={`${agent.name} panel`} className="flex w-[380px] max-w-full shrink-0 flex-col border-l border-[var(--border-subtle)] bg-[var(--surface)]">
        {!inspector && <div role="tablist" aria-label="Agent panel" className="flex gap-1 border-b border-[var(--border-subtle)] p-2">
          {AGENT_TABS.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id && !settings}
              onClick={() => { setTab(id); setSettings(false); }}
              className={`flex items-center gap-1 rounded-ds-sm px-2 py-1 text-label ${tab === id && !settings ? 'bg-[var(--surface-hover)] text-[var(--ink)]' : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}
            >
              <Icon className="h-3.5 w-3.5" aria-hidden />
              {label}
              {id === 'home' && needs.length ? <span className="rounded-full bg-[var(--warn-soft)] px-1 text-label text-[var(--warn)]">{needs.length}</span> : null}
            </button>
          ))}
        </div>}

        <div key={tab} className="min-h-0 flex-1 overflow-y-auto px-4 pb-4 text-body-sm text-[var(--ink)]">
          <div className="flex items-center gap-2 py-3">
            <AgentIcon agent={agent} size="sm" />
            <div className="min-w-0 flex-1">
              <h2 className="truncate text-body font-semibold">{AGENT_TABS.find((item) => item.id === tab)?.label}</h2>
              <p className={muted}>{agent.name} · {ENGINES[agent.engine].name}</p>
            </div>
            <button type="button" onClick={() => openSettings(tab === 'tools' ? 'tools' : 'overview')} aria-label={`${agent.name} settings`} title={`${agent.name} settings`}
              className="rounded-ds-sm p-2 text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]">
              <Settings size={16} aria-hidden />
            </button>
          </div>

          {tab === 'home' && <>
            <button type="button" className={row} onClick={() => setTab('tools')}>
              <Plug size={15} aria-hidden />
              <span className="flex-1">{apps.filter((app) => app.active).length} apps enabled · {agent.skills.length} shared skills</span>
              <ChevronRight size={14} aria-hidden />
            </button>
            <section aria-label="Needs you">
              <h3 className={`flex items-center gap-2 ${heading}`}>
                Needs you
                {needs.length > 0 && <span className="rounded-ds-pill bg-[var(--warn-soft)] px-2 text-label text-[var(--warn)]">{needs.length}</span>}
              </h3>
              {needs.map((need) => (
                <div key={need.id} className="flex items-start gap-3 py-2">
                  <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ds-md bg-[var(--warn-soft)] text-[var(--warn)]">
                    {need.kind === 'approval' ? <ShieldAlert size={16} aria-hidden /> : <AlertTriangle size={16} aria-hidden />}
                  </span>
                  <div className="min-w-0">
                    <p className="font-medium">{need.title}</p>
                    <p className={muted}>{need.detail}</p>
                  </div>
                </div>
              ))}
              {!needs.length && <p className={muted}>Nothing needs you</p>}
            </section>
            <section aria-label="Routines">
              <h3 className={`flex items-center justify-between gap-2 ${heading}`}>
                Routines
                {routines.length > 0 && <span className={`font-normal ${muted}`}>Asia/Jakarta</span>}
              </h3>
              {routines.map((routine) => (
                <div key={routine.id} className="flex items-center gap-3 py-2">
                  <div className="min-w-0 flex-1">
                    <p className="font-medium">{routine.title}</p>
                    <p className={muted}>{routine.schedule}</p>
                  </div>
                  <span className={`flex items-center gap-1 rounded-ds-pill px-2 py-1 text-label font-medium ${routine.on ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'bg-[var(--surface-hover)] text-[var(--ink-secondary)]'}`}>
                    <span aria-hidden className="h-1.5 w-1.5 rounded-full bg-current" />
                    {routine.on ? 'On' : 'Off'}
                  </span>
                </div>
              ))}
              {!routines.length && <p className={muted}>No routines scheduled</p>}
            </section>
          </>}

          {tab === 'chats' && <>
            <label className="mb-2 flex min-h-control-md items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-2)] px-2 text-[var(--ink-muted)] focus-within:border-[var(--accent)]">
              <Search size={14} aria-hidden />
              <input type="search" aria-label="Search chats" placeholder="Search chats" value={query} onChange={(event) => setQuery(event.target.value)}
                className="min-w-0 flex-1 bg-transparent text-[var(--ink)] outline-none" />
            </label>
            {chats.map(({ chat, title, detail, direct }, index) => (
              <div key={chat.id}>
                {!direct && (index === 0 || chats[index - 1].direct) && <h3 className={heading}>Workspace sessions</h3>}
                <button type="button" aria-current={inspector?.activeId === chat.id ? 'page' : undefined} className={row} onClick={() => onChat(chat.id)}>
                  {direct ? <House size={15} aria-hidden /> : <MessagesSquare size={15} aria-hidden />}
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium" title={title}>{title}</span>
                    <span className={`block truncate ${muted}`} title={detail}>{detail}</span>
                  </span>
                  {chat === home ? <Pin size={14} aria-label="Pinned" /> : <span className={muted}>{chat.createdAt}</span>}
                </button>
              </div>
            ))}
            {!chats.length && <p className={muted}>{query ? 'No matching chats' : 'No chats yet'}</p>}
          </>}

          {tab === 'tools' && <>
            <div className="flex items-center justify-between gap-2 border-t border-[var(--border-subtle)] py-2">
              <h3 className="font-semibold">Studio apps</h3>
              <button type="button" className="flex items-center gap-1 rounded-ds-sm py-1 text-label font-medium text-[var(--accent)] hover:underline" onClick={() => openSettings('tools')}>
                Manage apps &amp; skills <ChevronRight size={13} aria-hidden />
              </button>
            </div>
            {apps.map(({ server, result, scope, granted, active }) => {
              const available = active && server.status === 'connected' && granted.length > 0;
              const status = server.status === 'error' ? 'Connection failed'
                : server.enabled && server.status === 'paused' ? 'Untested' : result.replace(' via Studio', '');
              return (
                <details key={server.id} className="group">
                  <summary className="flex cursor-pointer list-none items-center gap-2 rounded-ds-sm py-2 hover:bg-[var(--surface-hover)] [&::-webkit-details-marker]:hidden">
                    <AppTile name={server.name} />
                    <span className="min-w-0 flex-1">
                      <span className="block break-words font-medium">{server.name}</span>
                      <span className={`block text-label ${available ? 'text-[var(--accent)]' : 'text-[var(--ink-secondary)]'}`}>
                        {available && result === 'All tools via Studio' ? `${granted.length} ${granted.length === 1 ? 'tool' : 'tools'}` : status}
                      </span>
                    </span>
                    <ChevronRight className="shrink-0 text-[var(--ink-muted)] group-open:rotate-90" size={14} aria-hidden />
                  </summary>
                  <div className={`mb-2 ml-4 space-y-1 border-l border-[var(--border-subtle)] pl-6 ${muted}`}>
                    <p>{scope} · {server.transport.toUpperCase()}</p>
                    <p>{nativeEvidence(server, agent)}</p>
                    {available && <ul>{granted.map((tool) => <li className="break-all font-mono text-mono-sm" key={tool}>{tool}</li>)}</ul>}
                    <button type="button" className="py-1 font-medium text-[var(--accent)] hover:underline" onClick={() => onOpenSettings('mcp', { agentId: agent.id, capabilityId: server.id })}>
                      Review in Studio
                    </button>
                  </div>
                </details>
              );
            })}
            {!apps.length && <p className={muted}>No Studio connections</p>}
            <h3 className={heading}>Skills</h3>
            <button type="button" className={row} onClick={() => openSettings('skillFile')}>
              <FileText size={15} aria-hidden /><span className="min-w-0 flex-1 break-words">review-checklist</span><span className={muted}>Agent folder</span><ChevronRight size={14} aria-hidden />
            </button>
            {agent.skills.length > 0 && <>
              <p className={`mt-2 mb-1 ${muted}`}>Shared with {agent.name}</p>
              <ul className="flex flex-wrap gap-1">
                {agent.skills.map((skill) => <li key={skill} className="rounded-ds-sm bg-[var(--surface-hover)] px-2 py-1 text-label">{skill}</li>)}
              </ul>
            </>}
            <p className={`mt-4 border-t border-[var(--border-subtle)] pt-3 ${muted}`}>Native {ENGINES[agent.engine].name} access is unverified.</p>
          </>}

          {tab === 'files' && <>
            {(['SOUL.md', 'AGENTS.md', 'skills/review-checklist/SKILL.md'] as const).map((name) => {
              const Icon = name === 'SOUL.md' ? Fingerprint : name === 'AGENTS.md' ? ListChecks : BookOpen;
              const { label, detail } = AGENT_DOCUMENTS[name];
              return (
                <button type="button" key={name} title={name} aria-current={inspector?.activeId === `agentfile:${agent.id}:${name}` ? 'page' : undefined}
                  className={row} onClick={() => onOpenFile ? onOpenFile(name) : openSettings(name === 'SOUL.md' ? 'soul' : name === 'AGENTS.md' ? 'instructions' : 'skillFile')}>
                  <Icon size={16} aria-hidden className="shrink-0" />
                  <span className="min-w-0 flex-1"><span className="block truncate font-medium">{label}</span><span className={`block truncate ${muted}`}>{detail}</span></span>
                </button>
              );
            })}
            <button type="button" aria-expanded={showMemory} className={row} onClick={() => setShowMemory(!showMemory)}>
              <Brain size={16} aria-hidden className="shrink-0" />
              <span className="min-w-0 flex-1"><span className="block font-medium">Memory</span><span className={`block ${muted}`}>{notes.length ? `${notes.length} things it learned` : 'Nothing remembered yet'}</span></span>
              <ChevronRight size={14} aria-hidden className={`transition-transform duration-200 ${showMemory ? 'rotate-90' : ''}`} />
            </button>
            <Reveal open={showMemory}>
              <ul className="space-y-2 pb-2 pl-8 pr-2 pt-1">
                {notes.map((note) => <li key={note.id}><p className="font-medium">{note.title}</p><p className={muted}>{note.body}</p></li>)}
                <li><button type="button" className="text-label font-medium text-[var(--accent)] hover:underline" onClick={() => openSettings('memory')}>Manage memory</button></li>
              </ul>
            </Reveal>
          </>}
        </div>
      </aside>
      <AgentSettings
        agent={agent}
        archived={archived}
        onLifecycle={onLifecycle}
        agents={agents}
        open={settings}
        initialTarget={target}
        mcpServers={mcpServers}
        files={files}
        onSaveFile={onSaveFile}
        onBack={() => { setSettings(false); onBackFromSettings?.(); }}
        onOpenSettings={onOpenSettings}
        onSave={onSave}
      />
    </>
  );
  if (inspector) return panel;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex items-center justify-between border-b border-[var(--border-subtle)] px-4 py-3">
        <button type="button" onClick={onBack} className="flex items-center gap-2 text-label text-[var(--ink-muted)] hover:text-[var(--ink)]">
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
          Agents
        </button>
        <button type="button" onClick={() => openSettings()} className="rounded-ds-md px-3 py-1 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]">
          Edit {agent.name}
        </button>
      </header>

      <div className="flex min-h-0 flex-1">
        <section aria-label={`Chat with ${agent.name}`} className="hidden min-w-0 flex-1 flex-col gap-3 p-4 lg:flex">
          <div className="flex items-center gap-2">
            <AgentIcon agent={agent} size="sm" />
            <div>
              <div className="text-body font-semibold text-[var(--ink)]">{agent.name}</div>
              <div className="text-label text-[var(--ink-muted)]">{ENGINES[agent.engine].name} · {agent.role}</div>
            </div>
          </div>
          <p className="flex items-center gap-2 text-label text-[var(--ink-muted)]">
            <FileText className="h-3.5 w-3.5" aria-hidden />
            Soul updated from file · Instructions updated
          </p>
          <div className="self-end rounded-ds-md bg-[var(--surface-hover)] px-3 py-2 text-body text-[var(--ink)]">Review PR #71 in payments-api</div>
          <p className="text-body text-[var(--ink-secondary)]">I proposed one review goal with one review job. Accept the card to start.</p>
          <div className="mt-auto rounded-ds-md border border-[var(--border-subtle)] px-3 py-3 text-body text-[var(--ink-muted)]">Message {agent.name}…</div>
        </section>

        {panel}
      </div>
    </div>
  );
}
