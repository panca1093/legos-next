import { useEffect, useId, useState } from 'react';
import { Archive, Clock, Coins, Network, ShieldCheck, UserRound } from 'lucide-react';
import { Button, Field, Select, Switch } from 'virtual:legos-design-system';
import { errorText, type Client, type Page, type Schema } from '../../lib/client';
import { ACCESS_LEVELS, accessLabel } from '../../lib/accessLevels';
import { AgentIcon, CharacterPicker, characterFor } from './AgentIcon';
import { HarnessIcon, HarnessModelPicker } from './HarnessModelPicker';
import { Reveal, SettingsGroup, SettingsLink, SettingsRow, SettingsTile } from '../ui/SettingsControls';

type Agent = Schema['Agent'];
type Routine = Schema['Routine'];
export type AgentSettingsTarget = 'overview' | 'soul' | 'skillFile' | 'instructions' | 'memory' | 'tools' | 'skills';
export type AgentTransition = 'archive' | 'restore' | 'delete';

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

export function AgentProfileEditor({ api, agent, onReload, onCancel }: {
  api: Client;
  agent: Agent;
  onReload: () => Promise<void>;
  onCancel: () => void;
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
      <fieldset disabled={busy} className="grid w-full gap-4 text-left sm:grid-cols-2">
        <Field id={nameId} label="Agent name" maxLength={40} value={name}
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => setName(event.target.value)} />
        <Field id={roleId} label="Role" maxLength={48} value={role}
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => setRole(event.target.value)} />
      </fieldset>
      <div className="flex w-full justify-end gap-2">
        <Button variant="quiet" size="sm" disabled={busy} onClick={onCancel}>Cancel</Button>
        <Button variant="accent" size="sm" disabled={busy || !changed || !role.trim() || !name.trim()}
          onClick={() => void run(saveProfile)}>Save</Button>
      </div>
    </section>
    {status && <p role="status" className="text-body-sm">{status}</p>}
    {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
  </div>;
}

function HomeAccess({ api, accessPath, engine }: { api: Client; accessPath: string; engine?: Schema['Engine'] }) {
  const [access, setAccess] = useState<Schema['ChatAccess']>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const askOnly = engine?.capabilities?.read_only_mode === false;

  async function load(level?: Schema['AccessLevel'] | null) {
    setSaving(true);
    setError('');
    try {
      const { data } = await api.request<Schema['ChatAccess']>(accessPath, level === undefined ? 'GET' : 'POST', level === undefined ? undefined : { level });
      setAccess(data);
      if (level !== undefined) window.dispatchEvent(new CustomEvent('legos:access', { detail: { accessPath, data } }));
    } catch (err) { setError(errorText(err)); }
    finally { setSaving(false); }
  }

  useEffect(() => {
    setAccess(undefined);
    void load();
    function sync(event: Event) {
      const { detail } = event as CustomEvent<{ accessPath: string; data: Schema['ChatAccess'] }>;
      if (detail.accessPath === accessPath) setAccess(detail.data);
    }
    window.addEventListener('legos:access', sync);
    return () => window.removeEventListener('legos:access', sync);
  }, [accessPath, engine?.id]);

  const options = [
    ...ACCESS_LEVELS.map((item) => ({
      id: item.id, label: item.label, disabled: item.id === 'plan' && askOnly,
      note: item.id === 'plan' && askOnly ? 'This engine cannot enforce read-only mode' : `${item.desc}${access?.default === item.id ? ' · Default' : ''}`,
    })),
    ...(access?.source === 'chat' ? [{ id: 'default', label: `Follow default (${accessLabel(access.default)})`, note: 'Drop the choice made for this chat' }] : []),
  ];
  const detail = error || (askOnly ? 'This engine asks before every change at any level.' : ACCESS_LEVELS.find((item) => item.id === access?.level)?.desc);
  return <SettingsRow icon={ShieldCheck} label="Home chat access" detail={detail && <span role={error ? 'alert' : undefined}>{detail}</span>}>
    {error && !access ? <Button variant="quiet" size="sm" onClick={() => void load()}>Retry</Button>
      : <Select label="Home chat access" value={access?.level ?? ''} placeholder="Loading…" options={options} disabled={saving || !access}
      onChange={(next) => void load(next === 'default' ? null : next as Schema['AccessLevel'])} />}
  </SettingsRow>;
}

export function AgentSettings({ onEditProfile, onOpenOrganization, onOpenBudget, api, agent, agents, engines, routineList, archived, protectedAgent, onReload, onTransition }: {
  api: Client;
  agent: Agent;
  agents: Agent[];
  engines: Schema['Engine'][];
  routineList: ReturnType<typeof useAgentRoutines>;
  archived?: boolean;
  protectedAgent?: boolean;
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
  const [picking, setPicking] = useState(false);
  const engine = engines.find((item) => item.id === agent.engine_id);
  const path = `/agents/${agent.id}`;

  useEffect(() => {
    if (archived || picking) return;
    let active = true;
    api.request<Schema['ChatModels']>(`${path}/chat/model`).then(({ data }) => {
      if (active) setModels(data);
    }, () => { if (active) setModels({}); });
    return () => { active = false; };
  }, [api, path, archived, picking, agent.engine_id]);

  const model = models?.items?.find(item => item.id === models.current_model_id)?.name ?? models?.current_model_id;
  const effort = models?.efforts?.find(item => item.id === models.current_effort_id)?.name ?? models?.current_effort_id;
  const engineName = engine?.name || agent.engine_id;
  const harness = [engineName, model ?? (models ? 'Model unavailable' : 'Loading model…'), effort && `${effort} effort`].filter(Boolean).join(' · ');
  const manager = agents.find(item => item.id === agent.reports_to)?.name ?? (agent.reports_to === 'human' ? 'Human Board' : undefined);
  const harnessMark = <SettingsTile><HarnessIcon id={agent.engine_id} /></SettingsTile>;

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

  const soul = agent.soul?.split('\n').find(line => line.trim() && !line.startsWith('#'));
  return <div className="space-y-5">
    {soul && <p className="line-clamp-2 px-1 text-body-sm text-[var(--ink-secondary)]">{soul}</p>}
    <SettingsGroup label="Agent">
      {archived ? <SettingsRow media={<AgentIcon agent={agent} size="md" />} label="Profile" detail={`${agent.name} · ${agent.role}`} />
        : <SettingsLink icon={UserRound} label="Profile" detail={`${agent.name} · ${agent.role}`} onClick={onEditProfile} />}
      {archived ? <SettingsRow media={harnessMark} label="Model" detail={engineName} /> : <div>
        <SettingsLink media={harnessMark} label="Model" detail={picking ? `Changes apply to ${agent.name}’s next message.` : harness}
          expanded={picking} onClick={() => setPicking(!picking)} />
        <Reveal open={picking}>
          {picking && <div className="px-1 pb-3 pt-1">
            <HarnessModelPicker dropdown api={api} agent={agent} agents={agents} engines={engines} onSwitch={(engineId) => patch({ engine_id: engineId })} />
          </div>}
        </Reveal>
      </div>}
      {!archived && <HomeAccess api={api} accessPath={`${path}/chat/access`} engine={engine} />}
    </SettingsGroup>
    <SettingsGroup title="Schedule">
      {routineList.error ? <div className="px-1 py-2 text-body-sm text-[var(--danger)]">
        <p role="alert">{routineList.error}</p><Button variant="quiet" size="sm" onClick={routineList.reload}>Retry</Button>
      </div> : routineList.routines?.length ? routineList.routines.map((item) =>
        <SettingsRow key={item.id} icon={Clock} label={item.title} detail={<>
          {describeSchedule(item.cron)} · Daemon local time
          <details>
            <summary>Original expression</summary>
            <code className="break-words font-mono text-mono">{item.cron}</code>
          </details>
        </>}>
          <Switch label={item.title ?? 'Routine'} checked={Boolean(item.enabled)} disabled={saving || archived}
            onChange={(enabled: boolean) => void update(async () => { await patchCurrent(`/routines/${item.id}`, { enabled }); routineList.reload(); })} />
        </SettingsRow>)
        : <p className="px-1 py-2 text-body-sm text-[var(--ink-muted)]">{routineList.routines ? 'Nothing scheduled.' : 'Loading routines…'}</p>}
    </SettingsGroup>
    <SettingsGroup title="Team and budget">
      {!archived && onOpenOrganization && <SettingsLink icon={Network} label="Reports to" value={manager} onClick={onOpenOrganization} />}
      {!archived && onOpenBudget && <SettingsLink icon={Coins} label="Monthly limit" value={agent.budget_monthly_usd == null ? 'No limit' : `$${agent.budget_monthly_usd}`} onClick={onOpenBudget} />}
      <div>
        <SettingsRow icon={Archive} label={archived ? 'Archived' : 'Archive agent'}
          detail={protectedAgent && !archived ? 'This agent is protected from archiving and deletion.'
            : archived ? 'Its files and memory are kept, read-only' : 'Stops it and keeps its files and memory'}>
          {archived ? <>
            <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming('restore')}>Restore</Button>
            {!protectedAgent && <Button variant="danger" size="sm" disabled={saving} onClick={() => setConfirming('delete')}>Delete</Button>}
          </> : !protectedAgent && <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming('archive')}>Archive</Button>}
        </SettingsRow>
        <Reveal open={Boolean(confirming)}>
          {confirming && <div role="group" aria-label="Confirm" className="mb-3 space-y-2 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm">
            <p>{confirming === 'delete'
              ? `Permanently delete ${agent.name}, its identity files and private memory? Shared memory and historical attribution are kept.`
              : confirming === 'restore' ? `Restore access to ${agent.name} so it can accept new work?`
              : `Archive ${agent.name} and stop it from accepting new work? You can restore it at any time.`}</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming(undefined)}>Cancel</Button>
              <Button variant={confirming === 'delete' ? 'danger' : 'accent'} size="sm" disabled={saving}
                onClick={() => void update(() => onTransition(confirming)).then((ok) => { if (ok) setConfirming(undefined); })}>
                Yes, {confirming}
              </Button>
            </div>
          </div>}
        </Reveal>
      </div>
    </SettingsGroup>
    {error && <p role="alert" className="px-1 py-2 text-body-sm text-[var(--danger)]">{error}</p>}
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
