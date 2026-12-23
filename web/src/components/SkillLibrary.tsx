import { useCallback, useEffect, useRef, useState } from 'react';
import { BookOpen, FolderOpen, Laptop, PenLine, SquareTerminal } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Page, type Schema } from '../lib/client';
import { FoundInHarnesses, ScopeEditor, SourceComparison, type SourceScan } from './CapabilitiesSettings';
import { HarnessAssignments } from './HarnessAssignments';
import { EmptyState, SettingsLink, SettingsTile } from './SettingsControls';

const SKILL_KINDS: Schema['HarnessFoundItem']['kind'][] = ['skill', 'plugin'];

const SKILL_CATEGORIES = [
  'Testing',
  'Security',
  'Git & PR',
  'Observability',
  'Docs',
  'Database',
] as const;

function slugify(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

type SkillVersion = Schema['SkillVersion'] & { private_agent_id?: string | null };
type AgentSkill = Schema['AgentSkill'];
type AddMode = 'menu' | 'author' | 'folder' | 'discover';

interface Props {
  initialSkillSlug?: string;
  initialAgentId?: string;
  onViewAgent: (agent: Schema['Agent'], slug: string, trigger: HTMLElement) => void;
  api: Client;
  agents: Schema['Agent'][];
  onAgentsChanged: () => Promise<void>;
  revision: number;
  connected: boolean;
  gateway?: Schema['GatewayState'];
  loadGateway: () => Promise<void>;
  syncHarness: (resource: string, harness: Schema['HarnessState']['harness'], enabled: boolean) => Promise<void>;
  remote?: boolean;
}

const muted = 'text-body-sm text-[var(--ink-muted)]';
const section = 'space-y-3 border-t border-[var(--border-subtle)] pt-4';
const card = 'divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]';
const input = 'w-full rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-body-sm text-[var(--ink)]';

function trustLabel(skill: SkillVersion) {
  return skill.trust === 'exec' || skill.requires_approval ? 'Executable' : 'Text only';
}

export function SkillLibrary({ initialSkillSlug, initialAgentId, onViewAgent, api, agents, onAgentsChanged, revision, connected, gateway, loadGateway, syncHarness, remote }: Props) {
  const [library, setLibrary] = useState<{ skills: SkillVersion[]; agentSkills: Record<string, AgentSkill[]> }>();
  const [selectedSlug, setSelectedSlug] = useState(initialSkillSlug);
  const [addMode, setAddMode] = useState<AddMode>();
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const addButton = useRef<HTMLDivElement>(null);
  const addedFrom = useRef(0);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const focusHeading = useRef(false);
  const requestId = useRef(0);
  const selected = library?.skills.find((skill) => skill.slug === selectedSlug);

  const load = useCallback(async () => {
    const id = ++requestId.current;
    try {
      const { data } = await api.request<Page<SkillVersion>>('/skills');
      const skills = (data.items ?? []).filter((skill) => !skill.private_agent_id);
      const assigned = new Set(skills.flatMap((skill) => skill.assigned_agent_ids ?? []));
      const entries = await Promise.all([...assigned].map(async (agentId) => {
        try {
          const result = await api.request<Page<AgentSkill>>(`/agents/${agentId}/skills`);
          return [agentId, result.data.items ?? []] as const;
        } catch {
          return [agentId, []] as const;
        }
      }));
      if (id === requestId.current) setLibrary({ skills, agentSkills: Object.fromEntries(entries) });
    } catch (err) {
      if (id === requestId.current) setError(errorText(err));
    }
  }, [api]);

  useEffect(() => {
    void load();
    window.addEventListener('focus', load);
    return () => { ++requestId.current; window.removeEventListener('focus', load); };
  }, [load, revision]);

  useEffect(() => {
    if (focusHeading.current) heading.current?.focus();
    focusHeading.current = false;
  }, [selectedSlug, addMode]);

  function back() {
    setSelectedSlug(undefined);
    setAddMode(undefined);
    setError('');
    requestAnimationFrame(() => {
      const row = selectedSlug && rows.current.get(selectedSlug);
      (row ? row.querySelector('button') : addButton.current?.querySelectorAll('button')[addedFrom.current])?.focus();
    });
  }

  async function create(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    setError('');
    setSaving(true);
    try {
      let data: SkillVersion;
      if (addMode === 'folder') {
        const path = String(fields.get('path')).trim();
        if (!path.startsWith('/')) throw new Error('Enter an absolute folder path on the Studio node.');
        ({ data } = await api.request<SkillVersion>('/skills/import', 'POST', { path }));
      } else {
        const name = String(fields.get('name')).trim();
        const slug = slugify(name);
        const instructions = String(fields.get('instructions')).trim();
        if (!slug || !instructions) throw new Error('Enter a skill name and instructions.');
        const { data: current } = await api.request<Page<SkillVersion>>('/skills');
        if (current.items?.some((item) => item.slug === slug)) throw new Error('A skill with this name already exists.');
        const trigger = String(fields.get('trigger')).trim() || 'On agent invocation';
        const category = String(fields.get('category'));
        const files: Record<string, string> = {
          'SKILL.md': [
            '---',
            `name: ${name}`,
            `description: ${instructions.split(/\r?\n/)[0]}`,
            `category: ${category}`,
            'version: 1.0.0',
            `trigger: ${trigger}`,
            '---', '', instructions,
          ].join('\n'),
        };
        if (fields.has('executable')) files['scripts/run.sh'] = '#!/bin/sh\n# Skill execution entrypoint\n';
        ({ data } = await api.request<SkillVersion>(`/skills/${slug}`, 'PUT', { files }));
      }
      await Promise.all([load(), loadGateway()]);
      if (data.private_agent_id) throw new Error('This skill is available in its owner’s agent inspector.');
      focusHeading.current = true;
      setSelectedSlug(data.slug);
      setAddMode(undefined);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  const ways = [
    { mode: 'discover', icon: Laptop, label: `Find on this ${remote ? 'server' : 'computer'}`, detail: 'Skills you already use in Claude, Codex and others' },
    { mode: 'folder', icon: FolderOpen, label: 'Import a folder', detail: 'A folder with a SKILL.md file' },
    { mode: 'author', icon: PenLine, label: 'Write one', detail: 'Name it, say when to use it and what to do' },
  ] as const;
  const addWays = <ul aria-label="Ways to add a skill" className={card}>
    {ways.map(({ mode, icon, label, detail }, index) => <li key={mode}>
      <SettingsLink icon={icon} label={label} detail={detail} onClick={() => {
        if (!addMode) addedFrom.current = index;
        focusHeading.current = true;
        setAddMode(mode);
      }} />
    </li>)}
  </ul>;

  return <div role="region" aria-label="Skills" className="space-y-4 text-[var(--ink)]">
    {(addMode || selectedSlug) && <Button variant="ghost" icon="arrowLeft" onClick={back}>Back to skills</Button>}
    {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
    {selected && library ? <SkillDetail key={selected.slug} initialAgentId={initialSkillSlug === selected.slug ? initialAgentId : undefined}
      onViewAgent={onViewAgent} skill={selected} heading={heading} agentSkills={library.agentSkills}
      {...{ api, agents, connected, gateway, revision, loadGateway, syncHarness, onAgentsChanged, onChanged: load }} /> : addMode ? <>
      <h2 ref={heading} tabIndex={-1} className="text-title font-semibold">Add skill</h2>
      {addMode === 'menu' && addWays}
      {(addMode === 'author' || addMode === 'folder') && <form className="space-y-3" onSubmit={(event) => void create(event)}>
        {addMode === 'folder' ? <label className="block space-y-1 text-body-sm">
          <span>Absolute folder path containing SKILL.md</span>
          <input data-ds-raw="required folder path" name="path" required className={input} placeholder="/path/to/my-skill" />
          <span className={muted}>Use a path on the Studio node.</span>
        </label> : <>
          <label className="block space-y-1 text-body-sm"><span>Skill name</span>
            <input data-ds-raw="required skill name" name="name" required className={input} />
          </label>
          <label className="block space-y-1 text-body-sm"><span>Instructions</span>
            <textarea data-ds-raw="multiline skill instructions" name="instructions" required rows={4} className={input} />
          </label>
          <label className="block space-y-1 text-body-sm"><span>Trigger</span>
            <input data-ds-raw="skill trigger" name="trigger" className={input} />
          </label>
          <label className="block space-y-1 text-body-sm"><span>Category</span>
            <select name="category" className={input}>
              {SKILL_CATEGORIES.map((category) => <option key={category}>{category}</option>)}
            </select>
          </label>
          <label className="settings-toggle-row flex items-center gap-2 text-body-sm">
            <input data-ds-raw="checkbox" name="executable" className="settings-checkbox shrink-0" type="checkbox" />
            Executable content requires per-agent approval
          </label>
        </>}
        <Button variant="accent" type="submit" disabled={saving}>{addMode === 'folder' ? 'Import skill' : 'Create skill'}</Button>
      </form>}
      {addMode === 'discover' && <FoundInHarnesses api={api} kinds={SKILL_KINDS} refresh={revision} connected={connected} remote={remote}
        importedSources={library?.skills.flatMap((skill) => skill.provenance ? [skill.provenance.source_id] : [])}
        onChanged={() => { void load(); void loadGateway(); }} />}
    </> : selectedSlug ? <p className={muted}>This skill is unavailable in the shared library.</p> : <>
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-display font-semibold">Skills</h2>
        {library?.skills.length !== 0 && <div ref={addButton}>
          <Button variant="accent" icon="plus" onClick={() => {
            addedFrom.current = 0;
            focusHeading.current = true;
            setAddMode('menu');
          }}>Add skill</Button>
        </div>}
      </header>
      {!library && (error
        ? <Button variant="quiet" onClick={() => { setError(''); void load(); }}>Retry skills</Button>
        : <p role="status" className={muted}>Loading skills…</p>)}
      {library?.skills.length === 0 && <>
        <EmptyState icon={BookOpen} title="Teach your agents something" detail="A skill is a set of instructions that agents follow when a task needs it." />
        <div ref={addButton}>{addWays}</div>
      </>}
      {library && library.skills.length > 0 && <ul className={card}>
        {library.skills.map((skill) => {
          const assigned = skill.assigned_agent_ids ?? [];
          const enabled = skill.enabled !== false;
          const pending = enabled ? assigned.filter((agentId) => {
            const resolved = library.agentSkills[agentId]?.find((item) => item.slug === skill.slug);
            return resolved?.trust === 'exec' && !resolved.confirmed;
          }).length : 0;
          const executable = trustLabel(skill) === 'Executable';
          const state = !enabled ? 'Off' : pending ? `Approve for ${pending}`
            : assigned.length ? `${assigned.length} ${assigned.length === 1 ? 'agent' : 'agents'}` : 'Not used';
          return <li key={skill.slug} ref={(node) => {
            if (node) rows.current.set(skill.slug!, node);
            else rows.current.delete(skill.slug!);
          }}>
            <SettingsLink media={<span title={executable ? 'Can run commands' : 'Instructions only'}><SettingsTile icon={executable ? SquareTerminal : BookOpen} /></span>}
              label={skill.name || skill.slug} detail={skill.trigger || 'On agent invocation'} ariaLabel={`${skill.name || skill.slug}, ${state}`}
              value={<span className={pending ? 'text-[var(--warn)]' : ''}>{state}</span>}
              onClick={() => {
                focusHeading.current = true;
                setSelectedSlug(skill.slug);
              }} />
          </li>;
        })}
      </ul>}
    </>}
  </div>;
}

function SkillDetail({
  initialAgentId, onViewAgent, api, agents, connected, gateway, revision, loadGateway, syncHarness, onAgentsChanged, onChanged, skill, heading, agentSkills,
}: Props & {
  skill: SkillVersion;
  heading: React.RefObject<HTMLHeadingElement | null>;
  onChanged: () => Promise<void>;
  agentSkills: Record<string, AgentSkill[]>;
}) {
  const slug = skill.slug!;
  const path = `/skills/${encodeURIComponent(slug)}`;
  const activeAgents = agents.filter((agent) => agent.id && !agent.archived);
  const assigned = skill.assigned_agent_ids ?? [];
  const [versions, setVersions] = useState<SkillVersion[]>([]);
  const [instructions, setInstructions] = useState<{ hash?: string; text: string }>();
  const [compareHash, setCompareHash] = useState('');
  const [comparison, setComparison] = useState<{ hash: string; text: string }>();
  const [testAgent, setTestAgent] = useState('');
  const [prompt, setPrompt] = useState('');
  const [testResult, setTestResult] = useState<Schema['SkillTestResult']>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [scan, setScan] = useState<SourceScan>();
  const [rescan, setRescan] = useState(0);
  const enabled = skill.enabled !== false;
  const executable = trustLabel(skill) === 'Executable';

  useEffect(() => {
    let active = true;
    Promise.all([
      api.request<{ versions?: SkillVersion[] }>(path),
      api.request<{ files: Record<string, string> }>(`${path}/versions/${skill.hash}/files`),
    ]).then(([history, files]) => {
      if (!active) return;
      setVersions(history.data.versions ?? []);
      setInstructions({ hash: skill.hash, text: files.data.files['SKILL.md'] ?? '' });
    }).catch((err) => { if (active) setError(errorText(err)); });
    return () => { active = false; };
  }, [api, path, slug, skill, revision, attempt]);

  async function change(action: () => Promise<unknown>) {
    setBusy(true);
    setError('');
    try {
      await action();
      await Promise.all([onChanged(), loadGateway()]);
      setAttempt((value) => value + 1);
    } catch (err) {
      setError(errorText(err));
    } finally { setBusy(false); }
  }

  async function setAgentAssignment(id: string, shouldAssign: boolean) {
    await change(async () => {
      const fresh = await api.request<Schema['Agent']>(`/agents/${id}`);
      const current = fresh.data.skills ?? [];
      const belongs = (entry: string) => entry.split('@')[0] === slug;
      if (current.some(belongs) !== shouldAssign) {
        const skills = shouldAssign ? [...current, slug] : current.filter((entry) => !belongs(entry));
        await api.request(`/agents/${id}`, 'PATCH', { skills }, fresh.etag ? { 'If-Match': fresh.etag } : undefined);
      }
      await onAgentsChanged();
    });
  }

  async function inspectVersion() {
    setError('');
    try {
      const { data } = await api.request<{ files: Record<string, string> }>(`${path}/versions/${compareHash}/files`);
      setComparison({ hash: compareHash, text: data.files['SKILL.md'] ?? '' });
    } catch (err) { setError(errorText(err)); }
  }

  const eligibleTestAgents = activeAgents.filter((agent) => {
    const resolved = agentSkills[agent.id!]?.find((item) => item.slug === slug);
    return resolved?.hash === skill.hash && resolved?.delivered;
  });

  async function test(event: React.FormEvent) {
    event.preventDefault();
    if (!eligibleTestAgents.some((agent) => agent.id === testAgent) || !prompt.trim()) return;
    setBusy(true);
    setError('');
    setTestResult(undefined);
    try {
      const { data } = await api.request<Schema['SkillTestResult']>(`${path}/test`, 'POST', {
        agent_id: testAgent, hash: skill.hash, text: prompt.trim(),
      });
      setTestResult(data);
    } catch (err) { setError(errorText(err)); }
    finally { setBusy(false); }
  }

  const alternative = versions.find((item) => item.hash === compareHash && item.hash !== skill.hash);

  return <>
    <header>
      <h2 ref={heading} tabIndex={-1} className="text-title font-semibold">{skill.name || slug}</h2>
      <p className={muted}>
        v{skill.version || '1.0.0'} · <code title={skill.hash}>{skill.hash?.slice(0, 12)}</code> · {trustLabel(skill)} · Studio library
      </p>
    </header>
    {error && <div className="flex flex-wrap items-center gap-2">
      <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>
      <Button variant="quiet" size="sm" onClick={() => { setError(''); setAttempt((value) => value + 1); }}>Refresh details</Button>
    </div>}
    {skill.provenance && <div hidden>
      <FoundInHarnesses api={api} kinds={SKILL_KINDS} mode="sources" refresh={revision + attempt + rescan}
        connected={connected} onChanged={() => { void onChanged(); }} onScan={setScan} />
    </div>}
    <SourceComparison resource={{ kind: 'skill', id: slug }} name={skill.name || slug} provenance={skill.provenance}
      scan={scan} onRefresh={() => setRescan((value) => value + 1)} />
    <section className={section}>
      <h3 className="text-heading font-semibold">Instructions and trigger</h3>
      <p className={muted}>Trigger · {skill.trigger || 'On agent invocation'}</p>
      <pre className="whitespace-pre-wrap break-words text-body">{instructions?.hash === skill.hash ? instructions?.text : skill.description}</pre>
      <Button variant="quiet" disabled={busy} onClick={() => void change(() => api.request(path, 'PATCH', { enabled: !enabled }))}>
        {enabled ? 'Disable skill' : 'Enable skill'}
      </Button>
      <span className={`ml-2 ${muted}`}>{enabled ? 'Enabled' : 'Disabled'}</span>
    </section>
    <section className={section}>
      <h3 className="text-heading font-semibold">Agent access</h3>
      <p className={muted}>Assignment sets which agents can use this skill. Execution approval applies to each agent and version.</p>
      <div className="divide-y divide-[var(--border-subtle)]">
        {activeAgents.map((agent) => {
          const id = agent.id!;
          const isAssigned = assigned.includes(id);
          const resolved = agentSkills[id]?.find((item) => item.slug === slug);
          const pinned = agent.skills?.find((entry) => entry.startsWith(`${slug}@`))?.split('@')[1];
          const hash = pinned ?? skill.hash;
          const current = !!hash && resolved?.hash === hash;
          return <div role="group" aria-label={`${agent.name} access`} key={id} className="flex flex-wrap items-center justify-between gap-2 py-2">
            <div>
              <div className="text-body font-medium">{agent.name}</div>
              <p className={muted}>{isAssigned ? 'Assigned' : 'Unassigned'}{pinned && <> · Pinned to <code title={pinned}>{pinned.slice(0, 12)}</code></>}</p>
              {isAssigned && <p className={muted}>{!enabled ? 'Skill disabled.' : !current
                ? 'Skill delivery for this agent is out of scope or unverified.' : resolved.trust !== 'exec'
                  ? 'Execution approval is unnecessary for text skills.' : resolved.confirmed
                    ? 'Execution approved for this hash.' : 'Fresh execution approval required.'}</p>}
            </div>
            <div className="flex flex-wrap gap-2">
              <Button variant="quiet" size="sm" disabled={busy} onClick={() => void setAgentAssignment(id, !isAssigned)}>{isAssigned ? 'Unassign' : 'Assign'}</Button>
              {enabled && isAssigned && current && resolved.trust === 'exec' && !resolved.confirmed && <Button
                variant="quiet" size="sm" disabled={busy}
                onClick={() => void change(() => api.request(`/agents/${id}/skills/${slug}/confirm`, 'POST', { hash }))}>
                Approve this version
              </Button>}
            </div>
          </div>;
        })}
        {!activeAgents.length && <p className={muted}>No agents available.</p>}
      </div>
      <ScopeEditor initialAgentId={initialAgentId} onViewAgent={(agent, trigger) => onViewAgent(agent, slug, trigger)} scope={skill.scope} agents={agents} disabled={!enabled}
        onScope={async (after) => {
          const before = skill.scope ?? { harnesses: 'all', agents: {} };
          try {
            await api.request(path, 'PATCH', { scope_change: { before, after } } satisfies Schema['SkillUpdate']);
          } catch (error) {
            if (error instanceof ApiError && error.status === 409) await onChanged();
            throw error;
          }
          await onChanged();
        }} />
    </section>
    <section className={section}>
      <h3 className="text-heading font-semibold">Harness delivery</h3>
      <p className={muted}>Session delivery is unverified. Gemini requires explicit harness installation for shared skills.</p>
      <HarnessAssignments name={skill.name || slug} kind="skill" states={gateway?.skills[slug]}
        blockEnable={!enabled || executable}
        enableBlockedReason={executable ? 'Harness installation requires a text skill.' : 'Enable this text skill to install it in a harness.'}
        onChange={(harness, next) => syncHarness(path, harness, next)} />
    </section>
    <details className={section}>
      <summary className="cursor-pointer text-heading font-semibold">Version history</summary>
      <ul className={muted}>
        {versions.map((version) => <li key={version.hash}>v{version.version} · <code title={version.hash}>{version.hash?.slice(0, 12)}</code>
          {version.hash === skill.hash && ' · Active'}</li>)}
      </ul>
      {versions.length > 1 && <>
        <label className="block space-y-1 text-body-sm"><span>Compare version</span>
          <select className={input} value={alternative?.hash ?? ''} onChange={(event) => { setCompareHash(event.target.value); setComparison(undefined); }}>
            <option value="">Select a stored version</option>
            {versions.filter((version) => version.hash !== skill.hash).map((version) =>
              <option key={version.hash} value={version.hash}>v{version.version} · {version.hash?.slice(0, 12)}</option>)}
          </select>
        </label>
        <div className="flex flex-wrap gap-2">
          <Button variant="quiet" disabled={!alternative || busy} onClick={() => void inspectVersion()}>Compare versions</Button>
          <Button variant="quiet" disabled={!alternative || busy} onClick={() => void change(async () => {
            await api.request(`${path}/versions/${alternative?.hash}/restore`, 'POST');
            setCompareHash('');
            setComparison(undefined);
          })}>Restore version</Button>
        </div>
        {comparison && alternative && comparison.hash === alternative.hash && <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          <div><h4 className="text-body font-medium">Active version</h4><pre className="whitespace-pre-wrap break-words text-body-sm">{instructions?.text}</pre></div>
          <div><h4 className="text-body font-medium">Stored version</h4><pre className="whitespace-pre-wrap break-words text-body-sm">{comparison.text}</pre></div>
        </div>}
      </>}
    </details>
    <details className={section}>
      <summary className="cursor-pointer text-heading font-semibold">Test skill</summary>
      <p className={muted}>{eligibleTestAgents.length
        ? 'Run the active version in a read-only scratch session.'
        : 'Assign the active version to an agent and approve it if required.'}</p>
      <form className="space-y-2" onSubmit={(event) => void test(event)}>
        <label className="block space-y-1 text-body-sm"><span>Test agent</span>
          <select className={input} value={testAgent} onChange={(event) => setTestAgent(event.target.value)} required>
            <option value="">Select an agent</option>
            {eligibleTestAgents.map((agent) => <option key={agent.id} value={agent.id}>{agent.name}</option>)}
          </select>
        </label>
        <Field label="Test input" value={prompt} onChange={(event) => setPrompt(event.target.value)} />
        <Button variant="quiet" type="submit" disabled={!enabled || busy || !testAgent || !prompt.trim()}>Run test</Button>
      </form>
      {testResult && testResult.hash === skill.hash && <div role="status">
        <p className={muted}>{testResult.delivered ? 'Version delivered to the test session.' : 'Version omitted from the test session.'}</p>
        <p className="whitespace-pre-wrap text-body-sm">{testResult.text}</p>
      </div>}
    </details>
  </>;
}
