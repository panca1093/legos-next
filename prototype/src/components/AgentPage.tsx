import { useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  Brain, ChevronRight, Clock, Search,
  FileText,
  FolderOpen,
  House,
  MessagesSquare,
  Pin,
  Plug,
  Settings,
  ShieldAlert,
} from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { agentAppAccess, AGENT_NEEDS, AGENT_NOTES, AGENT_ROUTINES } from '../data/agentHome';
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
  inspector, sessions, spaces, onChat,
}: {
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
  const routines = AGENT_ROUTINES[agent.id] ?? [];
  const soulLine = (files['SOUL.md'].split('\n').find((l) => l && !l.startsWith('#')) ?? '').slice(0, 90);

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
            <AgentIcon agent={agent} size={tab === 'home' ? 'md' : 'sm'} />
            <div className="min-w-0 flex-1">
              <h2 className="truncate text-body font-semibold">{tab === 'home' ? agent.name : AGENT_TABS.find((item) => item.id === tab)?.label}</h2>
              <p className={muted}>{tab === 'home' ? agent.role : agent.name} · {ENGINES[agent.engine].name}</p>
            </div>
            <button type="button" onClick={() => openSettings(tab === 'tools' ? 'tools' : 'overview')} aria-label={`${agent.name} settings`} title={`${agent.name} settings`}
              className="rounded-ds-sm p-2 text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]">
              <Settings size={16} aria-hidden />
            </button>
          </div>

          {tab === 'home' && <>
            <p className="pb-3 text-[var(--ink-secondary)]">{soulLine}</p>
            <button type="button" className={row} onClick={() => setTab('tools')}>
              <Plug size={15} aria-hidden />
              <span className="flex-1">{apps.filter((app) => app.active).length} apps enabled · {agent.skills.length} shared skills</span>
              <ChevronRight size={14} aria-hidden />
            </button>
            <h3 className={heading}>Needs you</h3>
            {needs.map((n) => (
              <div key={n.id} className="flex items-start gap-2 py-2">
                {n.kind === 'approval' ? <ShieldAlert size={16} className="shrink-0 text-[var(--warn)]" aria-hidden /> : <AlertTriangle size={16} className="shrink-0 text-[var(--warn)]" aria-hidden />}
                <div><p className="font-medium">{n.title.replaceAll('`', '')}</p><p className={muted}>{n.detail}</p></div>
              </div>
            ))}
            {!needs.length && <p className={muted}>Nothing needs you</p>}
            <h3 className={heading}>Routines</h3>
            {routines.map((r) => (
              <div key={r.id} className="flex items-center gap-2 py-2">
                <Clock size={14} className="shrink-0 text-[var(--ink-muted)]" aria-hidden />
                <span className="flex-1">{r.title}</span>
                <span className={muted}>{r.on ? r.schedule : 'Off'}</span>
              </div>
            ))}
            {!routines.length && <p className={muted}>No routines scheduled</p>}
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
            <button type="button" className="flex items-center gap-1 font-medium text-[var(--accent)] hover:underline" onClick={() => openSettings('tools')}>
              Manage apps &amp; skills <ChevronRight size={14} aria-hidden />
            </button>
            <h3 className={heading}>Studio apps</h3>
            {apps.map(({ server, result, scope }) => (
              <div key={server.id} className="flex items-start gap-2 py-2">
                <div className="min-w-0 flex-1">
                  <p className="break-words font-medium">{server.name}</p>
                  <p className={muted}>{scope}</p>
                </div>
                <span className={`max-w-[50%] text-right text-label ${server.status === 'error' ? 'text-[var(--err)]' : 'text-[var(--ink-secondary)]'}`}>
                  {server.status === 'error' ? 'Connection failed' : result.replace(' via Studio', '')}
                </span>
              </div>
            ))}
            {!apps.length && <p className={muted}>No Studio connections</p>}
            <h3 className={heading}>Skills</h3>
            <button type="button" className={row} onClick={() => openSettings('skillFile')}>
              <FileText size={15} aria-hidden /><span className="flex-1">review-checklist</span><span className={muted}>Agent folder</span><ChevronRight size={14} aria-hidden />
            </button>
            {agent.skills.length > 0 && <div className="flex items-start justify-between gap-2 py-2">
              <span>{agent.skills.join(', ')}</span><span className={muted}>Shared</span>
            </div>}
            <p className={`mt-3 ${muted}`}>Native {ENGINES[agent.engine].name} access is unverified.</p>
          </>}

          {tab === 'files' && <>
            <p className="break-all font-mono text-mono-sm text-[var(--ink-muted)]">~/.legos/agents/{agent.id}/</p>
            <h3 className={heading}>Instructions</h3>
            {(['SOUL.md', 'AGENTS.md'] as const).map((name) => (
              <button type="button" key={name} className={row} onClick={() => openSettings(name === 'SOUL.md' ? 'soul' : 'instructions')}>
                <FileText size={16} aria-hidden />
                <span className="min-w-0 flex-1"><span className="block font-mono text-mono">{name}</span>
                  <span className={muted}>{name === 'SOUL.md' ? 'Identity and role' : 'Working agreements'}</span>
                </span>
                <ChevronRight size={14} aria-hidden />
              </button>
            ))}
            <h3 className={heading}>Skills</h3>
            <button type="button" className={row} onClick={() => openSettings('skillFile')}>
              <FolderOpen size={16} aria-hidden />
              <span className="min-w-0 flex-1"><span className="block">review-checklist</span><span className={muted}>SKILL.md</span></span>
              <ChevronRight size={14} aria-hidden />
            </button>
            <div className="mt-3 border-t border-[var(--border-subtle)] pt-2">
              <button type="button" className={row} onClick={() => openSettings('memory')}>
                <Brain size={16} aria-hidden /><span className="flex-1">Agent memory</span>
                <span className={muted}>{agent.id === 'rhea' ? AGENT_NOTES.length : 0} saved</span><ChevronRight size={14} aria-hidden />
              </button>
            </div>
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
