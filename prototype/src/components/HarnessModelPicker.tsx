import { useMemo, useState } from 'react';
import { Check, Search } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { EFFORTS, HARNESS_LIMITS, HARNESS_MODELS, type Effort } from '../data/agentHome';
import type { EngineId } from '../types/studio';

export interface HarnessChoice {
  engine: EngineId;
  model: string;
  effort: Effort;
}

/** One picker for harness, model and effort, laid out like Orca's agent and model picker. */
export function HarnessModelPicker({ value, onChange }: { value: HarnessChoice; onChange: (next: HarnessChoice) => void }) {
  const [harness, setHarness] = useState<EngineId>(value.engine);
  const [query, setQuery] = useState('');
  const engines = Object.keys(ENGINES) as EngineId[];
  const rows = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return HARNESS_MODELS[harness].map((model) => ({ engine: harness, model }));
    return engines.flatMap((engine) =>
      HARNESS_MODELS[engine]
        .filter((model) => `${ENGINES[engine].name} ${model}`.toLowerCase().includes(q))
        .map((model) => ({ engine, model })),
    );
  }, [engines, harness, query]);

  return (
    <div className="overflow-hidden rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] shadow-[var(--shadow-pop)]">
      <label className="flex items-center gap-2 border-b border-[var(--border-subtle)] px-3 py-2">
        <Search className="h-3.5 w-3.5 text-[var(--ink-muted)]" aria-hidden />
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search all models and harnesses"
          aria-label="Search all models and harnesses"
          className="w-full bg-transparent text-body text-[var(--ink)] outline-none placeholder:text-[var(--ink-muted)]"
        />
      </label>
      <div className="flex">
        <div role="tablist" aria-label="Harness" className="flex flex-col gap-1 border-r border-[var(--border-subtle)] p-2">
          {engines.map((engine) => (
            <button
              key={engine}
              type="button"
              role="tab"
              aria-selected={harness === engine && !query}
              title={ENGINES[engine].name}
              onClick={() => { setHarness(engine); setQuery(''); }}
              className={`flex h-8 w-8 items-center justify-center rounded-ds-sm text-label font-semibold ${
                harness === engine && !query ? 'bg-[var(--surface-hover)] text-[var(--accent)]' : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)]'
              }`}
            >
              {ENGINES[engine].name.slice(0, 2)}
            </button>
          ))}
        </div>
        <ul className="min-w-0 flex-1 p-2">
          {rows.map((row) => {
            const selected = row.engine === value.engine && row.model === value.model;
            return (
              <li key={`${row.engine}:${row.model}`}>
                <button
                  type="button"
                  onClick={() => onChange({ ...value, engine: row.engine, model: row.model })}
                  className={`flex w-full items-center justify-between rounded-ds-sm px-3 py-2 text-left text-body ${
                    selected ? 'bg-[var(--surface-hover)] text-[var(--ink)]' : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  <span>
                    {query ? <span className="text-[var(--ink-muted)]">{ENGINES[row.engine].name} · </span> : null}
                    {row.model}
                  </span>
                  {selected ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" aria-hidden /> : null}
                </button>
              </li>
            );
          })}
          {!rows.length ? <li className="px-3 py-2 text-label text-[var(--ink-muted)]">No model matches</li> : null}
        </ul>
      </div>
      <div className="flex items-center gap-3 border-t border-[var(--border-subtle)] px-3 py-2">
        <span className="w-12 text-label text-[var(--ink-muted)]">{value.effort}</span>
        <div role="radiogroup" aria-label="Effort" className="flex flex-1 items-center gap-2">
          {EFFORTS.map((effort) => (
            <button
              key={effort}
              type="button"
              role="radio"
              aria-checked={value.effort === effort}
              aria-label={`Effort ${effort}`}
              onClick={() => onChange({ ...value, effort })}
              className={`h-3 flex-1 rounded-full ${
                EFFORTS.indexOf(effort) <= EFFORTS.indexOf(value.effort) ? 'bg-[var(--accent)]' : 'bg-[var(--surface-hover)]'
              }`}
            />
          ))}
        </div>
      </div>
      {HARNESS_LIMITS[value.engine] ? (
        <p className="border-t border-[var(--border-subtle)] px-3 py-2 text-label text-[var(--warn)]">{HARNESS_LIMITS[value.engine]}</p>
      ) : null}
    </div>
  );
}
