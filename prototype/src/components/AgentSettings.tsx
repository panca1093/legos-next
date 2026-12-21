import { useEffect, useId, useRef, useState } from 'react';
import { ArrowLeft, BookOpen, Brain, Plug, UserRound } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { AGENT_FILES, AGENT_NOTES, AGENT_ROUTINES, HARNESS_LIMITS, HARNESS_MODELS } from '../data/agentHome';
import { HarnessModelPicker, type HarnessChoice } from './HarnessModelPicker';
import { AgentIcon } from './AgentIcon';
import { CharacterCarousel } from './AgentFigure';
import { BTN, FIELD, SELECT } from './OnboardingV3';
import type { AgentProfile, McpServer, SettingsTab } from '../types/studio';

export type AgentSettingsTarget = 'overview' | 'soul' | 'instructions' | 'memory' | 'tools' | 'skills';
export type AgentStudioTarget = { agentId: string; capabilityId?: string };
export type AgentLifecycleAction = 'archive' | 'restore' | 'delete';

const SECTIONS = [
  { id: 'overview', label: 'Overview', icon: UserRound },
  { id: 'instructions', label: 'Instructions', icon: BookOpen },
  { id: 'memory', label: 'Memory', icon: Brain },
  { id: 'tools', label: 'Apps & skills', icon: Plug },
] as const;
type Section = (typeof SECTIONS)[number]['id'];

const BUTTON_FOCUS = 'focus-visible:outline-2 focus-visible:outline-[var(--accent)]';
const ACCESS = ['Plan', 'Accept edits', 'Full access'] as const;
const INSTRUCTION_FILES = ['SOUL.md', 'AGENTS.md'] as const;
type InstructionFile = (typeof INSTRUCTION_FILES)[number];
type SettingsDestination = (tab: SettingsTab, target?: AgentStudioTarget) => void;

function Row({ label, detail, children }: { label: string; detail: string; children?: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-2 border-b border-[var(--line)] py-3">
      <div className="min-w-0">
        <div className="text-body font-semibold text-[var(--ink)]">{label}</div>
        <div className="text-body-sm break-words text-[var(--ink-secondary)]">{detail}</div>
      </div>
      {children}
    </div>
  );
}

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
  const [file, setFile] = useState<InstructionFile>('SOUL.md');
  const [drafts, setDrafts] = useState<Partial<Record<InstructionFile, string>>>({});
  const [review, setReview] = useState(false);
  const [stale, setStale] = useState(false);
  const [space, setSpace] = useState('');
  const [unavailable, setUnavailable] = useState(false);
  const [choice, setChoice] = useState<HarnessChoice>({ engine: agent.engine, model: HARNESS_MODELS[agent.engine][0], effort: 'Med' });
  const [picking, setPicking] = useState(false);
  const [profile, setProfile] = useState<AgentProfile | null>(null);
  const [access, setAccess] = useState<(typeof ACCESS)[number]>('Accept edits');
  const [lifecycle, setLifecycle] = useState<AgentLifecycleAction>();
  const [saveFailed, setSaveFailed] = useState(false);
  const [routines, setRoutines] = useState(AGENT_ROUTINES[agent.id] ?? []);
  const [chatKind, setChatKind] = useState('Home chat');
  const saved = files[file];
  const draft = drafts[file] ?? saved;
  const activeSection = SECTIONS.find((item) => item.id === section)!;

  useEffect(() => {
    const current = dialog.current;
    if (!current) return;
    if (!open) {
      if (current.open) current.close();
      return;
    }
    const next = initialTarget === 'soul' ? 'instructions' : initialTarget === 'skills' ? 'tools' : initialTarget;
    setSection(next);
    if (initialTarget === 'soul') setFile('SOUL.md');
    if (initialTarget === 'instructions') setFile('AGENTS.md');
    if (!current.open) current.showModal();
  }, [open, initialTarget]);

  function navigate(next: Section) {
    setSection(next);
    setProfile(null);
    setReview(false);
    setSaveFailed(false);
    setLifecycle(undefined);
    if (content.current) content.current.scrollTop = 0;
  }

  function saveFile() {
    onSaveFile(file, draft);
    setDrafts((previous) => ({ ...previous, [file]: undefined }));
    setReview(false);
    setSaveFailed(false);
    setStale(false);
  }

  const close = () => { dialog.current?.close(); setLifecycle(undefined); onBack(); };
  const studio = (tab: SettingsTab, capabilityId?: string) => onOpenSettings(tab, { agentId: agent.id, capabilityId });

  return (
    <dialog ref={dialog} aria-labelledby={titleId} onCancel={(event) => { event.preventDefault(); close(); }}
      className="fixed inset-0 m-auto max-h-[92dvh] w-[min(940px,calc(100%-var(--space-8)))] max-w-full overflow-hidden rounded-ds-lg border border-[var(--line)] bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-pop)] backdrop:bg-[var(--scrim)]">
      <div className="flex max-h-[91dvh] min-h-0 flex-col">
        <header className="flex shrink-0 items-center gap-3 border-b border-[var(--line)] px-4 py-3">
          <button type="button" onClick={close} className={`${BTN.quiet} ${BUTTON_FOCUS}`}><ArrowLeft size={16} aria-hidden /> Back</button>
          <h2 id={titleId} className="text-body font-semibold">{agent.name} settings</h2>
        </header>
        <div className="flex min-h-0 flex-col md:flex-row">
          <nav aria-label="Agent settings sections" className="flex shrink-0 flex-wrap gap-1 border-b border-[var(--line)] bg-[var(--surface-2)] p-2 md:w-[232px] md:flex-col md:border-b-0 md:border-r md:p-4">
            <div className="mb-4 hidden items-center gap-3 md:flex">
              <AgentIcon agent={agent} size="md" />
              <div className="min-w-0"><div className="text-title font-semibold">{agent.name}</div><div className="text-body-sm text-[var(--ink-secondary)]">{agent.role}</div></div>
            </div>
            {SECTIONS.map(({ id, label, icon: Icon }) => (
              <button type="button" key={id} aria-current={section === id ? 'page' : undefined} onClick={() => navigate(id)}
                className={`flex items-center gap-2 rounded-ds-sm px-2 py-2 text-left text-body-sm font-medium md:px-3 ${BUTTON_FOCUS} ${section === id ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'}`}>
                <Icon size={16} aria-hidden /> {label}
              </button>
            ))}
          </nav>
          <div ref={content} className="min-h-0 min-w-0 flex-1 overflow-y-auto px-4 py-4 md:h-[570px] md:p-8">
            <h3 className="text-display font-semibold">{activeSection.label}</h3>

            {section === 'overview' && (
              <>
                <p className="mt-1 text-body-sm text-[var(--ink-secondary)]">{agent.soul}</p>
                {profile && !archived ? (
                  <form className="mt-4 space-y-3" onSubmit={(event) => {
                    event.preventDefault();
                    onSave({ name: profile.name.trim(), role: profile.role.trim(), character: profile.character, title: profile.title.trim(), reportsTo: profile.reportsTo, budgetMonthlyUsd: profile.budgetMonthlyUsd, heartbeat: profile.heartbeat });
                    setProfile(null);
                  }}>
                    <CharacterCarousel size="sm" value={profile.character} onChange={(character) => setProfile({ ...profile, character })} />
                    <div className="grid gap-3 sm:grid-cols-2">
                      {([['name', 'Agent name'], ['role', 'Role'], ['title', 'Title'], ['heartbeat', 'Heartbeat cadence']] as const).map(([field, label]) => (
                        <label key={field} className="space-y-1 text-body-sm"><span>{label}</span><input required value={profile[field]} onChange={(event) => setProfile({ ...profile, [field]: event.target.value })} className={FIELD} /></label>
                      ))}
                      <label className="space-y-1 text-body-sm"><span>Reports to</span><select value={profile.reportsTo ?? 'human'} onChange={(event) => setProfile({ ...profile, reportsTo: event.target.value })} className={SELECT}>
                        <option value="human">Panca (Board)</option>
                        {agents.filter((other) => other.id !== agent.id).map((other) => <option key={other.id} value={other.id}>{other.name}</option>)}
                      </select></label>
                      <label className="space-y-1 text-body-sm"><span>Monthly cap (USD)</span><input required type="number" min="0" value={profile.budgetMonthlyUsd} onChange={(event) => setProfile({ ...profile, budgetMonthlyUsd: event.target.valueAsNumber })} className={FIELD} /></label>
                    </div>
                    <div className="flex flex-wrap gap-2"><button type="submit" disabled={!profile.name.trim() || !profile.role.trim()} className={BTN.accent}>Save profile</button><button type="button" onClick={() => setProfile(null)} className={BTN.quiet}>Cancel</button></div>
                  </form>
                ) : (
                  <>
                    <h4 className="mt-6 text-body font-semibold text-[var(--ink-secondary)]">How {agent.name} works</h4>
                    <Row label="Profile" detail={`${agent.name} · ${agent.role}`}>{!archived && <button type="button" className={BTN.quiet} onClick={() => setProfile(agent)}>Edit profile</button>}</Row>
                    <Row label="Harness and model" detail={`${ENGINES[choice.engine].name} · ${choice.model} · ${choice.effort} effort`}>{!archived && <button type="button" className={BTN.quiet} aria-expanded={picking} onClick={() => setPicking(!picking)}>Change</button>}</Row>
                    {!archived && picking && <HarnessModelPicker value={choice} onChange={(next) => { setChoice(next); if (next.engine !== agent.engine) onSave({ engine: next.engine }); }} />}
                    <Row label="Home chat access" detail={access}>
                      <select disabled={archived} aria-label="Home chat access" value={access} onChange={(event) => setAccess(event.target.value as typeof access)} className={`${SELECT} sm:max-w-[180px]`}>
                        {ACCESS.map((level) => <option key={level}>{level}</option>)}
                      </select>
                    </Row>
                    {routines.length ? routines.map((routine) => (
                      <Row key={routine.id} label={routine.title} detail={`${routine.schedule} · Asia/Jakarta`}>
                        <details className="space-y-1 text-body-sm"><summary className={BUTTON_FOCUS}>{routine.on ? 'On' : 'Off'}</summary>
                          <div className="font-mono text-mono-sm">{routine.id === 'r1' ? '0 8 * * 1-5' : '0 9 * * 1'}</div>
                          <label className="flex items-center gap-2"><input disabled={archived} type="checkbox" checked={routine.on} onChange={(event) => setRoutines(routines.map((item) => item.id === routine.id ? { ...item, on: event.target.checked } : item))} /> Enable routine</label>
                        </details>
                      </Row>
                    )) : <Row label="Schedule" detail="No routines yet" />}
                    <Row label="Organization and budget" detail={`Reports to ${agents.find((other) => other.id === agent.reportsTo)?.name ?? 'Panca (Board)'} · ${agent.budgetMonthlyUsd} USD per month`}>
                      {!archived && <button type="button" className={BTN.quiet} onClick={() => setProfile(agent)}>Manage profile limits</button>}
                    </Row>
                    <Row label="Agent status" detail={archived ? 'Archived · files and memory are read-only' : agent.id === 'rhea' ? 'Active · Protected from archive and deletion' : 'Active'}>
                      {onLifecycle && (
                        <div className="flex flex-wrap gap-2">
                          <button type="button" className={BTN.quiet} onClick={() => setLifecycle(archived ? 'restore' : 'archive')}>{archived ? 'Restore agent' : 'Archive agent'}</button>
                          {archived && <button type="button" className={BTN.quiet} onClick={() => setLifecycle('delete')}>Delete agent</button>}
                        </div>
                      )}
                    </Row>
                    {lifecycle && onLifecycle && <div className="my-2 space-y-2 rounded-ds-md border border-[var(--line)] p-3" role="group" aria-label="Confirm lifecycle change">
                      <p className="text-body-sm">{lifecycle === 'delete' ? 'Permanently delete this mock agent and its files?' : lifecycle === 'archive' ? 'Archive this agent and retain its files and memory?' : 'Restore access to this agent?'}</p>
                      <button type="button" className={BTN.accent} onClick={() => {
                        if (lifecycle === 'delete') close();
                        onLifecycle(lifecycle);
                        setLifecycle(undefined);
                      }}>Confirm {lifecycle}</button>
                      <button type="button" className={BTN.quiet} onClick={() => setLifecycle(undefined)}>Cancel</button>
                    </div>}
                    <h4 className="mt-6 text-body font-semibold text-[var(--ink-secondary)]">Knowledge and access</h4>
                    <Row label="Instructions" detail="Soul and working agreements"><button type="button" className={BTN.quiet} onClick={() => navigate('instructions')}>Read</button></Row>
                    <Row label="Memory" detail={agent.id === 'rhea' ? 'Personal notes and selected space memory' : 'Personal and space memory'}><button type="button" className={BTN.quiet} onClick={() => navigate('memory')}>Review</button></Row>
                    <Row label="Apps and skills" detail="Studio grants and next-session capability evidence"><button type="button" className={BTN.quiet} onClick={() => navigate('tools')}>Manage</button></Row>
                  </>
                )}
              </>
            )}

            {section === 'instructions' && (
              <div className="mt-4 space-y-3">
                <div className="flex flex-wrap gap-2" aria-label="Instruction files">
                  {INSTRUCTION_FILES.map((name) => <button type="button" key={name} className={BTN.quiet} aria-pressed={file === name} onClick={() => { setFile(name); setReview(false); setStale(false); setSaveFailed(false); }}>{name}</button>)}
                </div>
                <label className="block space-y-1">
                  <span className="text-body-sm text-[var(--ink-secondary)]">{file}</span>
                  <textarea readOnly={archived} value={archived ? saved : draft} rows={7} onChange={(event) => setDrafts({ ...drafts, [file]: event.target.value })}
                    className={`w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] p-3 font-mono text-mono ${BUTTON_FOCUS}`} />
                </label>
                {!archived && review && (
                  <div role="region" aria-label="Review instruction changes" className="space-y-2 rounded-ds-md border border-[var(--line)] p-3">
                    <h4 className="text-body font-semibold">Review {file}</h4>
                    {stale && <p role="alert" className="text-body-sm text-[var(--err)]">Newer on-disk version detected. Compare the current file with your draft before applying.</p>}
                    <div className="grid gap-3 sm:grid-cols-2">
                      <div><h5 className="text-body-sm font-semibold">Current file</h5><pre className="whitespace-pre-wrap break-words font-mono text-mono-sm">{saved}{stale ? '\n# Updated outside Studio' : ''}</pre></div>
                      <div><h5 className="text-body-sm font-semibold">Proposed changes</h5><pre className="whitespace-pre-wrap break-words font-mono text-mono-sm">{draft}</pre></div>
                    </div>
                    {saveFailed && <p role="alert" className="text-body-sm text-[var(--err)]">The file could not be saved. Your draft is still available.</p>}
                    <button type="button" onClick={saveFile} className={BTN.accent}>{saveFailed ? 'Retry save' : stale ? 'Apply after comparison' : 'Apply to file'}</button>
                    {!saveFailed && <button type="button" onClick={() => setSaveFailed(true)} className={BTN.quiet}>Simulate failed save</button>}
                    <button type="button" onClick={() => { setReview(false); setSaveFailed(false); }} className={BTN.quiet}>Cancel review</button>
                  </div>
                )}
                {!archived && !review && <div className="flex flex-wrap gap-2">
                  <button type="button" disabled={draft === saved} onClick={() => setReview(true)} className={BTN.accent}>Review changes</button>
                  <button type="button" onClick={() => { setDrafts({ ...drafts, [file]: file === 'SOUL.md' ? `# ${agent.role}\n\n${agent.soul}\n` : AGENT_FILES[file] }); setReview(true); }} className={BTN.quiet}>Preview role defaults</button>
                  <button type="button" disabled={draft === saved} onClick={() => setDrafts({ ...drafts, [file]: undefined })} className={BTN.quiet}>Discard draft</button>
                  {draft !== saved && <button type="button" onClick={() => { setStale(true); setReview(true); }} className={BTN.quiet}>Simulate newer file</button>}
                </div>}
              </div>
            )}

            {section === 'memory' && (
              <div className="mt-4 space-y-3">
                <label className="block max-w-xs space-y-1 text-body-sm"><span>Memory scope</span>
                  <select value={space} onChange={(event) => setSpace(event.target.value)} className={SELECT}>
                    <option value="">Personal memory</option>
                    {agent.spaces.map((name) => <option key={name} value={name}>{name}</option>)}
                  </select>
                </label>
                {unavailable ? <p role="alert" className="text-body-sm text-[var(--err)]">Memory unavailable. Last successful check: today at 08:00.</p> :
                  agent.id !== 'rhea' || (space && space !== 'Payments platform') ? <p className="text-body text-[var(--ink-secondary)]">No memories saved</p> :
                    space ? <Row label="Review database migrations" detail="Pending · Proposed in Payments platform · Awaiting approval before saving" /> :
                      AGENT_NOTES.map((note, index) => <Row key={note.id} label={note.title} detail={note.body}><span className="text-body-sm text-[var(--ink-secondary)]">{index ? 'Saved · Agent memory' : 'Saved · Recalled for Home chat · Prompt inclusion unknown'}</span></Row>)}
                <button type="button" className={BTN.quiet} onClick={() => setUnavailable(!unavailable)}>{unavailable ? 'Retry memory' : 'Simulate memory unavailable'}</button>
              </div>
            )}

            {section === 'tools' && (
              <div className="mt-4 space-y-3">
                <label className="block max-w-xs space-y-1 text-body-sm"><span>Chat kind</span><select value={chatKind} onChange={(event) => setChatKind(event.target.value)} className={SELECT}><option>Home chat</option><option>Workspace session</option><option>Goal job</option></select></label>
                <p className="text-body-sm text-[var(--ink-secondary)]">{chatKind} · Agent {agent.name} · Native access unknown</p>
                <p className="text-body-sm text-[var(--ink-secondary)]">Studio gateway policies restrict tool calls through Studio. Shared proxy and native harness access are independent. Runtime delivery is unverified.</p>
                {HARNESS_LIMITS[agent.engine] && <p className="text-body-sm text-[var(--ink-secondary)]">{HARNESS_LIMITS[agent.engine]}</p>}
                <h4 className="text-body font-semibold">Apps &amp; MCP</h4>
                {!mcpServers.length && <p className="text-body-sm text-[var(--ink-secondary)]">No Studio connections</p>}
                {mcpServers.map((server) => {
                  const excluded = server.agentsOff?.includes(agent.id);
                  const included = server.agentsOn?.includes(agent.id);
                  const applies = !excluded && (included || !server.harnesses || server.harnesses.includes(agent.engine));
                  const granted = server.toolsAllowed?.[agent.id] ?? server.tools;
                  const scope = excluded ? 'Explicit exclusion' : included ? 'Agent override' : 'Harness default';
                  const tools = !granted.length ? 'No tools via Studio' : granted.length === server.tools.length ? 'All tools via Studio' : granted.length === 1 && granted[0] === 'search' ? 'Search only via Studio' : `${granted.length} tools via Studio`;
                  const result = !server.enabled ? 'Paused' : !applies ? 'Excluded from Studio sessions'
                    : server.transport === 'stdio' && server.commandConfirmed === false ? 'Awaiting command confirmation'
                    : server.signIn === 'needs_sign_in' ? 'Sign-in required'
                    : server.installedIn?.includes(agent.engine) ? 'Shared proxy · individual tool restrictions may not apply'
                    : !server.testedAt && !server.tools.length ? 'Tools not tested' : tools;
                  return <Row key={server.id} label={server.name} detail={`${result} · ${scope}${server.source ? ` · ${server.source}` : ''}${server.status === 'error' ? ' · Connection failed' : ''}`}>
                    {!archived && <button type="button" className={BTN.quiet} aria-label={`Manage ${server.name} in Studio`} onClick={() => studio('mcp', server.id)}>Manage in Studio</button>}
                  </Row>;
                })}
                <h4 className="text-body font-semibold">Skills</h4>
                <Row label="review-checklist" detail="Agent folder · Next-session delivery unverified" />
                {agent.skills.map((skill) => <Row key={skill} label={skill} detail="Shared assignment · Next-session delivery unverified" />)}
                {!archived && <button type="button" className={BTN.quiet} onClick={() => studio('skills')}>Manage skills in Studio</button>}
              </div>
            )}
          </div>
        </div>
      </div>
    </dialog>
  );
}
