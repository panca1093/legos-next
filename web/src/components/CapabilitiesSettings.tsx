import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Check, Copy, Lock } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';
import { copyCapability, errorText, moveCapability, sameToolPolicy, scopeGrantsAgent, toolPolicyConflict, type Client, type Schema, type ToolPolicy } from '../lib/client';
import { AppTile } from './ConnectorSteps';

type Item = Schema['HarnessFoundItem'];
type Source = Schema['HarnessFoundSource'];
type Outcome = { detail?: string };
export type SourceScan = {
  status: 'loading' | 'ready' | 'error';
  comparisons?: Schema['HarnessComparison'][];
  failed?: boolean;
  items: Item[];
  observed: Map<string, Source>;
  lastSuccessfulAt?: string;
  message?: string;
};
type ScanMode = 'discovery' | 'sources' | 'idle';
type Action = { item: Item; mode: 'copy' | 'move'; sources: Source[]; source?: Source };

function includeUnobserved(items: Item[], previous: Item[], observed: ReadonlyMap<string, Source>, comparisons: Schema['HarnessComparison'][] = []): Item[] {
  const gone = new Set(comparisons.flatMap(({ source }) => source?.status === 'missing' ? [source.source_id] : []));
  const result = items.map((item) => ({ ...item, sources: [...item.sources] }));
  const currentGroups = new Map(result.flatMap((item) => item.sources.map((source) => [source.source_id, item] as const)));
  for (const item of previous) {
    const sources = item.sources.filter((source) => !observed.has(source.source_id) && !gone.has(source.source_id));
    if (!sources.length) continue;
    const group = item.sources.map((source) => currentGroups.get(source.source_id)).find((current) => current?.name === item.name);
    if (group) group.sources.push(...sources);
    else result.push({ ...item, sources });
  }
  return result;
}

export const HARNESS_NAMES: Record<Schema['CapabilityHarness'], string> = {
  claude: 'Claude', codex: 'Codex', gemini: 'Gemini', antigravity: 'Antigravity', pi: 'pi', opencode: 'OpenCode', kimi: 'Kimi', copilot: 'Copilot',
};

export function FoundInHarnesses({
  api, kinds, refresh, mode = 'discovery', connected, onChanged, importedSources = [], onCount, onSources, onScan,
}: {
  api: Client;
  kinds: Item['kind'][];
  refresh: number;
  mode?: ScanMode;
  connected: boolean;
  onChanged: () => void;
  importedSources?: readonly string[];
  onCount?: (count: number) => void;
  onSources?: (sources: Source[], status?: Schema['DiscoveryObservation']['status']) => void;
  onScan?: (scan: SourceScan) => void;
}) {
  const titleId = useId();
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const listHeading = useRef<HTMLHeadingElement>(null);
  const returnFocus = useRef<{ button: HTMLElement; heading: HTMLElement | null }>(null);
  const scanId = useRef(0);
  const trigger = useRef<{ api: Client; mode: ScanMode; refresh: number; connected: boolean }>(null);
  const [scan, setScan] = useState<SourceScan>({ status: 'loading', items: [], observed: new Map() });
  const [harness, setHarness] = useState<Source['harness'] | 'all'>('all');
  const [outcomes, setOutcomes] = useState<Record<string, Outcome>>({});
  const [action, setAction] = useState<Action>();
  const [selectedId, setSelectedId] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const load = useCallback(async () => {
    if (trigger.current?.api !== api) return;
    const id = ++scanId.current;
    setScan((previous) => ({ ...previous, status: 'loading' }));
    try {
      const { data } = await api.request<Schema['HarnessDiscovery']>('/harness/found');
      if (id !== scanId.current) return;
      const { observation, items, comparisons } = data;
      const sources = observation?.status === 'unavailable' ? [] : items.flatMap((item) => item.sources);
      const observed = new Map(sources.map((source) => [source.source_id, source]));
      if (observation?.status === 'unavailable') {
        setScan((previous) => ({ ...previous, status: 'error', observed, comparisons, failed: false, message: undefined }));
      } else if (observation?.status === 'partial') {
        setScan((previous) => ({
          ...previous, status: 'error', observed, comparisons, failed: false, items: includeUnobserved(items, previous.items, observed, comparisons),
          message: 'Some sources could not be read.',
        }));
      } else {
        setScan({ status: 'ready', items, observed, comparisons, lastSuccessfulAt: observation?.observed_at ?? new Date().toISOString() });
      }
      onSources?.(sources, observation?.status);
    } catch (reason) {
      if (id !== scanId.current) return;
      setScan((previous) => ({ ...previous, status: 'error', observed: new Map(), comparisons: undefined, failed: true, message: errorText(reason) }));
      onSources?.([], 'unavailable');
    }
  }, [api, onSources]);

  useEffect(() => onScan?.(scan), [onScan, scan]);

  useEffect(() => () => {
    trigger.current = null;
    ++scanId.current;
  }, []);

  useEffect(() => {
    const previous = trigger.current;
    if (mode === 'idle') {
      trigger.current = null;
      ++scanId.current;
      return;
    }
    trigger.current = { api, mode, refresh, connected };
    if (!previous || previous.api !== api || previous.mode !== mode
      || previous.refresh !== refresh || (connected && !previous.connected)) {
      void load();
    }
  }, [api, connected, load, mode, refresh]);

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
        setNotice(`Copied ${item.name} to Studio. The original stays in ${HARNESS_NAMES[source.harness]}.`);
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
          if (result.kind === 'moved') setNotice(`Moved ${item.name} to Studio. ${HARNESS_NAMES[source.harness]} no longer has the original.`);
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

  const items = scan.items.filter((item) => kinds.includes(item.kind));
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

  function canTransfer(mode: Action['mode'], sourceId: string) {
    const current = scan.observed.get(sourceId);
    return mode === 'copy' ? current?.access === 'copyable' : Boolean(current?.confirmation);
  }

  return (
    <section aria-label="Found in your harnesses" className="space-y-4 border-t border-[var(--border-subtle)] pt-4">
      <h3 ref={listHeading} tabIndex={-1} className="sr-only">Found in your harnesses</h3>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-body-sm text-[var(--ink-secondary)]">Copy keeps the original. Move removes it after you confirm and Studio verifies the copy.</p>
        <Button variant="quiet" size="sm" onClick={() => void load()}>{scan.status === 'error' ? 'Retry scan' : 'Refresh scan'}</Button>
      </div>
      {notice ? <p role="status" className="text-body-sm text-[var(--ink)]">{notice}</p> : null}
      {error ? <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p> : null}
      {scan.status === 'loading' ? <p role="status" className="text-body-sm text-[var(--ink-muted)]">Scanning harnesses…</p> : null}
      {scan.status === 'error' ? (
        <div className="space-y-1">
          <p role="alert" className="text-body-sm text-[var(--danger)]">Could not scan harnesses. {scan.message}</p>
          {scan.lastSuccessfulAt && <p className="text-body-sm text-[var(--ink-muted)]">
            Last successful scan: <time dateTime={scan.lastSuccessfulAt}>{new Date(scan.lastSuccessfulAt).toLocaleString()}</time>
          </p>}
        </div>
      ) : null}
      {!action && scan.status === 'ready' && items.length === 0 && (
        <p className="text-body-sm text-[var(--ink-muted)]">Nothing found in the harnesses on this machine.</p>
      )}
      {!action && items.length > 0 ? (
        <div className="flex flex-wrap gap-2" role="group" aria-label="Filter by harness">
          <Chip label={`All sources (${count})`} on={filter === 'all'} onClick={() => setHarness('all')} />
          {Array.from(counts.entries()).map(([id, total]) => (
            <Chip key={id} label={`${HARNESS_NAMES[id]} (${total})`} on={filter === id} onClick={() => setHarness(id)} />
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
          const currentCopies = copyable.filter((entry) => canTransfer('copy', entry.source_id));
          const currentMoves = movable.filter((entry) => canTransfer('move', entry.source_id));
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
                      <span className="break-all">{HARNESS_NAMES[entry.harness]}{entry.path ? ` · ${entry.path}` : ''}{entry.key ? ` · ${entry.key}` : ''}</span>
                      {!scan.observed.has(entry.source_id) && <div>Source unavailable in the latest scan.</div>}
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
                {copyable.length ? <Button variant="quiet" size="sm" disabled={!currentCopies.length} onClick={() => start(item, 'copy', currentCopies)}><Copy className="h-4 w-4" aria-hidden /> Copy<span className="sr-only"> {item.name}</span></Button> : null}
                {movable.length ? <Button variant="quiet" size="sm" disabled={!currentMoves.length} onClick={() => start(item, 'move', currentMoves)}>Move<span className="sr-only"> {item.name}</span></Button> : null}
                {partial.map((entry) => (
                  <Button key={entry.source_id} variant="quiet" size="sm" disabled={!canTransfer('move', entry.source_id)} onClick={() => start(item, 'move', [entry])}>Retry move<span className="sr-only"> of {item.name} from {HARNESS_NAMES[entry.harness]}</span></Button>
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
              <p>{HARNESS_NAMES[source.harness]}</p>
              <p className="break-all text-mono-sm">{source.path}{source.key ? ` · ${source.key}` : ''}</p>
              <p>Initial Studio scope: {HARNESS_NAMES[source.harness]}.</p>
              {action.mode === 'move'
                ? <p>Studio will {retry ? 'verify its saved copy again' : 'verify its copy'} before removing this original. {HARNESS_NAMES[source.harness]} will lose native access from this source.</p>
                : <p>The original stays in the harness.</p>}
            </div>
          ) : (
            <fieldset className="space-y-2 text-body">
              <legend className="pb-2">Choose one source</legend>
              {action.sources.map((entry) => (
                <label key={entry.source_id} className="settings-toggle-row flex items-start gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
                  <input data-ds-raw="radio" className="settings-checkbox mt-1 shrink-0" type="radio" name={titleId} value={entry.source_id} disabled={!canTransfer(action.mode, entry.source_id)} checked={selectedId === entry.source_id} onChange={() => setSelectedId(entry.source_id)} />
                  <span>{HARNESS_NAMES[entry.harness]}<span className="block break-all text-mono-sm text-[var(--ink-muted)]">{entry.path}{entry.key ? ` · ${entry.key}` : ''}</span></span>
                </label>
              ))}
            </fieldset>
          )}
          <div className="flex justify-end gap-2">
            <Button variant="quiet" disabled={busy} onClick={close}>Cancel</Button>
            <Button variant="accent" disabled={busy || !canTransfer(action.mode, source?.source_id ?? selectedId)} onClick={() => {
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

export const DELIVERY: Record<Schema['AgentCapability']['delivery'], string> = {
  gateway_http: 'Via Studio gateway', gateway_stdio: 'Via Studio gateway', session_skills: 'Session skills', harness_install: 'Harness installation',
  inherited: 'Inherited', builtin: 'Built in', omitted: 'Not delivered', uncertain: 'Uncertain',
};

type Report = Partial<Pick<Schema['AgentCapabilities'], 'harness' | 'native_observation' | 'items'>>;

export function originalLine(harness: Schema['CapabilityHarness'] | undefined, status?: Schema['SourceObservation']['status']) {
  if (!harness || !status || status === 'unavailable') return 'Native access unknown';
  return status === 'observed' ? `${HARNESS_NAMES[harness]} original detected · access may be broader`
    : `${HARNESS_NAMES[harness]} original not found in the latest scan`;
}

export function nativeEvidence({ harness, native_observation: scan, items = [] }: Report,
  resource: Schema['ManagedCapabilityRef'], name: string, original?: Schema['SourceObservation']) {
  const possible = items.some((item) => item.origin === 'native' && item.kind === resource.kind
    && item.source_observation?.confidence === 'possible'
    && (resource.kind === 'server' ? item.name.toLowerCase() === name.toLowerCase()
      : item.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') === resource.id));
  const lines = original ? [originalLine(harness, original.status)] : [];
  if (harness && possible) lines.push(`Possible ${HARNESS_NAMES[harness]} source · same name, not verified as the original`);
  if (!original) {
    if (!harness || scan?.status !== 'complete') lines.push('Native access unknown');
    else if (!possible) lines.push(`No ${HARNESS_NAMES[harness]} native source found`);
  }
  return lines;
}

export function installLine(state: Schema['CapabilityInstallation'] | Schema['HarnessState'] | undefined, kind: 'server' | 'skill') {
  if (!state || !(state.enabled || state.status === 'drift')) return undefined;
  const health = !state.enabled ? 'Cleanup pending' : state.status === 'synced' ? 'Installation synced'
    : state.status === 'drift' ? 'Installation drift' : state.status === 'missing' ? 'Installation missing'
      : state.status === 'unsupported' ? 'Installation unsupported' : 'Installation status unavailable';
  return [`${HARNESS_NAMES[state.harness]} ${kind === 'skill' ? 'shared skill directory' : 'shared proxy'}`, health,
    'reason' in state && state.reason].filter(Boolean).join(' · ');
}

type Comparison = Schema['HarnessComparison'];
const ORIGINAL_STATE: Record<Comparison['original'], string> = {
  unchanged: 'Unchanged since import', changed: 'Changed since import', missing: 'Missing from the latest scan',
  unavailable: 'Could not be read', unknown: 'Unknown',
};
const STUDIO_STATE: Record<Comparison['studio'], string> = {
  unchanged: 'Unchanged since import', changed: 'Changed since import', unavailable: 'Could not be read', unknown: 'Unknown',
};

function comparisonText({ original, studio }: Pick<Comparison, 'original' | 'studio'>, moved: boolean) {
  const studioNote = studio === 'changed' ? ' The Studio copy changed; its edits stay independent.' : '';
  if (original === 'changed') return studio === 'changed'
    ? { line: 'Conflict: the original and the Studio copy both changed. Both versions are kept.', review: 'Review conflict' }
    : { line: `The original changed since import.${studio === 'unchanged' ? '' : ' The Studio copy could not be compared.'}`, review: 'Review source changes' };
  const line = original === 'missing'
    ? (moved ? `Moved to Studio. Studio removed the original itself.${studioNote}` : `The original source is missing. The Studio copy is kept.${studioNote}`)
    : original === 'unchanged'
      ? studio === 'unchanged' ? 'No changes since import.' : studio === 'changed' ? studioNote.trim() : 'Comparison unavailable for the Studio copy.'
      : `Comparison ${original}.${studioNote}`;
  return { line, review: studio === 'changed' ? 'Review Studio changes' : undefined };
}

export function SourceComparison({ resource, name, provenance, scan, onRefresh }: {
  resource: Schema['ManagedCapabilityRef'];
  name: string;
  provenance?: Schema['CapabilityProvenance'];
  scan?: SourceScan;
  onRefresh: () => void;
}) {
  const [review, setReview] = useState<{ sourceId?: string; opened: string }>();
  const title = useRef<HTMLHeadingElement>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const trigger = useRef<HTMLElement>(null);
  const titleId = useId();
  const reviewId = useId();
  useEffect(() => { if (review) reviewHeading.current?.focus(); }, [review]);

  const found = scan?.comparisons?.filter((row) => row.managed.kind === resource.kind && row.managed.id === resource.id) ?? [];
  if (!provenance && !found.length) return null;
  const rows = (found.length ? found : [{ managed: resource, original: 'unknown', studio: 'unknown' } satisfies Comparison])
    .map((row: Comparison) => {
      const sourceId = row.source?.source_id ?? provenance?.source_id;
      const recorded = sourceId === provenance?.source_id ? provenance : undefined;
      const known = sourceId ? scan?.observed.get(sourceId) : undefined;
      const harness = row.source?.harness ?? recorded?.harness;
      const path = recorded?.path ?? known?.path;
      const key = recorded?.key || known?.key;
      const { original, studio } = scan?.failed ? { original: 'unavailable' as const, studio: 'unavailable' as const } : row;
      return {
        sourceId, original, studio, observedAt: row.source?.observed_at, path, key,
        label: [harness && HARNESS_NAMES[harness], path ?? (sourceId && `Source ${sourceId.slice(0, 12)}`), key].filter(Boolean).join(' · '),
        ...comparisonText({ original, studio }, recorded?.action === 'move'),
      };
    });
  const reviewed = review && (rows.find((row) => row.sourceId === review.sourceId) ?? rows[0]);
  const checking = !scan || (scan.status === 'loading' && !scan.comparisons);

  function close() {
    setReview(undefined);
    requestAnimationFrame(() => (trigger.current?.isConnected ? trigger.current : title.current)?.focus());
  }

  return (
    <section aria-labelledby={titleId} className="space-y-3 rounded-ds-md border border-[var(--border-subtle)] p-4 text-body-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 id={titleId} ref={title} tabIndex={-1} className="text-body font-semibold">Changes since import</h4>
        <Button variant="quiet" size="sm" onClick={onRefresh}>{scan?.status === 'error' ? 'Retry scan' : 'Refresh scan'}</Button>
      </div>
      {scan?.status === 'loading' ? <p role="status" className="text-[var(--ink-muted)]">Checking for changes…</p> : null}
      {scan?.status === 'error' ? <p className="text-[var(--ink-muted)]">
        {scan.failed ? 'The latest scan failed.' : 'The latest scan was incomplete.'}
        {scan.lastSuccessfulAt && <> Last successful scan: <time dateTime={scan.lastSuccessfulAt}>{new Date(scan.lastSuccessfulAt).toLocaleString()}</time></>}
      </p> : null}
      {checking ? null : <ul className="space-y-2">
        {rows.map((row, index) => <li key={row.sourceId ?? index} className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0 flex-1 basis-48">
            <p className={row.review ? 'text-[var(--ink)]' : 'text-[var(--ink-secondary)]'}>{row.line}</p>
            {row.label ? <p className="break-all text-label text-[var(--ink-muted)]">{row.label}</p> : null}
          </div>
          {row.review ? <Button variant="quiet" size="sm" onClick={(event?: React.MouseEvent<HTMLButtonElement>) => {
            trigger.current = event?.currentTarget ?? null;
            setReview({ sourceId: row.sourceId, opened: `${row.original}/${row.studio}` });
          }}>{row.review}</Button> : null}
        </li>)}
      </ul>}
      {review && reviewed ? (
        <section aria-labelledby={reviewId} className="space-y-2 border-t border-[var(--border-subtle)] pt-3" onKeyDown={(event) => {
          if (event.key !== 'Escape') return;
          event.stopPropagation();
          close();
        }}>
          <h5 id={reviewId} ref={reviewHeading} tabIndex={-1} className="break-words text-body font-semibold">Source comparison for {name}</h5>
          {review.opened !== `${reviewed.original}/${reviewed.studio}`
            ? <p role="status" className="text-[var(--warn)]">A newer scan changed this comparison. The status below replaces what you opened.</p> : null}
          <p>{reviewed.line}</p>
          <dl className="space-y-1 break-all">
            {([
              ['Original', ORIGINAL_STATE[reviewed.original]],
              ['Studio copy', `${STUDIO_STATE[reviewed.studio]} · ${name} (${resource.kind} ${resource.id})`],
              ['Source', reviewed.label || 'Unknown'],
              ['Observed', reviewed.observedAt ? new Date(reviewed.observedAt).toLocaleString() : 'Unknown'],
            ] as const).map(([term, value]) => <div key={term}>
              <dt className="text-label text-[var(--ink-muted)]">{term}</dt><dd>{value}</dd>
            </div>)}
          </dl>
          <p className="text-label text-[var(--ink-muted)]">This review is read-only. Refresh scan reads both sides again without copying or removing anything.</p>
          <div className="flex justify-end"><Button variant="quiet" size="sm" onClick={close}>Close</Button></div>
        </section>
      ) : null}
    </section>
  );
}

const CONFIDENCE = { verified: 'Verified original', possible: 'Possible match', unmatched: 'Unmatched' };

export function NativeSources({ items }: { items: Schema['AgentCapability'][] }) {
  if (!items.length) return null;
  return <details>
    <summary className="cursor-pointer text-body-sm font-semibold text-[var(--ink-muted)]">Native sources ({items.length})</summary>
    <p className="pt-2 text-label text-[var(--ink-muted)]">Found in the harness. Studio cannot confirm that the harness loads them.</p>
    <ul className="space-y-1 pt-2">
      {items.map((item, index) => <li key={item.source_id ?? index} className="break-words text-body-sm text-[var(--ink-muted)]">
        {item.name} · {item.delivery === 'inherited' ? 'Inherited' : 'Detected'}
        {item.source_observation?.confidence && ` · ${CONFIDENCE[item.source_observation.confidence]}`}
      </li>)}
    </ul>
  </details>;
}

export function AgentCapabilityList({ report, agentName, available = [], onAccess, onRetry }: {
  report?: Report;
  onRetry?: () => void;
  agentName?: string;
  available?: Schema['ConnectorCatalogEntry'][];
  onAccess?: (serverId: string, allow: boolean) => void;
}) {
  const items = report?.items ?? [];
  const scan = report?.native_observation?.status;
  const harness = report?.harness;
  const row = (item: Schema['AgentCapability'], index: number) => (
    <li key={`${item.kind}:${item.managed?.id ?? item.source_id ?? item.name}:${item.delivery}:${index}`} className="space-y-1 px-3 py-2">
      <div className="flex items-center justify-between gap-2 text-body-sm text-[var(--ink)]">
        <span className="truncate">{item.name}</span>
        <span className="text-label text-[var(--ink-muted)]">{DELIVERY[item.delivery]}</span>
      </div>
      {item.reason ? <p className="text-label text-[var(--ink-muted)]">{item.reason}</p> : null}
      {item.tools ? <p className="text-mono-sm text-[var(--ink-muted)]">{item.tools.length ? item.tools.join(', ') : 'No tools via Studio'}</p> : null}
      {item.managed && [installLine(item.installation, item.managed.kind), ...nativeEvidence(report!, item.managed, item.name, item.source_observation)]
        .map((line) => line && <p key={line} className="text-label text-[var(--ink-muted)]">{line}</p>)}
      {item.delivery === 'harness_install' ? <p className="text-label text-[var(--ink-muted)]">{item.kind === 'server' ? 'Shared proxy access follows harness configuration.' : 'Skill loading depends on the harness.'}</p> : null}
      <div className="flex flex-wrap gap-2">
        {onAccess && item.origin === 'managed' && item.delivery !== 'omitted' && item.managed?.kind === 'server'
          ? <Button size="sm" variant="quiet" onClick={() => onAccess(item.managed!.id, false)}>Exclude {item.name} from Studio sessions</Button> : null}
      </div>
    </li>
  );
  const studio = items.filter((item) => (item.origin === 'managed' || item.origin === 'private') && item.delivery !== 'harness_install');
  const installs = items.filter((item) => item.delivery === 'harness_install' && item.origin !== 'native');
  const native = items.filter((item) => item.origin === 'native');
  const builtin = items.filter((item) => item.origin === 'builtin');
  const availableRows = [...new Map(available.map((entry) => [entry.server_id, entry.route === 'composio' ? { ...entry, name: 'Composio' } : entry])).values()];
  const list = (rows: typeof items) => <ul className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)]">{rows.map(row)}</ul>;
  return (
    <div className="space-y-3">
      <section className="space-y-2">
        <h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">{agentName ? `Next session for ${agentName}` : 'Next session'}</h3>
        {studio.length ? list(studio) : <p className="text-label text-[var(--ink-muted)]">No Studio resources reported</p>}
      </section>
      {availableRows.length ? (
        <section className="space-y-2">
          <h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">Available in Studio</h3>
          <ul className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)]">
            {availableRows.map((entry) => (
              <li key={entry.id} className="flex items-center justify-between gap-2 px-3 py-2 text-body-sm text-[var(--ink)]">
                <span className="truncate">{entry.name}</span>
                {onAccess && entry.server_id ? <Button size="sm" variant="quiet" onClick={() => onAccess(entry.server_id!, true)}>Allow</Button> : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {installs.length ? <section className="space-y-2"><h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">Harness installations</h3>{list(installs)}</section> : null}
      <NativeSources items={native} />
      {!(harness && scan === 'complete') ? <div className="flex flex-wrap items-center gap-2">
        <p className="text-label text-[var(--ink-muted)]">Native access unknown{native.length ? ' for other sources' : ''}</p>
        {onRetry && (scan === 'partial' || scan === 'unavailable') ? <Button size="sm" variant="quiet" onClick={onRetry}>Retry native scan</Button> : null}
      </div> : !native.length ? <p className="text-label text-[var(--ink-muted)]">No {HARNESS_NAMES[harness]} native sources found</p> : null}
      {builtin.length ? <details className="space-y-2"><summary className="cursor-pointer text-body-sm font-semibold text-[var(--ink-muted)]">Built-in tools</summary>{list(builtin)}</details> : null}
    </div>
  );
}

function Chip({ on, label, onClick }: { on: boolean; label: string; onClick: () => void }) {
  return (
    <button data-ds-raw="toggle chip" type="button" aria-pressed={on} onClick={onClick}
      className={`rounded-ds-md border px-2 py-1 text-label ${on ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
      {label}
    </button>
  );
}

const SCOPE_HARNESSES = Object.keys(HARNESS_NAMES) as Schema['CapabilityHarness'][];
const policyField = 'rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-1 text-body-sm text-[var(--ink)]';

export type AgentLink = {
  initialAgentId?: string;
  onViewAgent: (agent: Schema['Agent'], trigger: HTMLElement) => void;
};

export function ScopeEditor({ initialAgentId, onViewAgent, scope, agents, tools, toolsAllowed, onScope, onTools, disabled, installStates }: AgentLink & {
  scope?: Schema['CapabilityScope'];
  agents: Schema['Agent'][];
  tools?: string[];
  toolsAllowed?: Schema['McpServer']['tools_allowed'];
  onScope: (next: Schema['CapabilityScope']) => Promise<void>;
  onTools?: (agentId: string, next: ToolPolicy, reviewed: ToolPolicy | undefined) => Promise<void>;
  disabled?: boolean;
  installStates?: Schema['HarnessState'][];
}) {
  const selectedRow = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (initialAgentId) requestAnimationFrame(() => selectedRow.current?.querySelector('select')?.focus());
  }, [initialAgentId]);
  const [draft, setDraft] = useState<{ id: string; tools: string[]; original: ToolPolicy | undefined }>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const current = scope ?? { harnesses: 'all' as const, agents: {} };
  const harnesses = current.harnesses === 'all' ? SCOPE_HARNESSES : current.harnesses;
  const conflict = draft && !sameToolPolicy(draft.original, toolsAllowed?.[draft.id]);

  function editTools(id: string, tools: string[], original: ToolPolicy | undefined) {
    setError('');
    setDraft({ id, tools, original });
  }

  async function save(action: () => Promise<void>) {
    setSaving(true);
    setError('');
    try {
      await action();
      setDraft(undefined);
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  }

  return (
    <fieldset disabled={saving} aria-label="Agent access" className="space-y-3">
      <p className="text-body-sm text-[var(--ink-secondary)]">{onTools ? 'Studio tool grants apply through the session gateway. Shared proxies and native sources follow harness configuration.' : 'Studio assignments and harness installations are managed separately.'} Next-session delivery depends on the harness and resource state.</p>
      <fieldset className="space-y-2">
        <legend className="text-body font-semibold">Default harness scope</legend>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          {SCOPE_HARNESSES.map((harness) => (
            <label className="settings-toggle-row flex items-center gap-2 text-body-sm" key={harness}>
              <input data-ds-raw="checkbox" type="checkbox" className="settings-checkbox shrink-0" checked={harnesses.includes(harness)} onChange={(event) => {
                const next = event.target.checked ? [...harnesses, harness] : harnesses.filter((item) => item !== harness);
                void save(() => onScope({ ...current, harnesses: next.length === SCOPE_HARNESSES.length ? 'all' : next }));
              }} />
              {HARNESS_NAMES[harness]}
            </label>
          ))}
        </div>
      </fieldset>
      {agents.filter((agent) => agent.id && !agent.archived).map((agent) => {
        const id = agent.id!;
        const harness = (agent.engine_id ?? '').replace(/^eng_/, '') as Schema['CapabilityHarness'];
        const granted = scopeGrantsAgent(current, agent);
        const policy = toolsAllowed?.[id];
        const selected = Array.isArray(policy) ? policy : undefined;
        const mode = selected ? selected.length ? 'some' : 'none' : 'all';
        const editing = draft?.id === id;
        const stale = editing && conflict;
        const shared = onTools && installStates?.find((state) => state.harness === harness && (state.enabled || state.status === 'drift'));
        const summary = !granted ? 'Excluded from Studio sessions' : disabled ? 'Studio grant saved · resource paused'
          : !onTools ? 'Allowed in Studio' : mode === 'all' ? 'All tools via Studio'
            : mode === 'none' ? 'No tools via Studio' : `${selected!.length} selected ${selected!.length === 1 ? 'tool' : 'tools'} via Studio`;
        return (
          <div key={id} ref={initialAgentId === id ? selectedRow : undefined}
            className={initialAgentId === id ? 'space-y-2 rounded-ds-md bg-[var(--accent-tint)] p-3' : 'space-y-2 border-t border-[var(--border-subtle)] pt-3'}>
            {shared ? <p className="text-body-sm text-[var(--warn)]">{HARNESS_NAMES[harness]} shared proxy · {shared.status === 'synced' ? 'installation synced' : shared.enabled ? 'installation enabled' : 'cleanup pending'}</p> : null}
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-body font-semibold">{agent.name}{HARNESS_NAMES[harness] ? ` · ${HARNESS_NAMES[harness]}` : ''}</span>
              <Button size="sm" variant="quiet" onClick={(event?: React.MouseEvent<HTMLButtonElement>) => {
                if (event) onViewAgent(agent, event.currentTarget);
              }}>View {agent.name}’s tools</Button>
              <select className={policyField} aria-label={`Studio grant for ${agent.name}`} value={current.agents[id] ?? 'default'} onChange={(event) => {
                const next = { ...current.agents };
                const grant = event.target.value;
                if (grant === 'include' || grant === 'exclude') next[id] = grant;
                else delete next[id];
                void save(() => onScope({ ...current, agents: next }));
              }}>
                <option value="default">Restore default</option>
                <option value="include">Allow</option>
                <option value="exclude">Exclude</option>
              </select>
            </div>
            <p className="text-body-sm text-[var(--ink-secondary)]">{summary}</p>
            {selected?.length ? <p className="text-mono-sm text-[var(--ink-muted)]">{selected.join(', ')}</p> : null}
            {onTools && granted ? (
              <div className="space-y-2">
                <div className="flex flex-wrap gap-2">
                  <select className={policyField} aria-label={`Tools for ${agent.name}`} disabled={stale} value={editing ? 'some' : mode} onChange={(event) => {
                    const mode = event.target.value;
                    if (mode === 'some') editTools(id, selected?.length ? selected : tools ?? [], policy);
                    else void save(() => onTools(id, mode === 'all' ? 'all' : [], editing ? draft.original : policy));
                  }}>
                    <option value="all">All tools</option>
                    <option value="some" disabled={!tools?.length && !selected?.length}>Choose tools</option>
                    <option value="none">No tools</option>
                  </select>
                  {mode === 'some' && !editing ? <Button size="sm" variant="quiet" onClick={() => editTools(id, selected!, policy)}>Edit tools</Button> : null}
                </div>
                {editing ? (
                  <div className="space-y-2">
                    <div className="flex flex-wrap gap-2">
                      {[...new Set([...(tools ?? []), ...draft.tools, ...(selected ?? [])])].map((tool) => (
                        <label key={tool} className="settings-toggle-row flex items-center gap-2 text-body-sm">
                          <input data-ds-raw="checkbox" type="checkbox" className="settings-checkbox shrink-0" checked={draft.tools.includes(tool)} onChange={(event) => setDraft({ ...draft, tools: event.target.checked ? [...draft.tools, tool] : draft.tools.filter((item) => item !== tool) })} />
                          {tool}
                        </label>
                      ))}
                    </div>
                    {stale ? <p role="alert" className="text-label text-[var(--danger)]">{toolPolicyConflict}</p> : null}
                    <div className="flex gap-2">
                      <Button size="sm" variant="quiet" onClick={() => { setDraft(undefined); setError(''); }}>Cancel</Button>
                      <Button size="sm" variant="accent" disabled={stale} onClick={() => void save(() => onTools(id, draft.tools, draft.original))}>Save tools</Button>
                    </div>
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>
        );
      })}
      {error && !(conflict && error === toolPolicyConflict) ? <p role="alert" className="text-label text-[var(--danger)]">{error}</p> : null}
    </fieldset>
  );
}
