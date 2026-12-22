import { useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ExternalLink,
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
import { AGENT_CHATS, AGENT_NEEDS, AGENT_NOTES, AGENT_ROUTINES, HARNESS_LIMITS } from '../data/agentHome';
import { AgentIcon } from './AgentIcon';
import { AgentSettings, type AgentLifecycleAction, type AgentSettingsTarget, type AgentStudioTarget } from './AgentSettings';
import { AgentConnectors } from './CapabilitiesSettings';
import type { AgentProfile, McpServer, SettingsTab } from '../types/studio';

export type PanelTab = 'home' | 'chats' | 'tools' | 'files';

export const AGENT_TABS: { id: PanelTab; label: string; icon: typeof House }[] = [
  { id: 'home', label: 'Home', icon: House },
  { id: 'tools', label: 'Tools', icon: Plug },
  { id: 'chats', label: 'Chats', icon: MessagesSquare },
  { id: 'files', label: 'Files', icon: FolderOpen },
];

function serverReaches(srv: McpServer, agent: AgentProfile) {
  if (agent.id && srv.agentsOff?.includes(agent.id)) return false;
  if (srv.agentsOn?.includes(agent.id)) return true;
  return !srv.harnesses || srv.harnesses.includes(agent.engine);
}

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
  inspector,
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
  inspector?: {
    width: number;
    tab: PanelTab;
    onTab: (tab: PanelTab) => void;
    chats: { id: string; title: string }[];
    onChat: (id: string) => void;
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
  const firstFile = 'SOUL.md';
  const [file, setFile] = useState(firstFile);
  const [draft, setDraft] = useState(files[firstFile]);
  const [changedOnDisk, setChangedOnDisk] = useState(false);
  const [notes, setNotes] = useState(AGENT_NOTES);
  const needs = AGENT_NEEDS[agent.id] ?? [];
  const routines = AGENT_ROUTINES[agent.id] ?? [];
  const missing = mcpServers.filter((s) => s.enabled && !serverReaches(s, agent));
  const soulLine = (files['SOUL.md'].split('\n').find((l) => l && !l.startsWith('#')) ?? '').slice(0, 90);

  const openFile = (name: string) => { setFile(name); setDraft(files[name]); setChangedOnDisk(false); };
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

        <div key={tab} className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4">
          {tab === 'home' ? (
            <>
              <div className="flex items-start gap-3">
                <AgentIcon agent={agent} size="md" />
                <div className="min-w-0 flex-1">
                  <div className="text-body font-semibold text-[var(--ink)]">{agent.name}</div>
                  <p className="truncate text-label text-[var(--ink-muted)]">{inspector ? agent.role : soulLine}</p>
                </div>
                <button type="button" onClick={() => openSettings()} aria-label={`${agent.name} settings`} className="rounded-ds-sm p-1 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)]">
                  <Settings className="h-4 w-4" aria-hidden />
                </button>
              </div>
              <section className="space-y-2">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">Needs you</h3>
                {needs.length ? needs.map((n) => (
                  <div key={n.id} className="flex items-start gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
                    {n.kind === 'approval' ? <ShieldAlert className="h-4 w-4 text-[var(--warn)]" aria-hidden /> : <AlertTriangle className="h-4 w-4 text-[var(--warn)]" aria-hidden />}
                    <div>
                      <div className="text-body text-[var(--ink)]">{n.title}</div>
                      <div className="text-label text-[var(--ink-muted)]">{n.detail}</div>
                    </div>
                  </div>
                )) : <p className="text-label text-[var(--ink-muted)]">Nothing needs you</p>}
              </section>
              {inspector ? (
                <button type="button" onClick={() => setTab('tools')} className="text-body-sm text-[var(--accent)] hover:underline">
                  {ENGINES[agent.engine].name} · {mcpServers.filter((s) => s.enabled && serverReaches(s, agent)).length} apps · {agent.skills.length} shared skills
                </button>
              ) : <section className="space-y-2">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">Working on</h3>
                <div className="rounded-ds-md border border-[var(--border-subtle)] p-3 text-body text-[var(--ink)]">Review PR #71 <span className="text-label text-[var(--accent)]">· running</span></div>
              </section>}
              <section className="space-y-2">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">Routines</h3>
                {routines.length ? routines.map((r) => (
                  <div key={r.id} className="flex justify-between rounded-ds-md border border-[var(--border-subtle)] p-3 text-body text-[var(--ink)]">
                    {r.title}<span className="text-label text-[var(--ink-muted)]">{r.on ? r.schedule : 'Off'}</span>
                  </div>
                )) : <p className="text-label text-[var(--ink-muted)]">No routines yet</p>}
              </section>
            </>
          ) : null}

          {tab === 'chats' ? (
            <ul className="space-y-2">
              {inspector ? inspector.chats.map((chat) => (
                <li key={chat.id}>
                  <button type="button" onClick={() => inspector.onChat(chat.id)} className="w-full rounded-ds-sm p-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]">
                    {chat.title}
                  </button>
                </li>
              )) : AGENT_CHATS.map((c) => (
                <li key={c.id} className="flex items-center justify-between rounded-ds-md border border-[var(--border-subtle)] p-3">
                  <span className="flex items-center gap-2 text-body text-[var(--ink)]">
                    {c.kind === 'home' ? <Pin className="h-3.5 w-3.5 text-[var(--accent)]" aria-hidden /> : null}
                    {c.title}
                  </span>
                  <span className="text-label text-[var(--ink-muted)]">{c.detail}</span>
                </li>
              ))}
            </ul>
          ) : null}

          {tab === 'tools' ? (
            <>
              <button type="button" onClick={() => openSettings('tools')} className="text-body text-[var(--accent)] hover:underline">
                Manage apps &amp; skills
              </button>
              <section className="space-y-2">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">Its own skills · folder</h3>
                <button type="button" onClick={() => { setTab('files'); openFile('skills/review-checklist/SKILL.md'); }} className="w-full rounded-ds-md border border-[var(--border-subtle)] p-3 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]">
                  review-checklist
                </button>
              </section>
              <AgentConnectors agent={agent} agents={agents} inherited={ENGINES[agent.engine].name} />
              <section className="space-y-2">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">Skills · shared, set in Settings</h3>
                <button type="button" onClick={() => onOpenSettings('skills')} className="flex w-full items-center justify-between rounded-ds-md border border-[var(--border-subtle)] p-3 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]">
                  <span>{agent.skills.join(', ') || 'No shared skills'}</span>
                  <ExternalLink className="h-3.5 w-3.5 text-[var(--ink-muted)]" aria-hidden />
                </button>
              </section>
              {missing.length || HARNESS_LIMITS[agent.engine] ? (
                <section className="space-y-2">
                  <h3 className="text-label font-medium text-[var(--ink-muted)]">Not available</h3>
                  {missing.map((s) => (
                    <p key={s.id} className="rounded-ds-md border border-[var(--border-subtle)] p-3 text-label text-[var(--ink-muted)]">
                      {s.name} · not for {ENGINES[agent.engine].name} agents
                    </p>
                  ))}
                  {HARNESS_LIMITS[agent.engine] ? <p className="text-label text-[var(--warn)]">{HARNESS_LIMITS[agent.engine]}</p> : null}
                </section>
              ) : null}
            </>
          ) : null}

          {tab === 'files' ? (
            <>
              <section className="space-y-1">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">~/.legos/agents/{agent.id}/</h3>
                {Object.keys(files).map((name) => (
                  <button
                    key={name}
                    type="button"
                    onClick={() => openFile(name)}
                    aria-current={file === name ? 'true' : undefined}
                    className={`flex w-full items-center gap-2 rounded-ds-sm px-2 py-1 text-left font-mono text-label ${file === name ? 'bg-[var(--surface-hover)] text-[var(--ink)]' : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'}`}
                  >
                    <FileText className="h-3.5 w-3.5" aria-hidden />
                    {name}
                  </button>
                ))}
              </section>
              {changedOnDisk ? (
                <p className="flex items-center justify-between gap-2 rounded-ds-md bg-[var(--warn-soft)] p-2 text-label text-[var(--warn)]">
                  {file} changed on disk.
                  <button type="button" onClick={() => openFile(file)} className="font-medium underline">Reload</button>
                </p>
              ) : null}
              <textarea
                readOnly={archived}
                value={archived ? files[file] : draft}
                onChange={(e) => setDraft(e.target.value)}
                aria-label={file}
                rows={8}
                className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-hover)] p-3 font-mono text-label text-[var(--ink)] outline-none focus:border-[var(--accent)]"
              />
              {!archived && <div className="flex items-center justify-between">
                <button type="button" onClick={() => setChangedOnDisk(true)} className="text-label text-[var(--ink-muted)] underline">Simulate an edit outside Studio</button>
                <button type="button" onClick={() => onSaveFile(file, draft)} className="rounded-ds-md bg-[var(--accent)] px-3 py-1 text-label font-medium text-[var(--on-accent)] hover:opacity-90">Save</button>
              </div>}
              <section className="space-y-2">
                <h3 className="text-label font-medium text-[var(--ink-muted)]">Memory · from the database</h3>
                {notes.map((n) => (
                  <div key={n.id} className="flex items-start justify-between gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
                    <div>
                      <div className="text-body text-[var(--ink)]">{n.title}</div>
                      <div className="text-label text-[var(--ink-muted)]">{n.body}</div>
                    </div>
                    <button
                      type="button"
                      disabled={archived}
                      aria-pressed={n.pinned}
                      aria-label={n.pinned ? `Unpin ${n.title}` : `Pin ${n.title}`}
                      onClick={() => setNotes((prev) => prev.map((x) => (x.id === n.id ? { ...x, pinned: !x.pinned } : x)))}
                      className={`rounded-ds-sm p-1 ${n.pinned ? 'text-[var(--accent)]' : 'text-[var(--ink-muted)]'} hover:bg-[var(--surface-hover)]`}
                    >
                      <Pin className="h-3.5 w-3.5" aria-hidden />
                    </button>
                  </div>
                ))}
              </section>
            </>
          ) : null}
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
        onSaveFile={(name, content) => {
          onSaveFile(name, content);
          if (file === name) setDraft(content);
        }}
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
