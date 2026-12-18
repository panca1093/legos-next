import { useEffect, useState } from 'react';
import { Button, Field, Icon } from 'virtual:legos-design-system';
import { engineMark } from './StatusBar';
import { errorText, type Client, type Schema } from '../lib/client';

type Models = Schema['ChatModels'] & {
  current_effort_id?: string;
  efforts?: { id?: string; name?: string }[];
};

export function HarnessModelPicker({ api, agent, agents, engines, onSwitch }: {
  api: Client;
  agent: Schema['Agent'];
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  onSwitch: (id: string) => Promise<boolean>;
}) {
  const [harness, setHarness] = useState(agent.engine_id);
  const [query, setQuery] = useState('');
  const [models, setModels] = useState<Record<string, Models>>({});
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [loading, setLoading] = useState(false);
  const available = engines.filter((item) => item.id && (item.status === 'ready' || item.id === agent.engine_id));
  const search = query.trim().toLowerCase();
  const agentForHarness = (id: string) => id === agent.engine_id ? agent.id : agents.find((item) => item.engine_id === id)?.id;
  const sources = JSON.stringify((search ? available.map((item) => item.id!) : [harness])
    .map((id) => [id, agentForHarness(id)]));

  useEffect(() => {
    let active = true;
    const targets = JSON.parse(sources) as [string, string | undefined][];
    setLoading(targets.some(([, id]) => Boolean(id)));
    setError('');
    Promise.allSettled(targets.flatMap(([engine, id]) => id ? [api.request<Models>(`/agents/${id}/chat/model`)
      .then(({ data }) => [engine, data] as const)] : [])).then((results) => {
      if (!active) return;
      setModels((current) => ({ ...current, ...Object.fromEntries(results.flatMap((result) =>
        result.status === 'fulfilled' ? [result.value] : [])) }));
      const failed = results.find((result) => result.status === 'rejected');
      if (failed?.status === 'rejected') setError(errorText(failed.reason));
      setLoading(false);
    });
    return () => { active = false; };
  }, [api, attempt, sources]);

  const current = models[agent.engine_id];
  const options = (search ? available : available.filter((item) => item.id === harness))
    .flatMap((item) => (models[item.id!]?.items ?? []).flatMap((model) =>
      model.id && `${item.name} ${model.name ?? model.id}`.toLowerCase().includes(search)
        ? [{ engine: item.id!, harnessName: item.name, id: model.id, name: model.name ?? model.id }] : []));

  async function apply(engine: string, choice?: { model_id: string; effort_id?: string }) {
    setSaving(true);
    setError('');
    try {
      if (engine !== agent.engine_id && !(await onSwitch(engine))) return;
      if (choice) {
        const { data } = await api.request<Models>(`/agents/${agent.id}/chat/model`, 'POST', choice);
        setModels((current) => ({ ...current, [engine]: data }));
      }
      setHarness(engine);
      setQuery('');
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  return <div className="overflow-hidden rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] shadow-[var(--shadow-pop)]">
    <div className="border-b border-[var(--border-subtle)] p-2">
      <Field label="Search all models and harnesses" placeholder="Search models and harnesses" icon="search" value={query}
        onChange={(e: React.ChangeEvent<HTMLInputElement>) => setQuery(e.target.value)} />
    </div>
    <div className="flex">
      <div className="flex flex-col gap-1 border-r border-[var(--border-subtle)] p-2" aria-label="Harnesses">
        {available.map((item) => <button key={item.id} type="button" disabled={saving} title={item.name} aria-label={item.name}
          aria-pressed={item.id === harness && !search} onClick={() => { setHarness(item.id!); setQuery(''); }}
          className="h-8 w-8 rounded-ds-sm text-label font-semibold text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] aria-pressed:text-[var(--accent)]">
          <span aria-hidden className="text-heading">{engineMark(item.id).mark}</span>
        </button>)}
      </div>
      <ul className="min-w-0 flex-1 p-2" aria-label="Models">
        {options.map((item) => <li key={`${item.engine}:${item.id}`}>
          <button type="button" disabled={saving} aria-pressed={item.engine === agent.engine_id && item.id === current?.current_model_id}
            className="flex w-full items-center justify-between gap-2 rounded-ds-sm px-3 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]"
            onClick={() => void apply(item.engine, { model_id: item.id })}>
            <span>{search && <span className="text-[var(--ink-muted)]">{item.harnessName} · </span>}{item.name}</span>
            {item.engine === agent.engine_id && item.id === current?.current_model_id && <Icon name="check" size={14} />}
          </button>
        </li>)}
        {!options.length && <li className="px-3 py-2 text-label text-[var(--ink-muted)]">{loading ? 'Loading models…' : search ? 'No advertised model matches' : 'Models unavailable'}</li>}
        {!search && harness !== agent.engine_id && <li><Button variant="quiet" size="sm" disabled={saving}
          onClick={() => void apply(harness)}>Use {available.find((item) => item.id === harness)?.name}</Button></li>}
      </ul>
    </div>
    <div className="flex items-center justify-between gap-2 border-t border-[var(--border-subtle)] px-3 py-2 text-label text-[var(--ink-muted)]">
      Effort
      {current?.efforts?.length ? <select aria-label="Effort" disabled={saving || !current.current_model_id} value={current.current_effort_id ?? ''}
        className="rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-1 text-[var(--ink)]"
        onChange={(e) => void apply(agent.engine_id, { model_id: current.current_model_id!, effort_id: e.target.value })}>
        {!current.current_effort_id && <option value="" disabled>Choose effort</option>}
        {current.efforts.map((item) => <option key={item.id} value={item.id}>{item.name ?? item.id}</option>)}
      </select> : <span>{loading ? 'Loading…' : 'Unavailable'}</span>}
    </div>
    {error && <div className="flex items-center justify-between gap-2 px-3 py-2 text-label text-[var(--danger)]">
      <span role="alert">{error}</span><Button variant="quiet" size="sm" onClick={() => setAttempt((value) => value + 1)}>Retry</Button>
    </div>}
  </div>;
}
