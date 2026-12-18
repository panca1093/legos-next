import { useEffect, useId, useState } from 'react';
import { Button, Field, Icon } from 'virtual:legos-design-system';
import { errorText, type Client, type Page, type Schema } from '../lib/client';
import { AccessPicker } from './AccessPicker';
import { AgentIcon, CharacterPicker, characterFor } from './AgentIcon';
import { Markdown } from './Markdown';
import { HarnessIcon, HarnessModelPicker } from './HarnessModelPicker';

type Agent = Schema['Agent'];
type Routine = Schema['Routine'];
export type AgentSettingsTarget = 'soul' | 'instructions' | 'memory' | 'tools' | 'skills';
export type AgentTransition = 'archive' | 'restore' | 'delete';

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return <section className="space-y-2">
    <h3 className="px-1 text-body font-medium text-[var(--ink-muted)]">{title}</h3>
    <div className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]">
      {children}
    </div>
  </section>;
}

function Row({ label, value, onClick }: { label: string; value?: React.ReactNode; onClick: () => void }) {
  return <button type="button" onClick={onClick} data-ds-raw="full-width settings navigation row"
    className="flex w-full items-center justify-between gap-3 px-3 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]">
    <span>{label}</span>
    <span className="flex items-center gap-2 text-body text-[var(--ink-muted)]">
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
  const roleId = useId();
  const [role, setRole] = useState(agent.role);
  const [character, setCharacter] = useState(characterFor(agent).id);
  const [preview, setPreview] = useState<{ role: string; text: string; hash: string }>();
  const [error, setError] = useState('');
  const [status, setStatus] = useState('');
  const [busy, setBusy] = useState(false);
  const editedRole = role.trim() !== agent.role;
  const editedCharacter = character !== characterFor(agent).id;
  const changed = editedRole || editedCharacter;
  const path = `/agents/${agent.id}`;
  const file = `${path}/files/SOUL.md`;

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
      ...(editedRole ? { role: role.trim() } : {}),
      ...(editedCharacter || (editedRole && !agent.character) ? { character } : {}),
    }, etag ? { 'If-Match': etag } : undefined);
    await onReload();
    setStatus('Profile saved');
  }

  async function previewSoul() {
    const [{ data: template }, { data: current }] = await Promise.all([
      api.request<{ role: string; text: string }>(`${path}/soul-template`),
      api.request<Schema['AgentFile']>(file),
    ]);
    if (!current.hash) throw new Error('Could not read the current Soul version.');
    if (current.text === template.text) {
      setStatus('Soul already uses this template.');
      return;
    }
    setPreview({ ...template, hash: current.hash });
  }

  async function applySoul() {
    if (!preview) return;
    setPreview(undefined);
    const { data: current } = await api.request<Agent>(path);
    if (current.role !== preview.role) throw new Error('Role changed. Preview the new template before applying it.');
    await api.request(file, 'PUT', { text: preview.text }, { 'If-Match': preview.hash });
    await onReload();
    setStatus('Soul updated');
  }

  return <div className="space-y-5">
    <section className="space-y-3" aria-label="Edit profile">
      <div className="flex items-center gap-3">
        <AgentIcon agent={{ ...agent, role, character }} size="lg" />
        <h2 className="min-w-0 truncate text-title font-semibold">{agent.name}</h2>
      </div>
      <fieldset disabled={busy} className="space-y-3">
        <div className="space-y-2">
          <span className="text-body-sm font-medium text-[var(--ink-muted)]">Avatar</span>
          <CharacterPicker value={character} onChange={value => { setCharacter(value); setPreview(undefined); }} />
        </div>
        <Field id={roleId} label="Role" maxLength={48} value={role}
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => { setRole(event.target.value); setPreview(undefined); }} />
      </fieldset>
      <Button variant="primary" size="sm" disabled={busy || !changed || !role.trim()}
        onClick={() => void run(saveProfile)}>Save profile</Button>
    </section>
    <section className="space-y-3 border-t border-[var(--border-subtle)] pt-4" aria-label="Role Soul">
      <h3 className="text-heading font-semibold">Soul</h3>
      <p className="text-body text-[var(--ink-muted)]">A role change keeps your current Soul. You can preview and apply the default for the saved role here.</p>
      {!preview ? <Button variant="quiet" size="sm" disabled={busy || changed} onClick={() => void run(previewSoul)}>Preview role Soul</Button>
        : <>
          <div className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
            <p className="text-body-sm font-semibold">Proposed SOUL.md</p>
            <Markdown text={preview.text} />
          </div>
          <p className="text-body-sm text-[var(--ink-muted)]">Applying this template replaces the current SOUL.md.</p>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" size="sm" disabled={busy || changed} onClick={() => void run(applySoul)}>
              Use {preview.role} Soul
            </Button>
            <Button variant="quiet" size="sm" disabled={busy} onClick={() => setPreview(undefined)}>Cancel</Button>
          </div>
        </>}
    </section>
    {status && <p role="status" className="text-body-sm">{status}</p>}
    {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
  </div>;
}

export function AgentSettings({ modelPage, onOpenModel, onEditProfile, api, agent, agents, engines, routineList, archived, protectedAgent, onOpen, onReload, onTransition }: {
  api: Client;
  agent: Agent;
  agents: Agent[];
  engines: Schema['Engine'][];
  routineList: ReturnType<typeof useAgentRoutines>;
  archived?: boolean;
  protectedAgent?: boolean;
  modelPage?: boolean;
  onOpenModel?: () => void;
  onEditProfile?: () => void;
  onOpen: (target: AgentSettingsTarget) => void;
  onReload: () => Promise<void>;
  onTransition: (action: AgentTransition) => Promise<void>;
}) {
  const roleId = useId();
  const [role, setRole] = useState(agent.role);
  const [picking, setPicking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [confirming, setConfirming] = useState<AgentTransition>();
  const engine = engines.find((item) => item.id === agent.engine_id);
  const path = `/agents/${agent.id}`;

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
    <h3 className="text-body font-medium text-[var(--ink)]">Harness and model</h3>
    <p className="text-body-sm text-[var(--ink-muted)]">Changes apply to {agent.name}’s next message.</p>
    {picker}
    {error && <p role="alert" className="text-label text-[var(--danger)]">{error}</p>}
  </section>;

  return <div className={onEditProfile ? 'space-y-5' : 'space-y-4'}>
    {onEditProfile && !archived && <button type="button" aria-label="Edit profile" onClick={onEditProfile}
      className="flex w-full items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-3 text-left hover:bg-[var(--surface-hover)]">
      <AgentIcon agent={agent} size="lg" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-title font-semibold">{agent.name}</span>
        <span className="block truncate text-body text-[var(--ink-muted)]">{agent.role}</span>
      </span>
      <Icon name="chevronRight" size={14} />
    </button>}
    {!archived && <>
      <Group title="Agent">
        <Row label="Harness and model" value={onOpenModel ? <><HarnessIcon id={agent.engine_id} />{engine?.name}</> : engine?.name} onClick={onOpenModel ?? (() => setPicking((value) => !value))} />
        {picking && <div className="p-2">{picker}</div>}
        {!onEditProfile && <div className="flex flex-wrap items-end gap-2 px-3 py-2">
          <Field id={roleId} className="min-w-0 flex-1" label="Role" value={role}
            onChange={(event: React.ChangeEvent<HTMLInputElement>) => setRole(event.target.value.slice(0, 48))} />
          <Button variant="quiet" size="sm" disabled={saving || !role.trim() || role.trim() === agent.role}
            onClick={() => void patch({ role: role.trim() })}>Save role</Button>
        </div>}
        <div className="flex items-center justify-between gap-2 px-3 py-2 text-body text-[var(--ink)]">
          Home chat access
          <AccessPicker key={engine?.id} api={api} activeEngine={engine} accessPath={`${path}/chat/access`} />
        </div>
      </Group>
      <Group title="Schedule">
        {routineList.error ? <div className="px-3 py-2 text-label text-[var(--danger)]">
          <p role="alert">{routineList.error}</p><Button variant="quiet" size="sm" onClick={routineList.reload}>Retry</Button>
        </div> : routineList.routines?.length ? routineList.routines.map((item) =>
          <label key={item.id} className="settings-toggle-row cursor-pointer items-center justify-between gap-3 px-3 py-2">
            <span><span className="block text-body text-[var(--ink)]">{item.title}</span>
              <span className="block text-label text-[var(--ink-muted)]">{item.cron}</span></span>
            <input type="checkbox" checked={item.enabled} disabled={saving} className="settings-checkbox"
              onChange={(e) => {
                const enabled = e.target.checked;
                void update(async () => { await patchCurrent(`/routines/${item.id}`, { enabled }); routineList.reload(); });
              }} />
          </label>) : <p className="px-3 py-2 text-label text-[var(--ink-muted)]">{routineList.routines ? 'No routines yet' : 'Loading routines…'}</p>}
      </Group>
    </>}
    <Group title="Soul and memory">
      <Row label="Soul" onClick={() => onOpen('soul')} />
      <Row label="Instructions" onClick={() => onOpen('instructions')} />
      <Row label="Memory" onClick={() => onOpen('memory')} />
    </Group>
    {!archived && <Group title="Access">
      <Row label="Tools" onClick={() => onOpen('tools')} />
      <Row label="Skills" onClick={() => onOpen('skills')} />
    </Group>}
    <Group title="Archive">
      <div className="space-y-2 px-3 py-2">
        {confirming ? <>
          <p className="text-label text-[var(--ink-muted)]">{confirming === 'delete'
            ? `Permanently delete ${agent.name}, its identity files and private memory? Shared memory and historical attribution are kept.`
            : `Archive ${agent.name} and stop it from accepting new work? You can restore it at any time.`}</p>
          <div className="flex flex-wrap gap-2">
            <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming(undefined)}>Cancel</Button>
            <Button variant="danger" size="sm" disabled={saving}
              onClick={() => void update(() => onTransition(confirming)).then((ok) => { if (ok) setConfirming(undefined); })}>
              {confirming === 'delete' ? 'Confirm permanent deletion' : 'Confirm archive'}
            </Button>
          </div>
        </> : archived ? <div className="flex flex-wrap gap-2">
          <Button variant="quiet" size="sm" disabled={saving} onClick={() => void update(() => onTransition('restore'))}>Restore</Button>
          <Button variant="danger" size="sm" disabled={saving} onClick={() => setConfirming('delete')}>Delete permanently</Button>
        </div> : protectedAgent ? <p className="text-label text-[var(--ink-muted)]">This agent is protected from archiving.</p>
          : <Button variant="quiet" size="sm" disabled={saving} onClick={() => setConfirming('archive')}>Archive agent</Button>}
      </div>
    </Group>
    {error && <p role="alert" className="text-label text-[var(--danger)]">{error}</p>}
  </div>;
}
