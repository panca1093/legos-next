import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Field, IconButton } from 'virtual:legos-design-system';
import { EngineSetup, type EngineSelection } from '../onboarding/FirstAgent';
import { suggestedAccess } from './AgentSettings';
import { CharacterPicker, characterFor, type CharacterId } from './AgentIcon';
import { ACCESS_LEVELS, accessLabel, type AccessLevel } from '../../lib/accessLevels';
import { Client, errorText, type Page } from '../../lib/client';
import { type Agent, type Engine, type Space, type Skill } from './agentDisplay';

type TriBool = 'inherit' | 'true' | 'false';

type DraftAgent = {
  id?: string;
  name: string;
  character: CharacterId;
  role: string;
  title: string;
  reports_to: string;
  soul: string;
  engine_id: string;
  space_ids: string[];
  skills: string[];
  budget_monthly_usd: string;
  can_lead: boolean;
  can_delegate: TriBool;
  can_receive: boolean;
  access_level?: AccessLevel;
};

type EditingState = {
  draft: DraftAgent;
  initial: DraftAgent;
  etag: string | null;
  isNew: boolean;
};

function sameList(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}

function toDraft(ag: Agent, fallbackEngine: string): DraftAgent {
  return {
    id: ag.id,
    name: ag.name || '',
    character: characterFor(ag).id,
    role: ag.role || 'builder',
    title: ag.title || '',
    reports_to: ag.reports_to || 'human',
    soul: ag.soul || '',
    engine_id: ag.engine_id || fallbackEngine,
    space_ids: [...(ag.space_ids || [])],
    skills: [...(ag.skills || [])],
    budget_monthly_usd:
      ag.budget_monthly_usd !== null && ag.budget_monthly_usd !== undefined
        ? String(ag.budget_monthly_usd)
        : '',
    can_lead: Boolean(ag.can_lead),
    can_delegate:
      ag.can_delegate === true ? 'true' : ag.can_delegate === false ? 'false' : 'inherit',
    can_receive: ag.can_receive !== false,
  };
}

type Deps = {
  api: Client;
  agents: Agent[];
  engines: Engine[];
  spaces: Space[];
  topTierAgents: Agent[];
  organizationAgent?: Agent;
  onOrganizationHandled?: () => void;
  onReload: () => Promise<void>;
};

export function useAgentDrawer({ api, engines, spaces, topTierAgents, organizationAgent, onOrganizationHandled, onReload }: Deps) {
  const [editing, setEditing] = useState<EditingState | null>(null);
  const hiringEngine = editing?.isNew ? engines.find((engine) => engine.id === editing.draft.engine_id) : undefined;
  const suggestedLevel = editing?.isNew ? suggestedAccess(editing.draft.role) : undefined;
  const unsupportedPlan = hiringEngine?.capabilities?.read_only_mode === false;
  const blockedPlan = unsupportedPlan && (editing?.draft.access_level ?? suggestedLevel) === 'plan';
  const [drawerError, setDrawerError] = useState('');
  const [saving, setSaving] = useState(false);
  const [skills, setSkills] = useState<Skill[]>([]);
  // Modal focus management
  const drawerNameRef = useRef<HTMLInputElement | null>(null);
  const triggerRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .request<Page<Skill>>('/skills')
      .then(({ data }) => {
        if (alive) setSkills(data.items || []);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api]);

  useEffect(() => {
    if (!editing) return;
    drawerNameRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeDrawer();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [editing]);

  const closeDrawer = () => {
    setEditing(null);
    setDrawerError('');
    requestAnimationFrame(() => triggerRef.current?.focus());
  };

  const selectEngine = useCallback((selection: EngineSelection | null) => {
    setEditing((cur) => cur?.isNew ? { ...cur, draft: { ...cur.draft, engine_id: selection?.id || '' } } : cur);
  }, []);

  const openNewDrawer = () => {
    triggerRef.current = document.activeElement as HTMLElement | null;
    setDrawerError('');
    const defaultSpaces = spaces[0]?.id ? [spaces[0].id] : [];
    const defaultManager = topTierAgents[0]?.id || 'human';
    const draft: DraftAgent = {
      name: '',
      character: 'mechanic',
      role: 'builder',
      title: 'Engineer',
      reports_to: defaultManager,
      soul: '',
      engine_id: '',
      space_ids: defaultSpaces,
      skills: [],
      budget_monthly_usd: '100',
      can_lead: false,
      can_delegate: 'inherit',
      can_receive: true,
    };
    setEditing({ isNew: true, draft, initial: draft, etag: null });
  };

  useEffect(() => {
    if (!organizationAgent?.id) return;
    const agent = organizationAgent;
    triggerRef.current = document.activeElement as HTMLElement | null;
    setDrawerError('');
    const draft = toDraft(agent, engines[0]?.id || 'eng_codex');
    setEditing({ isNew: false, draft, initial: draft, etag: null });
    onOrganizationHandled?.();
  }, [organizationAgent, engines, onOrganizationHandled]);

  const handleSaveAgent = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editing) return;
    const { draft, initial, isNew } = editing;
    if (!draft.name.trim() || !draft.engine_id || blockedPlan) return;
    setSaving(true);
    setDrawerError('');
    try {
      const parsedBudget = draft.budget_monthly_usd.trim()
        ? Number.parseFloat(draft.budget_monthly_usd)
        : null;
      const budgetVal =
        parsedBudget !== null && Number.isFinite(parsedBudget) ? parsedBudget : null;

      if (isNew) {
        const payload: Record<string, unknown> = {
          name: draft.name.trim(),
          character: draft.character,
          role: draft.role.trim() || 'builder',
          title: draft.title.trim(),
          reports_to: draft.reports_to || 'human',
          ...(draft.soul.trim() ? { soul: draft.soul } : {}),
          access_level: draft.access_level ?? suggestedAccess(draft.role),
          engine_id: draft.engine_id,
          space_ids: draft.space_ids,
          skills: draft.skills,
          budget_monthly_usd: budgetVal,
          can_lead: draft.can_lead,
          can_receive: draft.can_receive,
        };
        if (draft.can_delegate !== 'inherit') {
          payload.can_delegate = draft.can_delegate === 'true';
        }
        await api.request<Agent>('/agents', 'POST', payload);
      } else if (draft.id) {
        const patch: Record<string, unknown> = {};
        if (draft.name.trim() !== initial.name) patch.name = draft.name.trim();
        if (draft.character !== initial.character) patch.character = draft.character;
        if (draft.title.trim() !== initial.title) patch.title = draft.title.trim();
        if (draft.reports_to !== initial.reports_to) patch.reports_to = draft.reports_to || 'human';
        if (!sameList(draft.space_ids, initial.space_ids)) patch.space_ids = draft.space_ids;
        if (!sameList(draft.skills, initial.skills)) patch.skills = draft.skills;
        if (draft.budget_monthly_usd !== initial.budget_monthly_usd) {
          patch.budget_monthly_usd = budgetVal;
        }
        if (draft.can_lead !== initial.can_lead) patch.can_lead = draft.can_lead;
        if (draft.can_receive !== initial.can_receive) patch.can_receive = draft.can_receive;
        if (draft.can_delegate !== initial.can_delegate) {
          patch.can_delegate =
            draft.can_delegate === 'inherit' ? null : draft.can_delegate === 'true';
        }
        if (Object.keys(patch).length > 0) {
          const { etag } = await api.request<Agent>(`/agents/${draft.id}`);
          await api.request<Agent>(`/agents/${draft.id}`, 'PATCH', patch, etag ? { 'If-Match': etag } : undefined);
        }
      }
      await onReload();
      closeDrawer();
    } catch (err) {
      setDrawerError(errorText(err));
    } finally {
      setSaving(false);
    }
  };
  return { editing, setEditing, suggestedLevel, unsupportedPlan, blockedPlan, drawerError, saving, skills, drawerNameRef, closeDrawer, selectEngine, openNewDrawer, handleSaveAgent };
}

type Props = {
  drawer: ReturnType<typeof useAgentDrawer> & { editing: EditingState };
  api: Client;
  agents: Agent[];
  spaces: Space[];
};

export function AgentDrawer({ drawer, api, agents, spaces }: Props) {
  const { editing, setEditing, suggestedLevel, unsupportedPlan, blockedPlan, drawerError, saving, skills, drawerNameRef, closeDrawer, selectEngine, handleSaveAgent } = drawer;
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={editing.isNew ? 'Hire agent' : `Edit ${editing.draft.name}`}
      className="fixed inset-0 z-50 flex justify-end bg-[var(--scrim)]"
      onClick={closeDrawer}
    >
      <form
        onClick={(e) => e.stopPropagation()}
        onSubmit={(e) => void handleSaveAgent(e)}
        className="flex h-full w-full max-w-md flex-col border-l border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
      >
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
          <h2 className="text-title text-[var(--ink)]">
            {editing.isNew ? 'Hire agent into org chart' : 'Organization'}
          </h2>
          <IconButton icon={editing.isNew ? 'x' : 'arrowLeft'} label="Close drawer" onClick={closeDrawer} />
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto p-5">
          {drawerError ? (
            <p role="alert" className="rounded-ds-md bg-[var(--danger-tint)] px-3 py-2 text-body-sm text-[var(--danger)]">
              {drawerError}
            </p>
          ) : null}

          {editing.isNew && <CharacterPicker size="sm" value={editing.draft.character} onChange={(character) => setEditing({ ...editing, draft: { ...editing.draft, character } })} />}

          <div className="grid grid-cols-2 gap-3">
            <label className="lx-field">
              <span className="lx-field-label">Name</span>
              <span className="lx-input">
                <input data-ds-raw="needs ref and required" ref={drawerNameRef} type="text" required value={editing.draft.name}
                  onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, name: e.target.value } })} />
              </span>
            </label>
            <Field label="Title" value={editing.draft.title}
              onChange={(e: React.ChangeEvent<HTMLInputElement>) => setEditing({ ...editing, draft: { ...editing.draft, title: e.target.value } })} />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <label className="engine-picker-field">
              Reports to
              <select className="engine-picker-select" value={editing.draft.reports_to}
                onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, reports_to: e.target.value } })}>
                <option value="human">You (Board)</option>
                {agents.filter((a) => a.id !== editing.draft.id).map((a) => (
                  <option key={a.id} value={a.id}>{a.name} {a.title ? `(${a.title})` : ''}</option>
                ))}
              </select>
            </label>
            <label className="lx-field">
              <span className="lx-field-label">Monthly cap (USD)</span>
              <span className="lx-input lx-input-mono">
                <input data-ds-raw="numeric with min/step" type="number" min={0} step="any" placeholder="No limit" value={editing.draft.budget_monthly_usd}
                  onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, budget_monthly_usd: e.target.value } })} />
              </span>
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-4 text-body-sm text-[var(--ink-secondary)]">
            <label className="settings-toggle-row items-center gap-2">
              <input className="settings-checkbox" type="checkbox" checked={editing.draft.can_lead}
                onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, can_lead: e.target.checked } })} />
              Can lead
            </label>
            <label className="settings-toggle-row items-center gap-2">
              <input className="settings-checkbox" type="checkbox" checked={editing.draft.can_receive}
                onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, can_receive: e.target.checked } })} />
              Can receive A2A
            </label>
            <label className="flex items-center gap-2">
              <span className="text-[var(--ink-muted)]">Delegation</span>
              <select aria-label="Delegation permission" className="engine-picker-select w-auto" value={editing.draft.can_delegate}
                onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, can_delegate: e.target.value as TriBool } })}>
                <option value="inherit">Default (lead)</option>
                <option value="true">Allowed</option>
                <option value="false">Blocked</option>
              </select>
            </label>
          </div>

          {editing.isNew && <>
            <Field label="Role" value={editing.draft.role} onChange={(e: React.ChangeEvent<HTMLInputElement>) =>
              setEditing({ ...editing, draft: { ...editing.draft, role: e.target.value.slice(0, 48) } })} />
            <label className="engine-picker-field">
              Home chat access
              <select className="engine-picker-select"
                value={editing.draft.access_level ?? ''} onChange={(e) => setEditing({ ...editing,
                  draft: { ...editing.draft, access_level: e.target.value ? e.target.value as AccessLevel : undefined },
                })}>
                <option value="">Role suggestion ({accessLabel(suggestedLevel!)})</option>
                {ACCESS_LEVELS.map((item) => <option key={item.id} value={item.id} disabled={item.id === 'plan' && unsupportedPlan}>{item.label}</option>)}
              </select>
            </label>
            {blockedPlan && <p className="text-body-sm text-[var(--warn)]">Plan is unavailable with this harness. Choose an access level to continue.</p>}
            <label className="engine-picker-field">
              Working principle (soul)
              <textarea data-ds-raw="multiline" rows={2} value={editing.draft.soul} maxLength={4000}
                placeholder="Use the role’s default"
                onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, soul: e.target.value } })}
                className="engine-picker-textarea resize-none" />
            </label>
            <EngineSetup api={api} onReady={selectEngine} />
          </>}

          {spaces.length > 0 ? (
            <div className="space-y-2">
              <div className="lx-field-label">Spaces</div>
              <div className="flex flex-wrap gap-2">
                {spaces.map((sp) => {
                  const sid = sp.id || '';
                  const active = editing.draft.space_ids.includes(sid);
                  return (
                    <button
                      key={sid}
                      type="button"
                      onClick={() => {
                        const next = active
                          ? editing.draft.space_ids.filter((s) => s !== sid)
                          : [...editing.draft.space_ids, sid];
                        setEditing({
                          ...editing,
                          draft: { ...editing.draft, space_ids: next },
                        });
                      }}
                      aria-pressed={active} data-ds-raw="toggle chip"
                      className="rounded-ds-pill border border-[var(--border-subtle)] px-3 py-1 text-body-sm text-[var(--ink-secondary)] hover:border-[var(--border-strong)] aria-pressed:border-[var(--accent)] aria-pressed:bg-[var(--accent-tint)] aria-pressed:font-medium aria-pressed:text-[var(--accent)]"
                    >
                      {sp.name}
                    </button>
                  );
                })}
              </div>
            </div>
          ) : null}

          {skills.length > 0 ? (
            <div className="space-y-2">
              <div className="lx-field-label">Skills</div>
              <div className="flex flex-wrap gap-2">
                {skills.map((sk) => {
                  const slug = sk.slug || '';
                  const active = editing.draft.skills.includes(slug);
                  return (
                    <button
                      key={slug}
                      type="button"
                      onClick={() => {
                        const next = active
                          ? editing.draft.skills.filter((s) => s !== slug)
                          : [...editing.draft.skills, slug];
                        setEditing({
                          ...editing,
                          draft: { ...editing.draft, skills: next },
                        });
                      }}
                      aria-pressed={active} data-ds-raw="toggle chip"
                      className="rounded-ds-pill border border-[var(--border-subtle)] px-3 py-1 text-body-sm text-[var(--ink-secondary)] hover:border-[var(--border-strong)] aria-pressed:border-[var(--accent)] aria-pressed:bg-[var(--accent-tint)] aria-pressed:font-medium aria-pressed:text-[var(--accent)]"
                    >
                      {sk.name || slug}
                    </button>
                  );
                })}
              </div>
            </div>
          ) : null}

        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-4">
          <div className="flex items-center gap-2">
            <Button variant="quiet" onClick={closeDrawer}>Cancel</Button>
            <Button type="submit" variant="accent" disabled={saving || !editing.draft.engine_id || blockedPlan}>
              {editing.isNew ? 'Hire agent' : 'Save changes'}
            </Button>
          </div>
        </div>
      </form>
    </div>
  );
}
