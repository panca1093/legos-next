import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Check, Copy, Lock } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';
import { copyCapability, errorText, moveCapability, type Client, type Schema } from '../lib/client';
import { AppTile } from './ConnectorSteps';

type Item = Schema['HarnessFoundItem'];
type Source = Schema['HarnessFoundSource'];
type Outcome = { detail?: string };
type Scan = { status: 'loading' } | { status: 'error'; message: string } | { status: 'ready'; items: Item[] };
type Action = { item: Item; mode: 'copy' | 'move'; sources: Source[]; source?: Source };

const NAMES: Record<Schema['CapabilityHarness'], string> = {
  claude: 'Claude', codex: 'Codex', gemini: 'Gemini', antigravity: 'Antigravity', pi: 'pi', opencode: 'OpenCode', kimi: 'Kimi', copilot: 'Copilot',
};

export function FoundInHarnesses({ api, kinds, refresh, onChanged, importedSources = [], onCount }: {
  api: Client;
  kinds: Item['kind'][];
  refresh: number;
  onChanged: () => void;
  importedSources?: readonly string[];
  onCount?: (count: number) => void;
}) {
  const titleId = useId();
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const listHeading = useRef<HTMLHeadingElement>(null);
  const returnFocus = useRef<{ button: HTMLElement; heading: HTMLElement | null }>(null);
  const scanId = useRef(0);
  const [scan, setScan] = useState<Scan>({ status: 'loading' });
  const [harness, setHarness] = useState<Source['harness'] | 'all'>('all');
  const [outcomes, setOutcomes] = useState<Record<string, Outcome>>({});
  const [action, setAction] = useState<Action>();
  const [selectedId, setSelectedId] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const load = useCallback(async () => {
    const id = ++scanId.current;
    setScan({ status: 'loading' });
    try {
      const { data } = await api.request<Schema['HarnessDiscovery']>('/harness/found');
      if (id === scanId.current) setScan({ status: 'ready', items: data.items });
    } catch (reason) {
      if (id === scanId.current) setScan({ status: 'error', message: errorText(reason) });
    }
  }, [api]);
  useEffect(() => {
    void load();
    return () => { scanId.current++; };
  }, [load, refresh]);

  useEffect(() => {
    if (action) reviewHeading.current?.focus();
  }, [action]);

  function close() {
    setAction(undefined);
    requestAnimationFrame(() => {
      const target = returnFocus.current;
      returnFocus.current = null;
      if (target?.button.isConnected && !target.button.matches(':disabled')) target.button.focus();
      else if (target?.heading?.isConnected) target.heading.focus();
      else listHeading.current?.focus();
    });
  }

  async function run(item: Item, mode: Action['mode'], source: Source) {
    setBusy(true);
    setError('');
    setNotice('');
    try {
      if (mode === 'copy') {
        await copyCapability(api, source.source_id);
        setNotice(`Copied ${item.name} to Studio. The original stays in ${NAMES[source.harness]}.`);
        onChanged();
      } else if (source.confirmation) {
        const result = await moveCapability(api, source.source_id, source.confirmation);
        if (result.kind === 'conflict') {
          setError(`Move conflict. ${result.message} Review the source again before confirming.`);
        } else {
          setOutcomes((previous) => {
            if (result.kind === 'partial') return { ...previous, [source.source_id]: { detail: result.detail } };
            const next = { ...previous };
            delete next[source.source_id];
            return next;
          });
          if (result.kind === 'moved') setNotice(`Moved ${item.name} to Studio. ${NAMES[source.harness]} no longer has the original.`);
          onChanged();
        }
      }
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      await load();
      setBusy(false);
      close();
    }
  }

  function start(item: Item, mode: Action['mode'], sources: Source[]) {
    setSelectedId('');
    setError('');
    setNotice('');
    setAction({ item, mode, sources, source: sources.length === 1 ? sources[0] : undefined });
  }

  const items = scan.status === 'ready' ? scan.items.filter((item) => kinds.includes(item.kind)) : [];
  const counts = new Map<Source['harness'], number>();
  const count = items.reduce((total, item) => {
    for (const entry of item.sources) counts.set(entry.harness, (counts.get(entry.harness) ?? 0) + 1);
    return total + item.sources.length;
  }, 0);
  useEffect(() => {
    if (scan.status === 'ready') onCount?.(count);
  }, [count, onCount, scan.status]);
  const filter = harness !== 'all' && counts.has(harness) ? harness : 'all';
  const source = action?.source;
  const retry = source && outcomes[source.source_id];

  return (
    <section aria-label="Found in your harnesses" className="space-y-4 border-t border-[var(--border-subtle)] pt-4">
      <h3 ref={listHeading} tabIndex={-1} className="sr-only">Found in your harnesses</h3>
      <p className="text-body-sm text-[var(--ink-secondary)]">Copy keeps the original. Move removes it after you confirm and Studio verifies the copy.</p>
      {notice ? <p role="status" className="text-body-sm text-[var(--ink)]">{notice}</p> : null}
      {error ? <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p> : null}
      {!action && scan.status === 'loading' ? <p role="status" className="text-body-sm text-[var(--ink-muted)]">Scanning harnesses…</p> : null}
      {!action && scan.status === 'error' ? (
        <div className="flex flex-wrap items-center gap-2">
          <p role="alert" className="text-body-sm text-[var(--danger)]">Could not scan harnesses. {scan.message}</p>
          <Button variant="quiet" size="sm" onClick={() => void load()}>Retry scan</Button>
        </div>
      ) : null}
      {!action && scan.status === 'ready' ? items.length === 0 ? (
        <p className="text-body-sm text-[var(--ink-muted)]">Nothing found in the harnesses on this machine.</p>
      ) : (
        <div className="flex flex-wrap gap-2" role="group" aria-label="Filter by harness">
          <Chip label={`All sources (${count})`} on={filter === 'all'} onClick={() => setHarness('all')} />
          {Array.from(counts.entries()).map(([id, total]) => (
            <Chip key={id} label={`${NAMES[id]} (${total})`} on={filter === id} onClick={() => setHarness(id)} />
          ))}
        </div>
      ) : null}
      <ul hidden={Boolean(action)} className="divide-y divide-[var(--border-subtle)]">
        {items.map((item) => {
          const sources = filter === 'all' ? item.sources : item.sources.filter((entry) => entry.harness === filter);
          if (!sources.length) return null;
          const copyable = sources.filter((entry) => entry.access === 'copyable' && !importedSources.includes(entry.source_id) && !outcomes[entry.source_id]);
          const movable = sources.filter((entry) => entry.confirmation && !outcomes[entry.source_id]);
          const partial = sources.filter((entry) => entry.confirmation && outcomes[entry.source_id]);
          const inStudio = sources.some((entry) => importedSources.includes(entry.source_id) || outcomes[entry.source_id]);
          return (
            <li key={item.sources[0].source_id} className="flex flex-wrap items-start gap-3 py-4">
              {item.kind === 'server' || item.kind === 'connector' ? <AppTile name={item.name} /> : null}
              <div className="min-w-0 flex-1 basis-48 space-y-1 break-words">
                <h4 tabIndex={-1} className="text-body font-semibold text-[var(--ink)]">{item.name}</h4>
                {item.description ? <p className="text-body-sm text-[var(--ink-secondary)]">{item.description}</p> : null}
                <ul aria-label={`Sources for ${item.name}`} className="space-y-1">
                  {sources.map((entry) => (
                    <li key={entry.source_id} className="text-label text-[var(--ink-muted)]">
                      <span className="break-all">{NAMES[entry.harness]}{entry.path ? ` · ${entry.path}` : ''}{entry.key ? ` · ${entry.key}` : ''}</span>
                      {entry.access === 'inherited' ? <div className="flex items-center gap-1"><Lock className="h-4 w-4" aria-hidden /> <span>Inherited</span> · {entry.reason || 'Native access is managed by the harness.'}</div> : null}
                      {entry.access === 'copyable' && !entry.confirmation ? <div>{entry.reason || 'Move is unavailable for this source.'}</div> : null}
                      {outcomes[entry.source_id] ? <div role="status" className="text-[var(--ink)]">Saved in Studio, original still present. {outcomes[entry.source_id].detail}</div> : null}
                    </li>
                  ))}
                </ul>
                {item.studio_matches.length > 0 && !inStudio ? <p className="text-label text-[var(--ink-muted)]">Possible Studio match</p> : null}
                {inStudio ? <p className="text-label text-[var(--ink-muted)]">Harness originals retain native access independently of Studio scope.</p> : null}
              </div>
              <div className="flex flex-wrap items-center gap-2" onClickCapture={(event) => {
                const button = (event.target as Element).closest('button');
                if (button) returnFocus.current = { button, heading: button.closest('li')?.querySelector('h4') ?? null };
              }}>
                {inStudio ? <span className="flex items-center gap-1 text-label text-[var(--ink)]"><Check className="h-4 w-4" aria-hidden /> In Studio</span> : null}
                {copyable.length ? <Button variant="quiet" size="sm" onClick={() => start(item, 'copy', copyable)}><Copy className="h-4 w-4" aria-hidden /> Copy<span className="sr-only"> {item.name}</span></Button> : null}
                {movable.length ? <Button variant="quiet" size="sm" onClick={() => start(item, 'move', movable)}>Move<span className="sr-only"> {item.name}</span></Button> : null}
                {partial.map((entry) => (
                  <Button key={entry.source_id} variant="quiet" size="sm" onClick={() => start(item, 'move', [entry])}>Retry move<span className="sr-only"> of {item.name} from {NAMES[entry.harness]}</span></Button>
                ))}
              </div>
            </li>
          );
        })}
      </ul>
      {action ? (
        <section aria-labelledby={titleId} className="space-y-4 border-t border-[var(--border-subtle)] pt-4">
          <h3 id={titleId} ref={reviewHeading} tabIndex={-1} className="text-heading font-semibold">{action.mode === 'copy' ? 'Copy' : retry ? 'Retry move of' : 'Move'} {action.item.name}</h3>
          {source ? (
            <div className="space-y-2 text-body">
              <p>{NAMES[source.harness]}</p>
              <p className="break-all text-mono-sm">{source.path}{source.key ? ` · ${source.key}` : ''}</p>
              <p>Initial Studio scope: {NAMES[source.harness]}.</p>
              {action.mode === 'move'
                ? <p>Studio will {retry ? 'verify its saved copy again' : 'verify its copy'} before removing this original. {NAMES[source.harness]} will lose native access from this source.</p>
                : <p>The original stays in the harness.</p>}
            </div>
          ) : (
            <fieldset className="space-y-2 text-body">
              <legend className="pb-2">Choose one source</legend>
              {action.sources.map((entry) => (
                <label key={entry.source_id} className="flex items-start gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
                  <input data-ds-raw="radio" className="mt-1 accent-[var(--accent)]" type="radio" name={titleId} value={entry.source_id} checked={selectedId === entry.source_id} onChange={() => setSelectedId(entry.source_id)} />
                  <span>{NAMES[entry.harness]}<span className="block break-all text-mono-sm text-[var(--ink-muted)]">{entry.path}{entry.key ? ` · ${entry.key}` : ''}</span></span>
                </label>
              ))}
            </fieldset>
          )}
          <div className="flex justify-end gap-2">
            <Button variant="quiet" disabled={busy} onClick={close}>Cancel</Button>
            <Button variant="accent" disabled={busy || (!source && !selectedId)} onClick={() => {
              if (source) { void run(action.item, action.mode, source); return; }
              const selected = action.sources.find((entry) => entry.source_id === selectedId);
              if (selected) setAction({ ...action, source: selected });
            }}>{source ? action.mode === 'copy' ? 'Confirm copy' : 'Confirm move' : 'Continue'}</Button>
          </div>
        </section>
      ) : null}
    </section>
  );
}

const DELIVERY: Record<Schema['AgentCapability']['delivery'], string> = {
  gateway_http: 'Via Studio gateway', gateway_stdio: 'Via Studio gateway', session_skills: 'Session skills', harness_install: 'Installed in harness',
  inherited: 'Inherited', builtin: 'Built in', omitted: 'Not delivered', uncertain: 'Uncertain',
};

/** Effective next-session capabilities in drawer order: allowed, available in Studio (one allow checkbox for both), not available, then folded inherited. */
export function AgentCapabilityList({ items, agentName, available = [], onAccess }: {
  items: Schema['AgentCapability'][];
  agentName?: string;
  available?: Schema['ConnectorCatalogEntry'][];
  onAccess?: (serverId: string, allow: boolean) => void;
}) {
  const check = (serverId: string, name: string, on: boolean) => onAccess ? (
    <input data-ds-raw="checkbox" type="checkbox" aria-label={`${name} for ${agentName}`} checked={on} onChange={() => onAccess(serverId, !on)} className="h-4 w-4 shrink-0 accent-[var(--accent-bright)]" />
  ) : null;
  const row = (allow: boolean) => (item: Schema['AgentCapability'], index: number) => (
    <li key={`${item.kind}:${item.name}:${item.delivery}:${index}`} className="px-3 py-2">
      <div className="flex items-center justify-between gap-2 text-body-sm text-[var(--ink)]">
        <span className="truncate">{item.name}</span>
        <span className="flex shrink-0 items-center gap-2 text-label text-[var(--ink-muted)]">{DELIVERY[item.delivery]}
          {allow && item.managed?.kind === 'server' ? check(item.managed.id, item.name, true) : null}
        </span>
      </div>
      {item.reason ? <p className="text-label text-[var(--ink-muted)]">{item.reason}</p> : null}
      {item.tools?.length ? <p className="text-mono-sm text-[var(--ink-muted)]">{item.tools.join(', ')}</p> : null}
    </li>
  );
  const allowed = items.filter((i) => (i.origin === 'managed' || i.origin === 'private') && i.delivery !== 'omitted');
  const offered = new Set(available.map((entry) => entry.server_id));
  const availableRows = [...new Map(available.map((entry) => [entry.server_id, entry.route === 'composio' ? { ...entry, name: 'Composio' } : entry])).values()];
  const omitted = items.filter((i) => i.delivery === 'omitted' && !offered.has(i.managed?.id));
  const shared = items.filter((i) => i.origin !== 'managed' && i.origin !== 'private' && i.delivery !== 'omitted');
  const list = (rows: typeof items, allow = false) => <ul className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)]">{rows.map(row(allow))}</ul>;
  return (
    <div className="space-y-3">
      <section className="space-y-2">
        <h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">{agentName ? `Allowed for ${agentName}` : 'Allowed'}</h3>
        {allowed.length ? list(allowed, true) : <p className="text-label text-[var(--ink-muted)]">None</p>}
      </section>
      {availableRows.length ? (
        <section className="space-y-2">
          <h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">Available in Studio</h3>
          <ul className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)]">
            {availableRows.map((entry) => (
              <li key={entry.id} className="flex items-center justify-between gap-2 px-3 py-2 text-body-sm text-[var(--ink)]">
                <span className="truncate">{entry.name}</span>{check(entry.server_id!, entry.name, false)}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {omitted.length ? <section className="space-y-2"><h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">Not available</h3>{list(omitted)}</section> : null}
      {shared.length ? (
        <details className="space-y-2">
          <summary className="cursor-pointer text-body-sm font-semibold text-[var(--ink-muted)]">Inherited · read-only ({shared.length})</summary>
          {list(shared)}
        </details>
      ) : null}
    </div>
  );
}

const SCOPE_HARNESSES = ['claude', 'codex', 'gemini', 'antigravity', 'pi'] as const;

function Chip({ on, label, onClick }: { on: boolean; label: string; onClick: () => void }) {
  return (
    <button data-ds-raw="toggle chip" type="button" aria-pressed={on} onClick={onClick}
      className={`rounded-ds-md border px-2 py-1 text-label ${on ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
      {label}
    </button>
  );
}

/** The one scope editor for a server or skill: harness selection, per-agent exceptions and, for servers, a tool subset per agent. */
export function ScopeEditor({ scope, agents, tools, toolsAllowed, onScope, onTools }: {
  scope?: Schema['CapabilityScope'];
  agents: Schema['Agent'][];
  tools?: string[];
  toolsAllowed?: Schema['McpServer']['tools_allowed'];
  onScope: (next: Schema['CapabilityScope']) => Promise<void>;
  onTools?: (agentId: string, next: string[] | 'all') => Promise<void>;
}) {
  const [toolsFor, setToolsFor] = useState<string>();
  const [error, setError] = useState('');
  const current = scope ?? { harnesses: 'all' as const, agents: {} };
  const harnesses: string[] = current.harnesses === 'all' ? [...SCOPE_HARNESSES] : current.harnesses;
  const save = (action: Promise<void>) => action.then(() => setError(''), (reason) => setError(errorText(reason)));
  const reaches = (a: Schema['Agent']) => {
    const override = current.agents[a.id!];
    return override ? override === 'include' : harnesses.includes(a.engine_id ?? '');
  };
  const toggleAgent = (a: Schema['Agent']) => {
    const byHarness = harnesses.includes(a.engine_id ?? '');
    const next = { ...current.agents };
    if (reaches(a) === byHarness) next[a.id!] = byHarness ? 'exclude' : 'include'; else delete next[a.id!];
    return save(onScope({ ...current, agents: next }));
  };
  const allowed = (id: string): string[] => {
    const entry = toolsAllowed?.[id];
    return Array.isArray(entry) ? entry : tools ?? [];
  };
  return (
    <div className="mt-3 space-y-3 border-t border-[var(--border-subtle)] pt-3">
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Available to agents on</div>
        <div className="flex flex-wrap gap-2">
          {SCOPE_HARNESSES.map((h) => (
            <Chip key={h} on={harnesses.includes(h)} label={NAMES[h]}
              onClick={() => void save(onScope({ ...current, harnesses: harnesses.includes(h) ? harnesses.filter((x) => x !== h) as Schema['CapabilityHarness'][] : [...harnesses, h] as Schema['CapabilityHarness'][] }))} />
          ))}
        </div>
      </div>
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Agents</div>
        <ul className="space-y-1">
          {agents.filter((a) => a.id && !a.archived).map((a) => (
            <li key={a.id} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <label className="flex cursor-pointer items-center gap-2 text-body text-[var(--ink)]">
                  <input data-ds-raw="checkbox" type="checkbox" checked={reaches(a)} onChange={() => void toggleAgent(a)} className="h-4 w-4 accent-[var(--accent-bright)]" />
                  {a.name}
                </label>
                {onTools && tools?.length && reaches(a) ? (
                  <button data-ds-raw="text link" type="button" onClick={() => setToolsFor(toolsFor === a.id ? undefined : a.id)} className="text-label text-[var(--accent)] hover:underline">
                    {allowed(a.id!).length === tools.length ? 'All tools' : `${allowed(a.id!).length} of ${tools.length} tools`}
                  </button>
                ) : null}
              </div>
              {onTools && tools && toolsFor === a.id ? (
                <div className="flex flex-wrap gap-2 pl-6">
                  {tools.map((t) => (
                    <Chip key={t} on={allowed(a.id!).includes(t)} label={t}
                      onClick={() => void save(onTools(a.id!, allowed(a.id!).includes(t) ? allowed(a.id!).filter((x) => x !== t) : [...allowed(a.id!), t]))} />
                  ))}
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      </div>
      {error ? <p role="alert" className="text-label text-[var(--danger)]">{error}</p> : null}
    </div>
  );
}
