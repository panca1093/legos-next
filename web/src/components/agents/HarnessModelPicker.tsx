import { useEffect, useId, useRef, useState } from 'react';
import { Button, Field, Icon } from 'virtual:legos-design-system';
import claude from '@lobehub/icons-static-svg/icons/claude-color.svg';
import codex from '@lobehub/icons-static-svg/icons/codex-color.svg';
import antigravity from '@lobehub/icons-static-svg/icons/antigravity-color.svg';
import gemini from '@lobehub/icons-static-svg/icons/gemini-color.svg';
import opencode from '@lobehub/icons-static-svg/icons/opencode.svg';
import kimi from '@lobehub/icons-static-svg/icons/kimi-color.svg';
import copilot from '@lobehub/icons-static-svg/icons/githubcopilot.svg';
import pi from '@lobehub/icons-static-svg/icons/pi.svg';
import { engineMark } from '../app/StatusBar';
import { errorText, type Client, type Schema } from '../../lib/client';

const icons: Record<string, string> = { claude, codex, antigravity, gemini, opencode, pi, kimi, copilot };

export function HarnessIcon({ id }: { id?: string }) {
  const key = id?.replace(/^eng_/, '') ?? '';
  if (!icons[key]) return <Icon name="terminal" size={16} />;
  return <img alt="" src={icons[key]} className={`size-4 shrink-0 ${['pi', 'opencode', 'copilot'].includes(key) ? 'dark:invert' : ''}`} />;
}

type Models = Schema['ChatModels'] & {
  current_effort_id?: string;
  efforts?: { id?: string; name?: string }[];
};

export function HarnessModelPicker({ dropdown = false, api, agent, agents, engines, onSwitch }: {
  dropdown?: boolean;
  api: Client;
  agent: Schema['Agent'];
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  onSwitch: (id: string) => Promise<boolean>;
}) {
  const menuId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const [preview, setPreview] = useState<number>();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!open) return;
    function dismiss(event: PointerEvent) {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    }
    function escape(event: KeyboardEvent) {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      setPreview(undefined);
      setOpen(false);
      trigger.current?.focus();
    }
    document.addEventListener('keydown', escape, true);
    document.addEventListener('pointerdown', dismiss);
    return () => {
      document.removeEventListener('keydown', escape, true);
      document.removeEventListener('pointerdown', dismiss);
    };
  }, [open]);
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

  const model = current?.items?.find(item => item.id === current.current_model_id);
  const efforts = current?.efforts?.filter(item => item.id) ?? [];
  const effort = efforts.find(item => item.id === current?.current_effort_id);
  const effortIndex = preview ?? efforts.findIndex(item => item === effort);
  const effortLabel = efforts[effortIndex]?.name ?? efforts[effortIndex]?.id;
  function commitEffort(index: number) {
    setPreview(undefined);
    if (saving || !current?.current_model_id || !efforts[index] || efforts[index] === effort) return;
    void apply(agent.engine_id, { model_id: current.current_model_id, effort_id: efforts[index].id });
  }
  const engineName = engines.find(item => item.id === agent.engine_id)?.name ?? agent.engine_id;
  const effortName = effort?.name ?? current?.current_effort_id;
  const summary = [engineName, model?.name ?? current?.current_model_id, effortName?.replace(/^./, letter => letter.toUpperCase())].filter(Boolean).join(' · ');

  const menu = <div className="overflow-hidden rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] shadow-[var(--shadow-pop)]">
    <div className={dropdown ? "p-2 [&_.lx-field-label]:sr-only" : "border-b border-[var(--border-subtle)] p-2"}>
      <Field autoFocus={dropdown} label="Search all models and harnesses" placeholder="Search models and harnesses" icon="search" value={query}
        onChange={(e: React.ChangeEvent<HTMLInputElement>) => setQuery(e.target.value)} />
    </div>
    <div className={dropdown ? "flex max-h-64 overflow-y-auto" : "flex"}>
      <div className={dropdown ? 'flex shrink-0 flex-col gap-1 border-r border-[var(--border-subtle)] px-1 pb-2 [&_button]:shrink-0 [&_button[aria-pressed=true]]:bg-[var(--surface-hover)]' : 'flex flex-col gap-1 border-r border-[var(--border-subtle)] p-2'} aria-label="Harnesses">
        {available.map((item) => <button key={item.id} type="button" disabled={saving} title={item.name} aria-label={item.name}
          aria-pressed={item.id === harness && !search} onClick={() => { setHarness(item.id!); setQuery(''); }}
          className="h-8 w-8 rounded-ds-sm text-label font-semibold text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] aria-pressed:text-[var(--accent)]">
          {dropdown ? <span className="flex justify-center"><HarnessIcon id={item.id} /></span>
            : <span aria-hidden className="text-heading">{engineMark(item.id).mark}</span>}
        </button>)}
      </div>
      <ul className={dropdown ? "min-w-0 flex-1 px-1 pb-2 [&_button[aria-pressed=true]]:bg-[var(--surface-hover)] [&_button]:break-words" : "min-w-0 flex-1 p-2"} aria-label="Models">
        {options.map((item) => <li key={`${item.engine}:${item.id}`}>
          <button type="button" disabled={saving} aria-pressed={item.engine === agent.engine_id && item.id === current?.current_model_id}
            className="flex w-full items-center justify-between gap-2 rounded-ds-sm px-3 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]"
            onClick={() => void apply(item.engine, { model_id: item.id })}>
            <span>{search && <span className="text-[var(--ink-muted)]">{item.harnessName} · </span>}{item.name}</span>
            {item.engine === agent.engine_id && item.id === current?.current_model_id && <Icon name="check" size={14} />}
          </button>
        </li>)}
        {!options.length && <li className="px-3 py-2 text-body-sm text-[var(--ink-muted)]">{loading ? 'Loading models…' : search ? 'No advertised model matches' : 'Models unavailable'}</li>}
        {!search && harness !== agent.engine_id && <li><Button variant="quiet" size="sm" disabled={saving}
          onClick={() => void apply(harness)}>Use {available.find((item) => item.id === harness)?.name}</Button></li>}
      </ul>
    </div>
    <div className="flex items-center justify-between gap-2 border-t border-[var(--border-subtle)] px-3 py-2 text-body-sm text-[var(--ink-muted)]">
      Effort
      {dropdown && !search && harness !== agent.engine_id ? <span>Select a model first</span>
        : dropdown && efforts.length > 1 && effort && current?.current_model_id ? <>
          <input type="range" data-ds-raw="discrete effort slider" aria-label="Effort" aria-valuetext={effortLabel}
            className="h-6 min-w-0 flex-1 cursor-pointer accent-[var(--accent)]" aria-disabled={saving}
            min={0} max={efforts.length - 1} value={effortIndex}
            onChange={event => !saving && setPreview(event.currentTarget.valueAsNumber)}
            onPointerUp={event => commitEffort(event.currentTarget.valueAsNumber)}
            onPointerCancel={() => setPreview(undefined)}
            onKeyUp={event => commitEffort(event.currentTarget.valueAsNumber)}
            onBlur={() => setPreview(undefined)} />
          <span className="max-w-24 truncate text-body-sm capitalize text-[var(--ink)]" title={effortLabel}>{effortLabel}</span>
        </>
        : current?.efforts?.length ? <select aria-label="Effort" disabled={saving || !current.current_model_id} value={current.current_effort_id ?? ''}
        className="rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-1 text-[var(--ink)]"
        onChange={(e) => void apply(agent.engine_id, { model_id: current.current_model_id!, effort_id: e.target.value })}>
        {!current.current_effort_id && <option value="" disabled>Choose effort</option>}
        {current.efforts.map((item) => <option key={item.id} value={item.id}>{item.name ?? item.id}</option>)}
      </select> : <span>{loading ? 'Loading…' : 'Unavailable'}</span>}
    </div>
    {error && <div className="flex items-center justify-between gap-2 px-3 py-2 text-body-sm text-[var(--danger)]">
      <span role="alert">{error}</span><Button variant="quiet" size="sm" onClick={() => setAttempt((value) => value + 1)}>Retry</Button>
    </div>}
  </div>;

  if (!dropdown) return menu;
  return <div ref={root} className="relative min-w-0" onBlur={event => {
    if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
  }}>
    <button type="button" ref={trigger} aria-expanded={open} aria-controls={open ? menuId : undefined}
      aria-label={`Choose harness and model, ${summary}`} title={summary} data-ds-raw="model selector with current harness and effort"
      className="flex w-full items-center gap-2 rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface-2)] px-3 py-2 text-left text-body text-[var(--ink)] hover:bg-[var(--surface-hover)]"
      onClick={() => { setHarness(agent.engine_id); setQuery(''); setOpen(!open); }}>
      <HarnessIcon id={agent.engine_id} />
      <span className="min-w-0 flex-1 truncate">{summary}</span>
      <Icon name="chevronDown" className={open ? "rotate-180" : undefined} size={14} />
    </button>
    {open && <div id={menuId} className="absolute inset-x-0 z-10 mt-1 max-w-sm">{menu}</div>}
    {!open && error && <p role="alert" className="mt-1 text-body-sm text-[var(--danger)]">{error}</p>}
  </div>;
}
