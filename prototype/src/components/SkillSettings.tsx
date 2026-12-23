import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, BookOpen, SquareTerminal, Plus } from 'lucide-react';
import type { FoundItem, FoundSource } from '../data/agentHome';
import { ENGINES } from '../data/initialData';
import type { EngineId, PluginSkill } from '../types/studio';
import { FoundInHarnesses, SourceComparison, type SourceOutcome } from './CapabilitiesSettings';
import { BTN, FIELD, FOCUS } from './OnboardingV3';
import type { SettingsViewProps } from './SettingsView';

const muted = 'text-body-sm text-[var(--ink-muted)]';
const section = 'space-y-3 border-t border-[var(--border-subtle)] pt-4';
const heading = 'text-heading font-semibold';
type Version = { label: string; instructions: string };
const goRunnerId = 'skill-go-test';
const changedRunner: Version = {
  label: '1.4.3',
  instructions: 'Run scoped go test suites with race detection and a two-minute timeout. Report failed packages.',
};

function baseVersion(skill: PluginSkill): Version {
  return { label: skill.version, instructions: skill.description };
}

function skillKind(skill: PluginSkill) {
  return skill.requiresApproval || skill.id === 'skill-sql-explain' ? 'Executable' : 'Text only';
}

export function SkillSettings({ skills, agents, onToggleSkill, onToggleSkillAgent, onAddSkill }: SettingsViewProps) {
  const [selectedId, setSelectedId] = useState('');
  const [addMode, setAddMode] = useState<'menu' | 'author' | 'folder' | 'discover'>();
  const [outcomes, setOutcomes] = useState<Record<string, SourceOutcome>>({});
  const [owners, setOwners] = useState<Record<string, string>>({});
  const [versions, setVersions] = useState<Record<string, Version>>({});
  const [hashes, setHashes] = useState<Record<string, string>>({});
  const [approvals, setApprovals] = useState<string[]>([]);
  const [installations, setInstallations] = useState<Record<string, EngineId[]>>({});
  const [installEngine, setInstallEngine] = useState<EngineId>('claude');
  const [status, setStatus] = useState('');
  const [compare, setCompare] = useState(false);
  const [loadingFolder, setLoadingFolder] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const focusHeading = useRef(false);
  const selected = skills.find((skill) => skill.id === selectedId);

  useEffect(() => {
    const content = new Set([...skills.map(({ description }) => description), changedRunner.instructions]);
    let active = true;
    void Promise.all([...content].map(async (instructions) => {
      const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(instructions));
      const hash = Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('');
      return [instructions, hash];
    })).then((entries) => {
      if (active) setHashes(Object.fromEntries(entries));
    }, () => {
      if (active) setHashes({});
    });
    return () => { active = false; };
  }, [skills]);

  useEffect(() => {
    if (focusHeading.current) root.current?.querySelector('h2')?.focus();
    focusHeading.current = false;
  }, [selectedId, addMode]);

  const back = () => {
    setSelectedId('');
    setAddMode(undefined);
    setStatus('');
    setCompare(false);
    requestAnimationFrame(() => returnFocus.current?.focus());
  };
  const open = (button: HTMLButtonElement, id?: string) => {
    returnFocus.current = button;
    focusHeading.current = true;
    if (id) setSelectedId(id);
    else setAddMode('menu');
  };
  const create = (skill: PluginSkill, owner?: string) => {
    if (owner) setOwners((current) => ({ ...current, [skill.id]: owner }));
    onAddSkill(skill);
    setAddMode(undefined);
    focusHeading.current = true;
    setSelectedId(skill.id);
  };
  const addNew = (name: string, instructions: string, trigger: string, executable: boolean, owner?: string, source?: string) => {
    const id = `skill-${Date.now()}`;
    create({
      id, name, description: instructions, trigger, requiresApproval: executable, category: 'Docs',
      version: '1.0.0', enabled: true, assignedAgentIds: owner ? [owner] : [], source,
    }, owner);
  };

  if (selected) {
    const baseline = baseVersion(selected);
    const version = versions[selected.id] ?? baseline;
    const executable = skillKind(selected) === 'Executable';
    const owner = owners[selected.id];
    const eligible = agents.filter((agent) => !owner || agent.id === owner);
    const hash = hashes[version.instructions];
    const canInstall = selected.enabled && !executable;
    const installed = installations[selected.id] ?? [];
    const updateVersion = (next: Version) => {
      setVersions((current) => ({ ...current, [selected.id]: next }));
      setStatus(`Version ${next.label} is active.`);
    };

    return (
      <div ref={root} className="space-y-5 text-[var(--ink)]">
        <button type="button" className={BTN.ghost} onClick={back}><ArrowLeft size={16} aria-hidden /> Back to skills</button>
        <header>
          <h2 tabIndex={-1} className={`text-title font-semibold ${FOCUS}`}>{selected.name}</h2>
          <p className={muted}>v{version.label}{hash && <> · <code title={hash} className="font-mono">{hash.slice(0, 12)}</code></>} · {skillKind(selected)} · {owner ? 'Private' : 'Studio library'}</p>
        </header>
        <SourceComparison key={selected.id} name={selected.name} resourceId={selected.id} location={selected.source} outcomes={outcomes} />
        <section className={section}>
          <h3 className={heading}>Instructions and trigger</h3>
          <p className="break-words whitespace-pre-wrap text-body">{version.instructions}</p>
          <p className={muted}>Trigger · {selected.trigger || 'On agent invocation'}</p>
          {selected.source && <p className={`${muted} break-all`}>Source · {selected.source}</p>}
          <button type="button" className={BTN.quiet} onClick={() => onToggleSkill(selected.id)}>{selected.enabled ? 'Disable skill' : 'Enable skill'}</button>
          <span className={`ml-2 ${muted}`}>{selected.enabled ? 'Enabled' : 'Disabled'}</span>
        </section>
        <section className={section}>
          <h3 className={heading}>Agent access</h3>
          <p className={muted}>{owner ? 'Only the owner can be assigned this private skill.' : 'Assignment sets scope. Execution approval and harness delivery are managed separately.'}</p>
          <div className="divide-y divide-[var(--border-subtle)]">
            {eligible.map((agent) => {
              const assigned = selected.assignedAgentIds.includes(agent.id);
              const key = `${selected.id}/${agent.id}/${hash}`;
              const approved = approvals.includes(key);
              return (
                <div key={agent.id} role="group" aria-label={`${agent.name} access`} className="flex flex-wrap items-center justify-between gap-3 py-3">
                  <div className="min-w-0">
                    <div className="text-body font-medium">{agent.name}</div>
                    <p className={muted}>{assigned ? 'Assigned' : 'Unassigned'} · {ENGINES[agent.engine].name}</p>
                    {assigned && <p className={muted}>{!selected.enabled ? 'Skill disabled.' : executable
                      ? approved ? 'Execution approved for this hash.' : hash ? 'Fresh execution approval required.' : 'Content hash unavailable.'
                      : 'Execution approval not required.'}</p>}
                  </div>
                  <div className="flex flex-wrap gap-2">
                    <button type="button" className={BTN.quiet} onClick={() => onToggleSkillAgent(selected.id, agent.id)}>
                      {assigned ? 'Unassign' : 'Assign'}
                    </button>
                    {selected.enabled && assigned && executable && hash && !approved && (
                      <button type="button" className={BTN.quiet} onClick={() => setApprovals((current) => [...current, key])}>
                        Approve this version
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
            {eligible.length === 0 && <p className={muted}>No agents available.</p>}
          </div>
        </section>
        <section className={section}>
          <h3 className={heading}>Harness delivery</h3>
          <p className={muted}>Session delivery is unverified. A harness may require explicit installation.</p>
          <p className={muted}>{executable ? 'Harness installation is available for text skills.' : !selected.enabled ? 'Enable this text skill to install it in a harness.' : owner ? 'Private skills remain available to their owner in Studio.' : 'Enabled text skills can be installed into a harness.'}</p>
          <div className="flex flex-wrap items-center gap-2">
            <select aria-label="Harness" className={FIELD} value={installEngine} disabled={!canInstall || !!owner}
              onChange={(event) => setInstallEngine(event.target.value as EngineId)}>
              {Object.entries(ENGINES).map(([id, engine]) => <option key={id} value={id}>{engine.name}</option>)}
            </select>
            <button type="button" className={BTN.quiet} disabled={!canInstall || !!owner || installed.includes(installEngine)} onClick={() => {
              setInstallations((current) => ({ ...current, [selected.id]: [...installed, installEngine] }));
              setStatus(`Installation previewed for ${ENGINES[installEngine].name}.`);
            }}>Install in harness</button>
          </div>
          {!!installed.length && <p className={muted}>Previewed installs · {installed.map((engine) => ENGINES[engine].name).join(', ')}</p>}
        </section>
        <details className={section}>
          <summary className={`${heading} ${FOCUS}`}>Version history</summary>
          {selected.id === goRunnerId ? (
            <>
              <p className={muted}>v{baseline.label} and v{changedRunner.label}</p>
              <div className="flex flex-wrap gap-2">
                <button type="button" className={BTN.quiet} onClick={() => setCompare(!compare)}>{compare ? 'Hide comparison' : 'Compare versions'}</button>
                {version.label === baseline.label
                  ? <button type="button" className={BTN.quiet} onClick={() => updateVersion(changedRunner)}>Load changed version</button>
                  : <button type="button" className={BTN.quiet} onClick={() => updateVersion(baseline)}>Restore v{baseline.label}</button>}
              </div>
              {compare && <div className="space-y-2 text-body-sm"><p>v{baseline.label} · {baseline.instructions}</p><p>v{changedRunner.label} · {changedRunner.instructions}</p></div>}
            </>
          ) : <p className={muted}>Only v{version.label} is available.</p>}
        </details>
        <button type="button" className={BTN.quiet} disabled={!selected.enabled} onClick={() => setStatus('Preview check complete. Review the trigger and instructions above.')}>Test skill</button>
        {status && <p role="status" className={muted}>{status}</p>}
      </div>
    );
  }

  if (addMode) {
    return (
      <div ref={root} className="space-y-4 text-[var(--ink)]">
        <button type="button" className={BTN.ghost} onClick={back}><ArrowLeft size={16} aria-hidden /> Back to skills</button>
        <h2 tabIndex={-1} className={`text-title font-semibold ${FOCUS}`}>Add skill</h2>
        {addMode === 'menu' && (
          <div className="flex flex-wrap gap-2">
            <button type="button" className={BTN.quiet} onClick={() => setAddMode('author')}>Author a skill</button>
            <button type="button" className={BTN.quiet} onClick={() => setAddMode('folder')}>Import skill folder</button>
            <button type="button" className={BTN.quiet} onClick={() => setAddMode('discover')}>Discover in harnesses</button>
          </div>
        )}
        {addMode === 'author' && (
          <form className="space-y-3 text-body-sm" onSubmit={(event) => {
            event.preventDefault();
            const data = new FormData(event.currentTarget);
            const name = String(data.get('name')).trim();
            const instructions = String(data.get('instructions')).trim();
            if (name && instructions) addNew(name, instructions, String(data.get('trigger')).trim() || 'On agent invocation', data.has('executable'), String(data.get('owner')) || undefined);
          }}>
            <label className="block space-y-1"><span>Skill name</span><input name="name" required className={FIELD} /></label>
            <label className="block space-y-1"><span>Instructions</span><textarea name="instructions" required className={`${FIELD} h-auto py-2`} rows={4} /></label>
            <label className="block space-y-1"><span>Trigger</span><input name="trigger" className={FIELD} /></label>
            <label className="block space-y-1"><span>Visibility</span>
              <select name="owner" className={FIELD}>
                <option value="">Studio library</option>
                {agents.map((agent) => <option key={agent.id} value={agent.id}>Private · {agent.name}</option>)}
              </select>
            </label>
            <label className="flex items-center gap-2"><input name="executable" type="checkbox" className={FOCUS} /> Executable content requires per-agent approval</label>
            <button className={BTN.accent}>Create skill</button>
          </form>
        )}
        {addMode === 'folder' && (
          <div className="space-y-2">
            <label className="block space-y-1 text-body-sm"><span>Choose a folder containing SKILL.md</span>
              <input type="file" {...{ webkitdirectory: '' }} className={`block max-w-full ${FOCUS}`} disabled={loadingFolder} onChange={async (event) => {
                const files = Array.from(event.target.files ?? []);
                const file = files.find((entry) => entry.webkitRelativePath.split('/').length === 2 && entry.name === 'SKILL.md');
                if (!file) { setStatus('The selected folder has no SKILL.md at its root.'); return; }
                setLoadingFolder(true);
                try {
                  const content = (await file.text()).trim();
                  if (!content) { setStatus('SKILL.md is empty.'); return; }
                  const name = file.webkitRelativePath.split('/')[0];
                  const executable = files.some((entry) => entry.webkitRelativePath.split('/').includes('scripts'));
                  setStatus('');
                  addNew(name, content, 'On agent invocation', executable, undefined, file.webkitRelativePath);
                } catch {
                  setStatus('Could not read SKILL.md. Choose the folder again.');
                } finally { setLoadingFolder(false); }
              }} />
            </label>
            {loadingFolder && <p role="status" className={muted}>Reading SKILL.md…</p>}
            {status && <p role="alert" className={muted}>{status}</p>}
          </div>
        )}
        {addMode === 'discover' && (
          <FoundInHarnesses inlineReview kind="skill" studioIds={skills.map(({ id }) => id)} outcomes={outcomes}
            onOutcome={(id, outcome) => setOutcomes((current) => ({ ...current, [id]: outcome }))}
            onImport={(item: FoundItem, source: FoundSource) => onAddSkill({
              id: item.id, name: item.name, description: item.detail, category: 'Docs', version: '1.0.0',
              trigger: 'On agent invocation', requiresApproval: true, enabled: true,
              assignedAgentIds: [], source: source.location,
            })} />
        )}
      </div>
    );
  }

  return (
    <div ref={root} className="space-y-4 text-[var(--ink)]">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 tabIndex={-1} className={`text-display font-semibold ${FOCUS}`}>Skills</h2>
          <p className={muted}>Review instructions, assign agents and approve executable versions.</p>
        </div>
        <button type="button" className={BTN.accent} onClick={(event) => open(event.currentTarget)}><Plus size={16} aria-hidden /> Add skill</button>
      </header>
      {skills.length === 0 && <p className={muted}>No skills in the Studio library yet.</p>}
      <ul className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)]">
        {skills.map((skill) => {
          const version = versions[skill.id] ?? baseVersion(skill);
          const hash = hashes[version.instructions];
          const pending = !skill.enabled || skillKind(skill) !== 'Executable' ? 0
            : skill.assignedAgentIds.filter((agentId) => !approvals.includes(`${skill.id}/${agentId}/${hash}`)).length;
          return (
            <li key={skill.id} className="flex flex-wrap items-start gap-3 py-4">
              <span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-md bg-[var(--surface-2)] text-[var(--ink-secondary)]">
                {skillKind(skill) === 'Executable' ? <SquareTerminal size={16} aria-hidden /> : <BookOpen size={16} aria-hidden />}
              </span>
              <div className="min-w-0 flex-1 basis-48">
                <button type="button" className={`rounded-ds-xs text-left text-body font-semibold hover:underline ${FOCUS}`}
                  onClick={(event) => open(event.currentTarget, skill.id)}>{skill.name}</button>
                <p className={muted}>{skill.trigger}</p>
                <p className={muted}>v{version.label} · {skillKind(skill)} · {owners[skill.id] ? 'Private' : 'Studio library'}</p>
              </div>
              <div className="text-body-sm sm:text-right">
                <p>{skill.enabled ? 'Enabled' : 'Disabled'} · {skill.assignedAgentIds.length} assigned</p>
                {pending > 0 && <p className="text-body-sm text-[var(--warn)]">{pending} awaiting approval</p>}
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
