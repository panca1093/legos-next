import { useEffect, useId, useRef, useState } from 'react';
import { BookOpen, Check, ChevronDown, Download, Lock, Plus, RefreshCw } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { FOUND_IN_HARNESSES, IMPORT_CHANGES, type FoundItem, type FoundSource, type ImportChange } from '../data/agentHome';
import type { AgentProfile, EngineId, McpServer } from '../types/studio';

import { AppTile, ConnectorCatalog } from './ConnectorCatalog';
import { HarnessIcon } from './HarnessIcon';
import { BTN, FOCUS } from './OnboardingV3';
import { Reveal, Switch } from './SettingsControls';

const ENGINE_IDS = Object.keys(ENGINES) as EngineId[];

function Chip({ on, label, onClick }: { on: boolean; label: string; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onClick}
      className={`rounded-ds-md border px-2 py-1 text-label ${on ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}
    >
      {label}
    </button>
  );
}

export type SourceOutcome = 'conflict' | 'partial' | 'moved';

const ORIGINAL_STATE = { unchanged: 'Unchanged since import', changed: 'Changed since import', missing: 'Missing from the latest scan', moved: 'Missing from the latest scan' };

function comparisonText({ original, studio }: ImportChange) {
  const studioNote = studio === 'changed' ? ' The Studio copy changed; its edits stay independent.' : '';
  if (original === 'changed') return studio === 'changed'
    ? { line: 'Conflict: the original and the Studio copy both changed. Both versions are kept.', review: 'Review conflict' }
    : { line: 'The original changed since import.', review: 'Review source changes' };
  const line = original === 'moved' ? `Moved to Studio. Studio removed the original itself.${studioNote}`
    : original === 'missing' ? `The original source is missing. The Studio copy is kept.${studioNote}`
      : studioNote.trim() || 'No changes since import.';
  return { line, review: studio === 'changed' ? 'Review Studio changes' : undefined };
}

export function SourceComparison({ name, resourceId, location, outcomes }: {
  name: string;
  resourceId: string;
  location?: string;
  outcomes: Record<string, SourceOutcome>;
}) {
  const [reviewing, setReviewing] = useState(false);
  const [observedAt, setObservedAt] = useState(() => Date.now());
  const trigger = useRef<HTMLButtonElement>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const titleId = useId();
  const reviewId = useId();
  useEffect(() => { if (reviewing) reviewHeading.current?.focus(); }, [reviewing]);
  const source = FOUND_IN_HARNESSES.flatMap(({ sources }) => sources).find((entry) => location && entry.location === location);
  if (!source) return null;
  const change: ImportChange = outcomes[source.id] === 'moved' ? { original: 'moved', studio: 'unchanged' }
    : IMPORT_CHANGES[source.id] ?? { original: 'unchanged', studio: 'unchanged' };
  const { line, review } = comparisonText(change);
  const label = ENGINES[source.harness].name;
  const close = () => {
    setReviewing(false);
    requestAnimationFrame(() => trigger.current?.focus());
  };
  return (
    <section aria-labelledby={titleId} className="space-y-3 rounded-ds-md border border-[var(--border-subtle)] p-4 text-body-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 id={titleId} className="text-body font-semibold">Changes since import</h4>
        <button type="button" className={BTN.quietSm} onClick={() => setObservedAt(Date.now())}>Refresh scan</button>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0 flex-1 basis-48">
          <p className={review ? 'text-[var(--ink)]' : 'text-[var(--ink-secondary)]'}>{line}</p>
          <p className="break-all text-label text-[var(--ink-muted)]">{label}</p>
        </div>
        {review ? <button ref={trigger} type="button" className={BTN.quietSm} onClick={() => setReviewing(true)}>{review}</button> : null}
      </div>
      {reviewing && review ? (
        <section aria-labelledby={reviewId} className="space-y-2 border-t border-[var(--border-subtle)] pt-3" onKeyDown={(event) => {
          if (event.key !== 'Escape') return;
          event.stopPropagation();
          close();
        }}>
          <h5 id={reviewId} ref={reviewHeading} tabIndex={-1} className="break-words text-body font-semibold">Source comparison for {name}</h5>
          <p>{line}</p>
          <dl className="space-y-1 break-all">
            {[
              ['Original', ORIGINAL_STATE[change.original]],
              ['Studio copy', `${ORIGINAL_STATE[change.studio]} · ${name} (${resourceId})`],
              ['Source', label],
              ['Observed', new Date(observedAt).toLocaleString()],
            ].map(([term, value]) => <div key={term}>
              <dt className="text-label text-[var(--ink-muted)]">{term}</dt><dd>{value}</dd>
            </div>)}
          </dl>
          <p className="text-label text-[var(--ink-muted)]">This review is read-only. Refresh scan reads both sides again without copying or removing anything.</p>
          <div className="flex justify-end"><button type="button" className={BTN.quietSm} onClick={close}>Close</button></div>
        </section>
      ) : null}
    </section>
  );
}

function Sources({ harnesses }: { harnesses: EngineId[] }) {
  return (
    <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
      {harnesses.map((id) => <span key={id} className="flex items-center gap-1"><HarnessIcon id={id} />{ENGINES[id].name}</span>)}
    </span>
  );
}

export function FoundInHarnesses({
  kind, studioIds, outcomes, onOutcome, onImport, studioMatches = [],
}: {
  kind: FoundItem['kind'];
  studioMatches?: string[];
  studioIds: string[];
  outcomes: Record<string, SourceOutcome>;
  onOutcome: (sourceId: string, outcome: SourceOutcome) => void;
  onImport: (item: FoundItem, source: FoundSource, mode: 'copy' | 'move') => void;
}) {
  const [filter, setFilter] = useState<EngineId | 'all'>('all');
  const [adding, setAdding] = useState<{ id: string; sourceId: string; keep: boolean }>();
  const [scanning, setScanning] = useState(false);
  const [showReadOnly, setShowReadOnly] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const noun = kind === 'mcp' ? 'app' : 'skill';
  const all = FOUND_IN_HARNESSES.filter((item) => item.kind === kind)
    .map((item) => ({ ...item, sources: item.sources.filter(({ id }) => outcomes[id] !== 'moved') }))
    .filter((item) => item.sources.length > 0);
  const present = ENGINE_IDS.filter((id) => all.some((item) => item.sources.some(({ harness }) => harness === id)));
  const items = filter === 'all' ? all : all.filter((item) => item.sources.some(({ harness }) => harness === filter));
  const own = items.filter((item) => !item.inherited);
  const readOnly = items.filter((item) => item.inherited);
  const harnessesOf = (item: FoundItem) => [...new Set(item.sources.map(({ harness }) => harness))];

  useEffect(() => { if (adding?.id) panel.current?.querySelector<HTMLElement>('button, [role="switch"]')?.focus(); }, [adding?.id]);

  function confirm(item: FoundItem, source: FoundSource, keep: boolean) {
    const previous = outcomes[source.id];
    if (!keep && source.moveResult === 'conflict' && previous !== 'conflict') onOutcome(source.id, 'conflict');
    else {
      if (!studioIds.includes(item.id)) onImport(item, source, keep ? 'copy' : 'move');
      if (!keep) onOutcome(source.id, source.moveResult === 'partial' && previous !== 'partial' ? 'partial' : 'moved');
    }
    setAdding(undefined);
  }

  function row(item: FoundItem) {
    const inStudio = studioIds.includes(item.id);
    const problem = item.sources.map(({ id }) => outcomes[id]).find(Boolean);
    const open = adding?.id === item.id;
    const source = open ? item.sources.find(({ id }) => id === adding.sourceId)! : item.sources[0];
    const harness = ENGINES[source.harness].name;
    const keep = !open || adding.keep;
    return (
      <li key={item.id}>
        <div className="flex flex-wrap items-center gap-3 px-4 py-3">
          {kind === 'mcp' ? <AppTile name={item.name} /> : <span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-md bg-[var(--surface-hover)] text-[var(--ink-secondary)]"><BookOpen size={16} aria-hidden /></span>}
          <div className="min-w-0 flex-1 basis-32">
            <h4 className="break-words text-body font-medium">{item.name}</h4>
            <div className="text-body-sm text-[var(--ink-muted)]"><Sources harnesses={harnessesOf(item)} />{!inStudio && studioMatches.includes(item.id) && <span className="block">May already be in Studio</span>}</div>
          </div>
          {item.inherited ? <Lock size={14} role="img" aria-label="Read-only" className="text-[var(--ink-muted)]" />
            : problem ? <button type="button" className={BTN.quietSm} onClick={() => setAdding({ id: item.id, sourceId: item.sources[0].id, keep: false })}>Try again<span className="sr-only"> for {item.name}</span></button>
              : inStudio ? <span className="flex items-center gap-1 text-body-sm text-[var(--ok)]"><Check size={14} aria-hidden /> In Studio</span>
                : <button type="button" aria-expanded={open} className={BTN.quietSm} onClick={() => setAdding(open ? undefined : { id: item.id, sourceId: item.sources[0].id, keep: true })}><Plus size={14} aria-hidden /> Add<span className="sr-only"> {item.name}</span></button>}
        </div>
        {problem && !open && <p role="status" className="px-4 pb-3 text-body-sm text-[var(--warn)]">{problem === 'partial'
          ? `Added to Studio, but still in ${harness}.` : `Not added. It changed in ${harness} while you were moving it.`}</p>}
        {!item.inherited && <Reveal open={open}>
          <div ref={open ? panel : undefined} className="mx-4 mb-3 space-y-3 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm"
            onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); setAdding(undefined); } }}>
            {item.sources.length > 1 && (
              <div role="group" aria-label="Add from" className="flex flex-wrap items-center gap-2">
                <span className="text-[var(--ink-secondary)]">Add from</span>
                {item.sources.map((entry) => (
                  <button key={entry.id} type="button" aria-pressed={entry.id === source.id} onClick={() => adding && setAdding({ ...adding, sourceId: entry.id })}
                    className={`flex items-center gap-1 rounded-ds-pill border px-3 py-1 text-label font-medium transition-colors ${FOCUS} ${entry.id === source.id ? 'border-[var(--accent)] bg-[var(--surface)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
                    <HarnessIcon id={entry.harness} />{ENGINES[entry.harness].name}
                  </button>
                ))}
              </div>
            )}
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="font-medium">Keep it in {harness} too</div>
                <div className="text-[var(--ink-muted)]">{!keep ? `Removed from ${harness} once Studio has checked its copy.` : `${harness} can still use it outside Studio.`}</div>
              </div>
              <Switch label={`Keep ${item.name} in ${harness} too`} checked={keep} onChange={(next) => adding && setAdding({ ...adding, keep: next })} />
            </div>
            <div className="flex justify-end gap-2">
              <button type="button" className={BTN.quietSm} onClick={() => setAdding(undefined)}>Cancel</button>
              <button type="button" className={BTN.accentSm} onClick={() => confirm(item, source, keep)}>{keep ? 'Add to Studio' : 'Move to Studio'}</button>
            </div>
          </div>
        </Reveal>}
      </li>
    );
  }

  const card = 'divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]';
  return (
    <section aria-label={`On this computer · ${noun}s`} className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <div role="group" aria-label="Filter by source" className="flex flex-1 flex-wrap gap-2">
          {(['all', ...present] as const).map((id) => (
            <button key={id} type="button" aria-pressed={filter === id} onClick={() => setFilter(id)}
              className={`flex items-center gap-1 rounded-ds-pill border px-3 py-1 text-label font-medium transition-colors ${FOCUS} ${filter === id ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
              {id !== 'all' && <HarnessIcon id={id} />}{id === 'all' ? 'All' : ENGINES[id].name}
            </button>
          ))}
        </div>
        <button type="button" aria-label="Scan again" title="Scan again" disabled={scanning} className={`rounded-ds-sm p-2 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] ${FOCUS}`}
          onClick={() => { setScanning(true); window.setTimeout(() => setScanning(false), 700); }}>
          <RefreshCw size={16} aria-hidden className={scanning ? 'animate-spin' : ''} />
        </button>
      </div>
      {own.length > 0 && <ul className={card}>{own.map(row)}</ul>}
      {readOnly.length > 0 && (
        <div className={card}>
          <button type="button" aria-expanded={showReadOnly} onClick={() => setShowReadOnly(!showReadOnly)}
            className={`flex w-full items-center gap-3 rounded-ds-md px-4 py-3 text-left hover:bg-[var(--surface-hover)] ${FOCUS}`}>
            <span className="grid h-8 w-8 shrink-0 place-items-center text-[var(--ink-muted)]"><ChevronDown size={16} aria-hidden className={`transition-transform duration-200 ${showReadOnly ? '' : '-rotate-90'}`} /></span>
            <span><span className="block text-body font-medium">{readOnly.length} read-only</span><span className="block text-body-sm text-[var(--ink-muted)]">Built into a plugin or signed in elsewhere, so Studio cannot add them</span></span>
          </button>
          <Reveal open={showReadOnly}><ul className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)]">{readOnly.map(row)}</ul></Reveal>
        </div>
      )}
    </section>
  );
}

/** Per-server scope (G12 D50, D51, D53): by harness, per-agent exceptions, a tool allow-list per agent, Install in a harness. */
export function ServerScope({ server, agents, onChange }: { server: McpServer; agents: AgentProfile[]; onChange: (next: McpServer) => void }) {
  const [toolsFor, setToolsFor] = useState<string | null>(null);
  const harnesses = server.harnesses ?? ENGINE_IDS;
  const reaches = (a: AgentProfile) =>
    !server.agentsOff?.includes(a.id) && (server.agentsOn?.includes(a.id) || harnesses.includes(a.engine));
  const toggleHarness = (e: EngineId) =>
    onChange({ ...server, harnesses: harnesses.includes(e) ? harnesses.filter((h) => h !== e) : [...harnesses, e] });
  const toggleAgent = (a: AgentProfile) => {
    const byHarness = harnesses.includes(a.engine);
    const off = new Set(server.agentsOff ?? []);
    const on = new Set(server.agentsOn ?? []);
    if (reaches(a)) { if (byHarness) off.add(a.id); else on.delete(a.id); }
    else { off.delete(a.id); if (!byHarness) on.add(a.id); }
    onChange({ ...server, agentsOff: [...off], agentsOn: [...on] });
  };
  const allowed = (agentId: string) => server.toolsAllowed?.[agentId] ?? server.tools;
  const toggleTool = (agentId: string, tool: string) => {
    const cur = allowed(agentId);
    const next = cur.includes(tool) ? cur.filter((t) => t !== tool) : [...cur, tool];
    onChange({ ...server, toolsAllowed: { ...server.toolsAllowed, [agentId]: next } });
  };
  const installed = server.installedIn ?? [];

  return (
    <div className="mt-3 space-y-3 border-t border-[var(--border-subtle)] pt-3">
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Available to agents on</div>
        <div className="flex flex-wrap gap-2">
          {ENGINE_IDS.map((e) => <Chip key={e} on={harnesses.includes(e)} label={ENGINES[e].name} onClick={() => toggleHarness(e)} />)}
        </div>
        {server.source ? <p className="text-label text-[var(--ink-muted)]">Default from where it was found: {server.source}</p> : null}
      </div>
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Agents</div>
        <ul className="space-y-1">
          {agents.map((a) => (
            <li key={a.id} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <label className="flex cursor-pointer items-center gap-2 text-body text-[var(--ink)]">
                  <input type="checkbox" checked={reaches(a)} onChange={() => toggleAgent(a)} className="h-4 w-4 accent-[var(--accent-bright)]" />
                  {a.name} <span className="text-label text-[var(--ink-muted)]">· {ENGINES[a.engine].name}</span>
                </label>
                {reaches(a) ? (
                  <button type="button" onClick={() => setToolsFor(toolsFor === a.id ? null : a.id)} className="text-label text-[var(--accent)] hover:underline">
                    {allowed(a.id).length === server.tools.length ? 'All tools' : `${allowed(a.id).length} of ${server.tools.length} tools`}
                  </button>
                ) : null}
              </div>
              {toolsFor === a.id ? (
                <div className="flex flex-wrap gap-2 pl-6">
                  {server.tools.map((t) => <Chip key={t} on={allowed(a.id).includes(t)} label={t} onClick={() => toggleTool(a.id, t)} />)}
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      </div>
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Install in a harness, for use outside Studio</div>
        {installed.length > 0 ? <p className="text-label text-[var(--ink-muted)]">Harness installs provide native access independently of Studio scope.</p> : null}
        <div className="flex flex-wrap gap-2">
          {ENGINE_IDS.map((e) => (
            <button
              key={e}
              type="button"
              aria-pressed={installed.includes(e)}
              onClick={() => onChange({ ...server, installedIn: installed.includes(e) ? installed.filter((h) => h !== e) : [...installed, e] })}
              className={`flex items-center gap-1 rounded-ds-md border px-2 py-1 text-label ${installed.includes(e) ? 'border-[var(--ok)] text-[var(--ok)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}
            >
              {installed.includes(e) ? <Check className="h-3.5 w-3.5" aria-hidden /> : <Download className="h-3.5 w-3.5" aria-hidden />}
              {ENGINES[e].name}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

/** Settings › Connectors entry: opens the shared Add apps catalog (G12 D59, D62). */
export function AddAppsButton({ agents }: { agents: AgentProfile[] }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className={BTN.accent} onClick={() => setOpen(true)}><Plus className="h-4 w-4" aria-hidden /> Add apps</button>
      {open ? <ConnectorCatalog agents={agents} onClose={() => setOpen(false)} /> : null}
    </>
  );
}
