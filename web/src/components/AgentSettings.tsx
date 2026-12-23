import { useEffect, useId, useState } from 'react';
import { Button, Field, Icon } from 'virtual:legos-design-system';
import { errorText, type Client, type Page, type Schema } from '../lib/client';
import { AccessPicker } from './AccessPicker';
import { AgentIcon, CharacterPicker, characterFor } from './AgentIcon';
import { HarnessIcon, HarnessModelPicker } from './HarnessModelPicker';

type Agent = Schema['Agent'];
type Routine = Schema['Routine'];
export type AgentSettingsTarget = 'overview' | 'soul' | 'skillFile' | 'instructions' | 'memory' | 'tools' | 'skills';
export type AgentTransition = 'archive' | 'restore' | 'delete';

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return <section className="space-y-2">
    <h3 className="px-3 text-heading text-[var(--ink)]">{title}</h3>
    <div className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]">
      {children}
    </div>
  </section>;
}

function Row({ label, value, onClick, accessibleLabel }: { label: string; value?: React.ReactNode; onClick: () => void; accessibleLabel?: string }) {
  return <button type="button" onClick={onClick} aria-label={accessibleLabel} data-ds-raw="full-width settings navigation row"
    className="flex w-full flex-wrap items-center justify-between gap-3 px-3 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]">
    <span>{label}</span>
    <span className="flex items-center gap-2 text-body-sm text-[var(--ink-muted)]">
      {value}
      <Icon name="chevronRight" size={14} />
    </span>
  </button>;
}

export function suggestedAccess(role: string): Schema['AccessLevel'] {
  return ['builder', 'writer'].includes(role.trim().toLowerCase()) ? 'accept-edits' : 'plan';
}

export function useAgentRoutines(api: Client, agentId: string | undefined, spaces: Schema['Space'][], refresh: number) {
  const [routines, setRoutines] = useState<Routine[]>();
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);
  const spaceIds = spaces.flatMap((space) => space.id ? [space.id] : []).join(',');
  useEffect(() => {
    if (!agentId) return;
    let active = true;
    setError('');
    Promise.all(spaceIds.split(',').filter(Boolean).map((id) => api.request<Page<Routine>>(`/spaces/${id}/routines`)))
      .then((pages) => {
        if (active) setRoutines(pages.flatMap(({ data }) => data.items ?? []).filter((item) => item.agent_id === agentId));
      }).catch((err) => { if (active) setError(errorText(err)); });
    return () => { active = false; };
  }, [agentId, api, attempt, refresh, spaceIds]);
  return { routines, error, reload: () => setAttempt((count) => count + 1) };
}

export function AgentProfileEditor({ api, agent, onReload }: {
  api: Client;
  agent: Agent;
  onReload: () => Promise<void>;
}) {
  const nameId = useId();
  const roleId = useId();
  const [name, setName] = useState(agent.name);
  const [role, setRole] = useState(agent.role);
  const [character, setCharacter] = useState(characterFor(agent).id);
  const [error, setError] = useState('');
  const [status, setStatus] = useState('');
  const [busy, setBusy] = useState(false);
  const editedName = name.trim() !== agent.name;
  const editedRole = role.trim() !== agent.role;
  const editedCharacter = character !== characterFor(agent).id;
  const changed = editedName || editedRole || editedCharacter;
  const path = `/agents/${agent.id}`;

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError('');
    setStatus('');
    try { await action(); }
    catch (err) { setError(errorText(err)); }
    finally { setBusy(false); }
  }

  async function saveProfile() {
    const { etag } = await api.request(path);
    await api.request(path, 'PATCH', {
      ...(editedName ? { name: name.trim() } : {}),
      ...(editedRole ? { role: role.trim() } : {}),
      ...(editedCharacter || (editedRole && !agent.character) ? { character } : {}),
    }, etag ? { 'If-Match': etag } : undefined);
    await onReload();
    setStatus('Profile saved');
  }

  return <div className="space-y-5">
    <section className="flex flex-col items-center gap-4" aria-label="Edit profile">
      <CharacterPicker size="sm" value={character} onChange={setCharacter} />
      <fieldset disabled={busy} className="grid w-full gap-4 text-left">
        <Field id={nameId} label="Agent name" maxLength={40} value={name}
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => setName(event.target.value)} />
        <Field id={roleId} label="Role" maxLength={48} value={role}
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => setRole(event.target.value)} />
      </fieldset>
      <Button size="lg" variant="accent" className="w-full" disabled={busy || !changed || !role.trim() || !name.trim()}
        onClick={() => void run(saveProfile)}>Save changes</Button>
    </section>
    {status && <p role="status" className="text-body-sm">{status}</p>}
    {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
  </div>;
}

export function AgentSettings({ modelPage, onOpenModel, onEditProfile, onOpenOrganization, onOpenBudget, api, agent, agents, engines, routineList, archived, protectedAgent, onReload, onTransition }: {
  api: Client;
  agent: Agent;
  agents: Agent[];
  engines: Schema['Engine'][];
  routineList: ReturnType<typeof useAgentRoutines>;
  archived?: boolean;
  protectedAgent?: boolean;
  modelPage?: boolean;
  onOpenModel: () => void;
  onEditProfile: () => void;
  onOpenOrganization?: () => void;
  onOpenBudget?: () => void;
  onReload: () => Promise<void>;
  onTransition: (action: AgentTransition) => Promise<void>;
}) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [confirming, setConfirming] = useState<AgentTransition>();
  const [models, setModels] = useState<Schema['ChatModels']>();
  const engine = engines.find((item) => item.id === agent.engine_id);
  const path = `/agents/${agent.id}`;

  useEffect(() => {
    if (archived || modelPage) return;
    let active = true;
    setModels(undefined);
    api.request<Schema['ChatModels']>(`${path}/chat/model`).then(({ data }) => {
      if (active) setModels(data);
    }, () => { if (active) setModels({}); });
    return () => { active = false; };
  }, [api, path, archived, modelPage, agent.engine_id]);

  const model = models?.items?.find(item => item.id === models.current_model_id)?.name ?? models?.current_model_id;
  const effort = models?.efforts?.find(item => item.id === models.current_effort_id)?.name ?? models?.current_effort_id;
  const harness = [engine?.name || agent.engine_id, model ?? (models ? 'Model unavailable' : 'Loading model…'), effort].filter(Boolean).join(' · ');

  async function update(action: () => Promise<unknown>) {
    setSaving(true);
    setError('');
    try { await action(); return true; }
    catch (err) { setError(errorText(err)); return false; }
    finally { setSaving(false); }
  }

  async function patchCurrent(resource: string, changes: Partial<Agent> | Partial<Routine>) {
    const { etag } = await api.request(resource);
    await api.request(resource, 'PATCH', changes, etag ? { 'If-Match': etag } : undefined);
  }

  function patch(changes: Partial<Agent>) {
    return update(async () => {
      await patchCurrent(path, changes);
      await onReload();
    });
  }

  const picker = <HarnessModelPicker dropdown={modelPage} api={api} agent={agent} agents={agents} engines={engines}
    onSwitch={(engineId) => patch({ engine_id: engineId })} />;

  if (modelPage) return <section className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-3">
    <p className="text-body-sm text-[var(--ink-muted)]">Changes apply to {agent.name}’s next message.</p>
    {picker}
    {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
  </section>;

  return <div className="space-y-5">
    {agent.soul && <p className="line-clamp-2 whitespace-pre-line text-body-sm text-[var(--ink-secondary)]">{agent.soul.split('\n').find(line => line.trim() && !line.startsWith('#'))}</p>}
    <Group title="Agent">
      {archived ? <div className="flex items-center gap-2 px-3 py-2 text-body"><AgentIcon agent={agent} size="sm" />{agent.name} · {agent.role}</div>
        : <Row label="Edit profile" accessibleLabel="Edit profile" value={<><AgentIcon agent={agent} size="sm" />{agent.name} · {agent.role}</>} onClick={onEditProfile} />}
      {archived ? <div className="px-3 py-2 text-body">Harness · {engine?.name || agent.engine_id}</div>
        : <Row label="Harness and model" value={<><HarnessIcon id={agent.engine_id} />{harness}</>} onClick={onOpenModel} />}
      {!archived && <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-body text-[var(--ink)]">
          Home chat access
          <AccessPicker key={engine?.id} api={api} activeEngine={engine} accessPath={`${path}/chat/access`} />
      </div>}
    </Group>
    <Group title="Schedule">
        {routineList.error ? <div className="px-3 py-2 text-body-sm text-[var(--danger)]">
          <p role="alert">{routineList.error}</p><Button variant="quiet" size="sm" onClick={routineList.reload}>Retry</Button>
        </div> : routineList.routines?.length ? routineList.routines.map((item) =>
          <div key={item.id} className="flex flex-wrap items-start justify-between gap-2 px-3 py-2">
            <div className="min-w-0">
              <div className="text-body text-[var(--ink)]">{item.title}</div>
              <div className="text-body-sm text-[var(--ink-secondary)]">{describeSchedule(item.cron)} · Daemon local time</div>
              <details className="text-body-sm text-[var(--ink-secondary)]">
                <summary>Original expression</summary>
                <code className="break-words font-mono text-mono">{item.cron}</code>
              </details>
            </div>
            <label className="settings-toggle-row gap-2 text-body-sm">
              <span>{item.enabled ? 'On' : 'Off'}</span>
              <input type="checkbox" aria-label={`Enable ${item.title}`} checked={item.enabled} disabled={saving || archived} className="settings-checkbox"
                onChange={(event) => {
                  const enabled = event.target.checked;
                  void update(async () => { await patchCurrent(`/routines/${item.id}`, { enabled }); routineList.reload(); });
                }} />
            </label>
          </div>) : <p className="px-3 py-2 text-body-sm text-[var(--ink-muted)]">{routineList.routines ? 'No routines yet' : 'Loading routines…'}</p>}
    </Group>
    {!archived && (onOpenOrganization || onOpenBudget) && <Group title="Organization and budget">
      {onOpenOrganization && <Row label="Organization" value={agents.find(item => item.id === agent.reports_to)?.name ?? (agent.reports_to === 'human' ? 'Human Board' : undefined)} onClick={onOpenOrganization} />}
      {onOpenBudget && <Row label="Manage profile limits" value={agent.budget_monthly_usd == null ? 'No monthly cap' : `${agent.budget_monthly_usd} USD per month`} onClick={onOpenBudget} />}
    </Group>}
    <Group title="Agent status">
      <div className="space-y-2 px-3 py-2">
        {archived && <p className="text-body-sm text-[var(--ink-secondary)]">Identity files and memory are read-only.</p>}
        {confirming ? <>
          <p className="text-body-sm text-[var(--ink-muted)]">{confirming === 'delete'
            ? `Permanently delete ${agent.name}, its identity files and private memory? Shared memory and historical attribution are kept.`
            : confirming === 'restore' ? `Restore access to ${agent.name} so it can accept new work?`
            : `Archive ${agent.name} and stop it from accepting new work? You can restore it at any time.`}</p>
          <div className="flex flex-wrap gap-2">
            <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming(undefined)}>Cancel</Button>
            <Button variant={confirming === 'restore' ? 'accent' : 'danger'} size="sm" disabled={saving}
              onClick={() => void update(() => onTransition(confirming)).then((ok) => { if (ok) setConfirming(undefined); })}>
              {confirming === 'delete' ? 'Confirm permanent deletion' : confirming === 'restore' ? 'Confirm restore' : 'Confirm archive'}
            </Button>
          </div>
        </> : archived ? <div className="flex flex-wrap gap-2">
          <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming('restore')}>Restore</Button>
          {!protectedAgent && <Button variant="danger" size="sm" disabled={saving} onClick={() => setConfirming('delete')}>Delete permanently</Button>}
        </div> : protectedAgent ? <p className="text-body-sm text-[var(--ink-muted)]">This agent is protected from archiving and deletion.</p>
          : <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming('archive')}>Archive agent</Button>}
      </div>
    </Group>
    {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
  </div>;
}

export function describeSchedule(cron: string) {
  const [minute, hour, dayOfMonth, month, dayOfWeek] = cron.trim().split(/\s+/);
  const days = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
  if (!/^\d+$/.test(minute) || !/^\d+$/.test(hour) || dayOfMonth !== '*' || month !== '*') return 'Cron schedule';
  const time = `${hour.padStart(2, '0')}:${minute.padStart(2, '0')}`;
  if (dayOfWeek === '*') return `Daily at ${time}`;
  if (dayOfWeek === '1-5') return `Weekdays at ${time}`;
  if (/^[0-6]$/.test(dayOfWeek)) return `Every ${days[Number(dayOfWeek)]} at ${time}`;
  return 'Cron schedule';
}
