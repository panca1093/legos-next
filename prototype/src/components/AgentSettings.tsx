import { useEffect, useId, useRef, useState } from 'react';
import { Archive, ArrowLeft, BookOpen, Brain, Clock, Coins, Fingerprint, Info, ListChecks, Network, Pin, Plug, Plus, ShieldCheck, UserRound, X } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { agentAppAccess, AGENT_FILES, AGENT_NOTES, HARNESS_LIMITS, HARNESS_MODELS, nativeEvidence } from '../data/agentHome';
import { HarnessModelPicker, type HarnessChoice } from './HarnessModelPicker';
import { AgentIcon } from './AgentIcon';
import { CharacterCarousel } from './AgentFigure';
import { AGENT_DOCUMENTS, AgentDocument, type AgentDocumentName } from './AgentDocument';
import { AppTile } from './ConnectorCatalog';
import { HarnessIcon } from './HarnessIcon';
import { BTN, FOCUS } from './OnboardingV3';
import { HoverButton, Reveal, SelectMenu, SettingsGroup, SettingsLink, SettingsRow, Switch } from './SettingsControls';
import type { AgentProfile, McpServer, SettingsTab } from '../types/studio';

export type AgentSettingsTarget = 'overview' | 'skillFile' | 'soul' | 'instructions' | 'memory' | 'tools' | 'skills';
export type AgentStudioTarget = { agentId: string; capabilityId?: string };
export type AgentLifecycleAction = 'archive' | 'restore' | 'delete';

const SECTIONS = [
  { id: 'overview', label: 'Overview', icon: UserRound },
  { id: 'instructions', label: 'Instructions', icon: BookOpen },
  { id: 'memory', label: 'Memory', icon: Brain },
  { id: 'tools', label: 'Apps & skills', icon: Plug },
] as const;
type Section = (typeof SECTIONS)[number]['id'];

const INPUT = `h-control-md w-full rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 text-body-sm font-normal text-[var(--ink)] outline-none transition-shadow placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:ring-4 focus:ring-[var(--accent-tint)]`;
const ACCESS = [
  { id: 'plan', label: 'Plan', note: 'Reads and plans, edits nothing' },
  { id: 'accept-edits', label: 'Accept edits', note: 'Edits files, asks before commands' },
  { id: 'full-access', label: 'Full access', note: 'Runs everything without asking' },
] as const;
const DOCUMENT_ICONS = { 'SOUL.md': Fingerprint, 'AGENTS.md': ListChecks, 'skills/review-checklist/SKILL.md': BookOpen } as const;
type SettingsDestination = (tab: SettingsTab, target?: AgentStudioTarget) => void;

export function AgentSettings({
  agent, agents, open, initialTarget = 'overview', mcpServers, files, onSaveFile, onBack, onOpenSettings, onSave,
  archived, onLifecycle,
}: {
  agent: AgentProfile;
  agents: AgentProfile[];
  open: boolean;
  initialTarget?: AgentSettingsTarget;
  mcpServers: McpServer[];
  files: Record<string, string>;
  onSaveFile: (name: string, content: string) => void;
  onBack: () => void;
  onOpenSettings: SettingsDestination;
  onSave: (patch: Partial<AgentProfile>) => void;
  archived: boolean;
  onLifecycle?: (action: AgentLifecycleAction) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [section, setSection] = useState<Section>('overview');
  const [file, setFile] = useState<AgentDocumentName>('SOUL.md');
  const [choice, setChoice] = useState<HarnessChoice>({ engine: agent.engine, model: HARNESS_MODELS[agent.engine][0], effort: 'Med' });
  const [picking, setPicking] = useState(false);
  const [profile, setProfile] = useState<AgentProfile | null>(null);
  const [access, setAccess] = useState<(typeof ACCESS)[number]['id']>('accept-edits');
  const [lifecycle, setLifecycle] = useState<AgentLifecycleAction>();
  const routines = agent.routines ?? [];
  const activeSection = SECTIONS.find((item) => item.id === section)!;

  useEffect(() => {
    const current = dialog.current;
    if (!current) return;
    if (!open) {
      if (current.open) current.close();
      return;
    }
    setSection(initialTarget === 'soul' || initialTarget === 'skillFile' ? 'instructions' : initialTarget === 'skills' ? 'tools' : initialTarget);
    if (initialTarget === 'skillFile') setFile('skills/review-checklist/SKILL.md');
    if (initialTarget === 'soul') setFile('SOUL.md');
    if (initialTarget === 'instructions') setFile('AGENTS.md');
    if (content.current) content.current.scrollTop = 0;
    if (!current.open) current.showModal();
  }, [open, initialTarget]);

  function navigate(next: Section) {
    setSection(next);
    setProfile(null);
    setLifecycle(undefined);
    if (content.current) content.current.scrollTop = 0;
  }

  const close = () => { dialog.current?.close(); setLifecycle(undefined); onBack(); };
  const studio = (tab: SettingsTab, capabilityId?: string) => onOpenSettings(tab, { agentId: agent.id, capabilityId });
  const manager = agents.find((other) => other.id === agent.reportsTo)?.name ?? 'Panca';

  return (
    <dialog ref={dialog} aria-labelledby={titleId} onCancel={(event) => { event.preventDefault(); close(); }}
      className="fixed inset-0 m-auto h-dvh max-h-none w-screen max-w-none overflow-hidden bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-pop)] backdrop:bg-[var(--scrim)] animate-msg-rise md:h-[min(680px,88dvh)] md:w-[min(900px,calc(100%-var(--space-8)))] md:rounded-ds-lg">
      <h2 id={titleId} className="sr-only">{agent.name} settings</h2>
      <div className="flex h-full flex-col md:flex-row">
        <nav aria-label="Agent settings sections" className="flex shrink-0 flex-wrap gap-1 bg-[var(--surface-subtle)] p-2 md:w-52 md:flex-col md:p-4">
          <div className="mb-4 hidden items-center gap-3 px-1 md:flex">
            <AgentIcon agent={agent} size="md" />
            <div className="min-w-0"><div className="truncate text-heading font-semibold">{agent.name}</div><div className="truncate text-body-sm text-[var(--ink-muted)]">{agent.role}</div></div>
          </div>
          {SECTIONS.map(({ id, label, icon: Icon }) => (
            <button type="button" key={id} aria-current={section === id ? 'page' : undefined} onClick={() => navigate(id)}
              className={`flex items-center gap-3 rounded-ds-sm px-3 py-2 text-left text-body-sm font-medium transition-colors ${FOCUS} ${section === id ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'}`}>
              <Icon size={16} aria-hidden className="hidden sm:block" /> {label}
            </button>
          ))}
        </nav>
        <div ref={content} className="min-h-0 min-w-0 flex-1 overflow-y-auto">
          <div className="sticky top-0 z-10 flex items-center justify-between gap-2 bg-[var(--surface)] px-4 pb-2 pt-4 md:px-6">
            <h3 className="flex items-center gap-2 text-title font-semibold">
              {profile && <button type="button" aria-label="Back to Overview" onClick={() => setProfile(null)} className={`rounded-ds-sm p-1 text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] ${FOCUS}`}><ArrowLeft size={16} aria-hidden /></button>}
              {profile ? 'Edit profile' : activeSection.label}
              {archived && <span className="text-body-sm font-normal text-[var(--ink-muted)]">Archived</span>}
            </h3>
            <button type="button" aria-label="Close agent settings" title="Close (Esc)" onClick={close}
              className={`grid h-8 w-8 place-items-center rounded-ds-sm text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] ${FOCUS}`}><X size={16} aria-hidden /></button>
          </div>
          <div key={`${section}${profile ? '-profile' : ''}`} className="animate-msg-rise px-4 pb-6 md:px-6">
            {section === 'overview' && (profile && !archived ? (
              <form className="space-y-4" onSubmit={(event) => {
                event.preventDefault();
                onSave({ name: profile.name.trim(), role: profile.role.trim(), character: profile.character, title: profile.title.trim(), reportsTo: profile.reportsTo, budgetMonthlyUsd: profile.budgetMonthlyUsd, heartbeat: profile.heartbeat });
                setProfile(null);
              }}>
                <CharacterCarousel size="sm" value={profile.character} onChange={(character) => setProfile({ ...profile, character })} />
                <div className="grid gap-4 sm:grid-cols-2">
                  {([['name', 'Name'], ['role', 'Role'], ['title', 'Title'], ['heartbeat', 'Checks in']] as const).map(([field, label]) => (
                    <label key={field} className="space-y-1 text-label font-medium text-[var(--ink-secondary)]"><span>{label}</span><input required value={profile[field]} onChange={(event) => setProfile({ ...profile, [field]: event.target.value })} className={INPUT} /></label>
                  ))}
                  <label className="space-y-1 text-label font-medium text-[var(--ink-secondary)]"><span>Monthly spending limit ($)</span><input required inputMode="decimal" value={profile.budgetMonthlyUsd} onChange={(event) => setProfile({ ...profile, budgetMonthlyUsd: Number(event.target.value) || 0 })} className={INPUT} /></label>
                  <div className="space-y-1 text-label font-medium text-[var(--ink-secondary)]"><span className="block">Reports to</span>
                    <SelectMenu align="left" label="Reports to" value={profile.reportsTo ?? 'human'} onChange={(reportsTo) => setProfile({ ...profile, reportsTo })}
                      options={[{ id: 'human', label: 'Panca', note: 'You' }, ...agents.filter((other) => other.id !== agent.id).map((other) => ({ id: other.id, label: other.name, note: other.role }))]} />
                  </div>
                </div>
                <div className="flex justify-end gap-2"><button type="button" onClick={() => setProfile(null)} className={BTN.quietSm}>Cancel</button><button type="submit" disabled={!profile.name.trim() || !profile.role.trim()} className={BTN.accentSm}>Save</button></div>
              </form>
            ) : (
              <div className="-mx-4 space-y-5">
                <p className="px-4 text-body-sm text-[var(--ink-secondary)]">{agent.soul}</p>
                <SettingsGroup label="Agent" plain>
                  {!archived && <SettingsLink icon={UserRound} label="Profile" detail={`${agent.name} · ${agent.role}`} onClick={() => setProfile(agent)} />}
                  <div>
                    <SettingsLink media={<span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-sm bg-[var(--surface-subtle)]"><HarnessIcon id={choice.engine} /></span>}
                      label="Model" detail={`${ENGINES[choice.engine].name} · ${choice.model} · ${choice.effort} effort`} expanded={picking} onClick={() => !archived && setPicking(!picking)} />
                    <Reveal open={picking}><div className="px-4 pb-3 pt-1"><HarnessModelPicker value={choice} onChange={(next) => { setChoice(next); if (next.engine !== agent.engine) onSave({ engine: next.engine }); }} /></div></Reveal>
                  </div>
                  <SettingsRow icon={ShieldCheck} label="Home chat access" detail={ACCESS.find(({ id }) => id === access)!.note}>
                    <SelectMenu disabled={archived} label="Home chat access" value={access} options={ACCESS} onChange={setAccess} />
                  </SettingsRow>
                </SettingsGroup>
                <SettingsGroup title="Schedule" plain>
                  {routines.map((routine) => (
                    <SettingsRow key={routine.id} icon={Clock} label={routine.title} detail={`${routine.schedule}, Jakarta time`}>
                      <Switch label={routine.title} disabled={archived} checked={routine.on} onChange={(on) => onSave({ routines: routines.map((item) => item.id === routine.id ? { ...item, on } : item) })} />
                    </SettingsRow>
                  ))}
                  {!routines.length && <p className="px-4 text-body-sm text-[var(--ink-muted)]">Nothing scheduled.</p>}
                </SettingsGroup>
                <SettingsGroup title="Team and budget" plain>
                  {!archived && <>
                    <SettingsLink icon={Network} label="Reports to" value={manager} onClick={() => setProfile(agent)} />
                    <SettingsLink icon={Coins} label="Monthly limit" value={agent.budgetMonthlyUsd ? `$${agent.budgetMonthlyUsd}` : 'No limit'} onClick={() => setProfile(agent)} />
                  </>}
                  {onLifecycle && <div>
                    <SettingsRow icon={Archive} label={archived ? 'Archived' : 'Archive agent'} detail={archived ? 'Its files and memory are kept, read-only' : 'Stops it and keeps its files and memory'}>
                      <button type="button" className={BTN.quietSm} onClick={() => setLifecycle(archived ? 'restore' : 'archive')}>{archived ? 'Restore' : 'Archive'}</button>
                      {archived && <button type="button" className={`${BTN.quietSm} text-[var(--danger)]!`} onClick={() => setLifecycle('delete')}>Delete</button>}
                    </SettingsRow>
                    <Reveal open={Boolean(lifecycle)}>
                      <div role="group" aria-label="Confirm" className="mx-4 mb-3 space-y-2 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm">
                        <p>{lifecycle === 'delete' ? 'Delete this agent and its files? This cannot be undone.' : lifecycle === 'archive' ? 'Archive this agent? You can restore it later.' : 'Restore this agent?'}</p>
                        <div className="flex justify-end gap-2">
                          <button type="button" className={BTN.quietSm} onClick={() => setLifecycle(undefined)}>Cancel</button>
                          <button type="button" className={BTN.accentSm} onClick={() => { if (!lifecycle) return; if (lifecycle === 'delete') close(); onLifecycle(lifecycle); setLifecycle(undefined); }}>Yes, {lifecycle}</button>
                        </div>
                      </div>
                    </Reveal>
                  </div>}
                </SettingsGroup>
              </div>
            ))}

            {section === 'instructions' && (
              <div className="space-y-4">
                <div role="group" aria-label="Instruction files" className="flex flex-wrap gap-1">
                  {(Object.keys(AGENT_DOCUMENTS) as AgentDocumentName[]).map((name) => {
                    const Icon = DOCUMENT_ICONS[name];
                    return <button type="button" key={name} aria-pressed={file === name} title={name} onClick={() => setFile(name)}
                      className={`flex items-center gap-2 rounded-ds-pill px-3 py-2 text-body-sm font-medium transition-colors ${FOCUS} ${file === name ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'}`}><Icon size={14} aria-hidden />{AGENT_DOCUMENTS[name].label}</button>;
                  })}
                </div>
                <AgentDocument key={file} name={file} content={files[file]} readOnly={archived} defaults={file === 'SOUL.md' ? `# ${agent.role}\n\n${agent.soul}\n` : AGENT_FILES[file]} onSave={(next) => onSaveFile(file, next)} />
              </div>
            )}

            {section === 'memory' && <AgentMemory agent={agent} archived={archived} />}
            {section === 'tools' && <AgentAccess agent={agent} archived={archived} mcpServers={mcpServers} onStudio={studio} />}
          </div>
        </div>
      </div>
    </dialog>
  );
}

function AgentMemory({ agent, archived }: { agent: AgentProfile; archived: boolean }) {
  const [notes, setNotes] = useState(agent.id === 'rhea' ? AGENT_NOTES : []);
  const [scope, setScope] = useState('');
  const [adding, setAdding] = useState(false);
  const [text, setText] = useState('');
  const shown = scope ? [] : notes;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <SelectMenu align="left" label="Memory of" value={scope} onChange={(next) => { setScope(next); setAdding(false); }}
          options={[{ id: '', label: `${agent.name} only`, note: 'What this agent learned by itself' }, ...agent.spaces.map((name) => ({ id: name, label: name, note: 'Shared by everyone in this space' }))]} />
        {!archived && <HoverButton icon={Plus} label="Add memory" onClick={() => setAdding(true)} />}
      </div>
      <Reveal open={adding}>
        <form className="space-y-2 rounded-ds-md bg-[var(--surface-subtle)] p-3" onSubmit={(event) => {
          event.preventDefault();
          if (!text.trim()) return;
          setNotes([{ id: `m${Date.now()}`, title: text.trim(), body: 'Added by you', pinned: false }, ...notes]);
          setText(''); setAdding(false);
        }}>
          <input aria-label="What should it remember?" placeholder={`What should ${agent.name} remember?`} value={text} onChange={(event) => setText(event.target.value)} className={INPUT} />
          <div className="flex justify-end gap-2"><button type="button" className={BTN.quietSm} onClick={() => setAdding(false)}>Cancel</button><button className={BTN.accentSm} disabled={!text.trim()}>Save</button></div>
        </form>
      </Reveal>
      {shown.length ? (
        <ul className="-mx-4 space-y-1">
          {shown.map((note) => (
            <li key={note.id}>
              <SettingsRow icon={Brain} label={note.title} detail={note.body}>
                <button type="button" aria-pressed={note.pinned} disabled={archived} aria-label={`${note.pinned ? 'Unpin' : 'Pin'} ${note.title}`} title={note.pinned ? 'Always included' : 'Always include this'}
                  className={`rounded-ds-sm p-2 transition-colors hover:bg-[var(--surface-hover)] ${FOCUS} ${note.pinned ? 'text-[var(--accent)]' : 'text-[var(--ink-muted)]'}`}
                  onClick={() => setNotes(notes.map((entry) => entry.id === note.id ? { ...entry, pinned: !entry.pinned } : entry))}><Pin size={16} aria-hidden className={note.pinned ? 'fill-current' : ''} /></button>
              </SettingsRow>
            </li>
          ))}
        </ul>
      ) : <Empty icon={Brain} title="Nothing remembered yet" detail={scope ? `Notes shared in ${scope} show up here.` : `${agent.name} saves useful lessons here while it works.`} />}
    </div>
  );
}

function Empty({ icon: Icon, title, detail }: { icon: typeof Brain; title: string; detail: string }) {
  return (
    <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
      <span className="grid h-10 w-10 place-items-center rounded-ds-md bg-[var(--accent-soft)] text-[var(--accent)]"><Icon size={20} aria-hidden /></span>
      <p className="text-heading font-semibold">{title}</p>
      <p className="text-body-sm text-[var(--ink-muted)]">{detail}</p>
    </div>
  );
}

type Grant = 'default' | 'allow' | 'block';
const grants = [
  { id: 'default', label: 'Default', note: 'Follows the app’s own setting' },
  { id: 'allow', label: 'Allowed', note: 'Can use it in Studio' },
  { id: 'block', label: 'Blocked', note: 'Cannot use it in Studio' },
] as const;

function AgentAccess({ agent, archived, mcpServers, onStudio }: { agent: AgentProfile; archived: boolean; mcpServers: McpServer[]; onStudio: (tab: SettingsTab, capabilityId?: string) => void }) {
  const [chatKind, setChatKind] = useState<'home' | 'session' | 'goal'>('home');
  const [grant, setGrant] = useState<Record<string, Grant>>(() => Object.fromEntries(mcpServers.map((server) => [server.id, server.agentsOff?.includes(agent.id) ? 'block' : server.agentsOn?.includes(agent.id) ? 'allow' : 'default'])));
  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <SelectMenu align="left" label="Chat" value={chatKind} onChange={setChatKind} options={[{ id: 'home', label: 'Home chat' }, { id: 'session', label: 'Workspace session' }, { id: 'goal', label: 'Goal job' }]} />
        {!archived && <HoverButton icon={Plus} label="Add apps" onClick={() => onStudio('mcp')} />}
      </div>
      {HARNESS_LIMITS[agent.engine] && <p className="flex items-center gap-2 text-body-sm text-[var(--ink-muted)]"><Info size={14} aria-hidden className="shrink-0" />{HARNESS_LIMITS[agent.engine]}</p>}
      <div className="-mx-4 space-y-5">
        <SettingsGroup title="Apps" plain>
          {mcpServers.map((server) => {
            const { result } = agentAppAccess(server, agent);
            const native = nativeEvidence(server, agent);
            const blocked = grant[server.id] === 'block';
            return (
              <div key={server.id} className="group flex flex-wrap items-center gap-3 rounded-ds-md px-4 py-2 transition-colors hover:bg-[var(--surface-hover)]">
                <AppTile name={server.name} />
                <div className="min-w-0 flex-1 basis-32">
                  <button type="button" onClick={() => onStudio('mcp', server.id)} aria-label={`Open ${server.name} in Settings`} className={`rounded-ds-xs text-left text-body font-medium hover:underline ${FOCUS}`}>{server.name}</button>
                  <p className="text-body-sm text-[var(--ink-muted)]">{blocked ? 'Not in Studio' : result.replace(' via Studio', '')}{!native.startsWith('No ') && ` · Also in ${ENGINES[agent.engine].name}, outside Studio`}</p>
                </div>
                <SelectMenu disabled={archived} label={`Access to ${server.name}`} value={grant[server.id] ?? 'default'} options={grants} onChange={(next) => setGrant({ ...grant, [server.id]: next })} />
              </div>
            );
          })}
          {!mcpServers.length && <Empty icon={Plug} title="No apps yet" detail={`Add one and ${agent.name} can use it.`} />}
        </SettingsGroup>
        <SettingsGroup title="Skills" plain>
          <SettingsRow icon={BookOpen} label="review-checklist" detail={`Only ${agent.name} has this`} />
          {agent.skills.map((skill) => <SettingsLink key={skill} icon={BookOpen} label={skill} detail="Shared" onClick={() => onStudio('skills')} />)}
        </SettingsGroup>
      </div>
    </div>
  );
}
