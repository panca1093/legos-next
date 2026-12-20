import { useState } from 'react';
import { Check, ChevronRight, Trash2 } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { AGENT_NOTES, AGENT_ROUTINES, HARNESS_MODELS } from '../data/agentHome';
import { HarnessModelPicker, type HarnessChoice } from './HarnessModelPicker';
import { AgentIcon } from './AgentIcon';
import { CharacterCarousel } from './AgentFigure';
import { BTN, FIELD, SELECT } from './OnboardingV3';
import type { AgentProfile, EngineId } from '../types/studio';

export type AgentSettingsTarget = 'soul' | 'instructions' | 'memory' | 'tools' | 'skills';

const ACCESS = ['Plan', 'Accept edits', 'Full access'] as const;

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="space-y-1">
      <h3 className="px-1 text-label font-medium text-[var(--ink-muted)]">{title}</h3>
      <div className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]">
        {children}
      </div>
    </section>
  );
}

function Row({ label, value, onClick }: { label: string; value?: string; onClick?: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex w-full items-center justify-between gap-3 px-3 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]"
    >
      <span>{label}</span>
      <span className="flex items-center gap-1 text-label text-[var(--ink-muted)]">
        {value}
        <ChevronRight className="h-3.5 w-3.5" aria-hidden />
      </span>
    </button>
  );
}

function Toggle({ label, detail, checked, onChange }: { label: string; detail?: string; checked: boolean; onChange: (next: boolean) => void }) {
  return (
    <label className="flex cursor-pointer items-center justify-between gap-3 px-3 py-2">
      <span>
        <span className="block text-body text-[var(--ink)]">{label}</span>
        {detail ? <span className="block text-label text-[var(--ink-muted)]">{detail}</span> : null}
      </span>
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="h-4 w-4 accent-[var(--accent-bright)]" />
    </label>
  );
}

function AgentProfileEditor({ agent, onBack, onSave }: { agent: AgentProfile; onBack: () => void; onSave: (patch: Partial<AgentProfile>) => void }) {
  const [name, setName] = useState(agent.name);
  const [character, setCharacter] = useState(agent.character);
  const [engine, setEngine] = useState<EngineId>(agent.engine);
  const [model, setModel] = useState(HARNESS_MODELS[agent.engine][0]);
  return (
    <form
      aria-label="Your agent"
      onSubmit={(e) => { e.preventDefault(); onSave({ name: name.trim(), character, engine }); onBack(); }}
      className="flex flex-col items-center gap-4"
    >
      <CharacterCarousel size="sm" value={character} onChange={setCharacter} />
      <div className="grid w-full gap-4 text-left">
        <label className="block">
          <span className="mb-1 block text-label text-[var(--ink-2)]">Agent name</span>
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={24} className={FIELD} />
        </label>
        <div className="grid grid-cols-2 gap-2">
          <label className="block">
            <span className="mb-1 block text-label text-[var(--ink-2)]">Harness</span>
            <select aria-label="Harness" className={SELECT} value={engine} onChange={(e) => { const next = e.target.value as EngineId; setEngine(next); setModel(HARNESS_MODELS[next][0]); }}>
              {(Object.keys(ENGINES) as EngineId[]).map((id) => <option key={id} value={id}>{ENGINES[id].name}</option>)}
            </select>
          </label>
          <label className="block">
            <span className="mb-1 block text-label text-[var(--ink-2)]">Model</span>
            <select aria-label="Model" className={SELECT} value={model} onChange={(e) => setModel(e.target.value)}>
              {HARNESS_MODELS[engine].map((m) => <option key={m}>{m}</option>)}
            </select>
          </label>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-label">
          <span className="flex items-center gap-2 font-medium text-[var(--ok)]"><Check className="h-4 w-4" aria-hidden />Signed in · Ready</span>
          <button type="button" className="font-medium text-[var(--accent)] hover:underline">Switch account</button>
        </div>
        <button type="submit" disabled={!name.trim()} className={`${BTN.accent} h-control-lg w-full`}>Save changes</button>
      </div>
    </form>
  );
}

/**
 * One settings component for an agent (G11 D46): the Edit panel in the Agents view and the
 * agent page's Settings view both render it, so nothing is edited in two places.
 */
export function AgentSettings({ agent, onOpen, onDelete, onEngineChange, onSave }: { agent: AgentProfile; onOpen: (target: AgentSettingsTarget) => void; onDelete?: () => void; onEngineChange?: (engine: AgentProfile['engine']) => void; onSave?: (patch: Partial<AgentProfile>) => void }) {
  const [editProfile, setEditProfile] = useState(false);
  const [choice, setChoice] = useState<HarnessChoice>({ engine: agent.engine, model: HARNESS_MODELS[agent.engine][0], effort: 'Med' });
  const [picking, setPicking] = useState(false);
  const [access, setAccess] = useState<(typeof ACCESS)[number]>('Accept edits');
  const [active, setActive] = useState(true);
  const [routines, setRoutines] = useState(AGENT_ROUTINES[agent.id] ?? []);

  if (editProfile) {
    return (
      <div className="space-y-4">
        <button type="button" onClick={() => setEditProfile(false)} className="flex items-center gap-1 text-label text-[var(--ink-muted)] hover:text-[var(--ink)]">
          <ChevronRight className="h-3.5 w-3.5 rotate-180" aria-hidden />Settings
        </button>
        <h3 className="text-title text-[var(--ink)]">Your agent</h3>
        <AgentProfileEditor agent={agent} onBack={() => setEditProfile(false)} onSave={(patch) => { onSave?.(patch); if (patch.engine) onEngineChange?.(patch.engine); }} />
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <button type="button" aria-label="Edit profile" onClick={() => setEditProfile(true)}
        className="flex w-full items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-3 text-left hover:bg-[var(--surface-hover)]">
        <AgentIcon agent={agent} size="md" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-title text-[var(--ink)]">{agent.name}</span>
          <span className="block truncate text-label text-[var(--ink-muted)]">{agent.role}</span>
        </span>
        <ChevronRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" aria-hidden />
      </button>
      <Group title="Agent">
        <Row
          label="Harness and model"
          value={`${ENGINES[choice.engine].name} · ${choice.model} · ${choice.effort}`}
          onClick={() => setPicking((v) => !v)}
        />
        {picking ? (
          <div className="p-2">
            <HarnessModelPicker value={choice} onChange={(next) => { setChoice(next); onEngineChange?.(next.engine); }} />
          </div>
        ) : null}
        <div className="flex items-center justify-between gap-3 px-3 py-2">
          <span className="text-body text-[var(--ink)]">Access</span>
          <div role="radiogroup" aria-label="Access" className="flex rounded-ds-sm bg-[var(--surface-hover)] p-1">
            {ACCESS.map((level) => (
              <button
                key={level}
                type="button"
                role="radio"
                aria-checked={access === level}
                onClick={() => setAccess(level)}
                className={`rounded-ds-sm px-2 py-1 text-label ${access === level ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]' : 'text-[var(--ink-muted)]'}`}
              >
                {level}
              </button>
            ))}
          </div>
        </div>
        <Toggle label="Active" detail="Off stops new runs; files and memory stay" checked={active} onChange={setActive} />
      </Group>

      <Group title="Schedule">
        {routines.length ? routines.map((r) => (
          <Toggle
            key={r.id}
            label={r.title}
            detail={`${r.schedule} · ${r.space}`}
            checked={r.on}
            onChange={(on) => setRoutines((prev) => prev.map((x) => (x.id === r.id ? { ...x, on } : x)))}
          />
        )) : <p className="px-3 py-2 text-label text-[var(--ink-muted)]">No routines yet</p>}
      </Group>

      <Group title="Soul and memory">
        <Row label="Soul" value="SOUL.md" onClick={() => onOpen('soul')} />
        <Row label="Instructions" value="AGENTS.md" onClick={() => onOpen('instructions')} />
        <Row label="Memory" value={`${AGENT_NOTES.length} notes`} onClick={() => onOpen('memory')} />
      </Group>

      <Group title="Access">
        <Row label="Tools" value="4" onClick={() => onOpen('tools')} />
        <Row label="Skills" value={`${agent.skills.length + 1}`} onClick={() => onOpen('skills')} />
      </Group>

      {onDelete ? (
        <button
          type="button"
          onClick={onDelete}
          className="flex items-center gap-2 px-1 text-label font-medium text-[var(--err)] hover:underline"
        >
          <Trash2 className="h-3.5 w-3.5" aria-hidden />
          Delete agent…
        </button>
      ) : null}
    </div>
  );
}
