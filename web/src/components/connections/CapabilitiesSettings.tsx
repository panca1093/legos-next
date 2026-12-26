import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { BookOpen, Check, ChevronDown, Laptop, Lock, Plus } from 'lucide-react';
import { Button, IconButton, Switch } from 'virtual:legos-design-system';
import { copyCapability, errorText, moveCapability, sameToolPolicy, scopeGrantsAgent, toolPolicyConflict, type Client, type Schema, type ToolPolicy } from '../../lib/client';
import { AppTile } from './ConnectorSteps';
import { HarnessIcon } from '../agents/HarnessModelPicker';
import { EmptyState, Reveal, SettingsRow, SettingsTile } from '../ui/SettingsControls';

type Item = Schema['HarnessFoundItem'];
type Source = Schema['HarnessFoundSource'];
type Outcome = { conflict?: string };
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
type Adding = { source: Source; keep: boolean; open: boolean };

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

const fileName = (path?: string) => path?.split(/[\\/]/).pop();
const rootName = (path?: string) => path?.split(/[\\/]/).slice(0, -1).filter((part) => part.startsWith('.')).at(-1) ?? path?.split(/[\\/]/).at(-2);
/** Tells copies in one harness apart without showing a local path: by file name, else by the folder that holds them. */
function sourceName(source: Source, siblings: Source[]) {
  const name = HARNESS_NAMES[source.harness];
  const others = siblings.filter((other) => other !== source && other.harness === source.harness);
  if (!others.length || !source.path) return name;
  return `${name} · ${others.some((other) => fileName(other.path) === fileName(source.path)) ? rootName(source.path) : fileName(source.path)}`;
}

const pill = 'flex items-center gap-1 rounded-ds-pill border px-3 py-1 text-label font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]';
const pillState = (on: boolean) => on ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]';
const card = 'divide-y divide-[var(--border-subtle)]';

export function FoundInHarnesses({
  api, kinds, refresh, mode = 'discovery', connected, remote, onChanged, importedSources = [], onSources, onScan,
}: {
  api: Client;
  kinds: Item['kind'][];
  refresh: number;
  mode?: ScanMode;
  connected: boolean;
  remote?: boolean;
  onChanged: () => void;
  importedSources?: readonly string[];
  onSources?: (sources: Source[], status?: Schema['DiscoveryObservation']['status']) => void;
  onScan?: (scan: SourceScan) => void;
}) {
  const listHeading = useRef<HTMLHeadingElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const returnFocus = useRef<{ button: HTMLButtonElement; heading: HTMLElement | null }>(null);
  const scanId = useRef(0);
  const trigger = useRef<{ api: Client; mode: ScanMode; refresh: number; connected: boolean }>(null);
  const [scan, setScan] = useState<SourceScan>({ status: 'loading', items: [], observed: new Map() });
  const [harness, setHarness] = useState<Source['harness'] | 'all'>('all');
  const [outcomes, setOutcomes] = useState<Record<string, Outcome>>({});
  const [adding, setAdding] = useState<Adding>();
  const [showReadOnly, setShowReadOnly] = useState(false);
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

  const openId = adding?.open ? adding.source.source_id : undefined;
  useEffect(() => {
    if (openId) panel.current?.querySelector<HTMLElement>('button, [role="switch"]')?.focus();
  }, [openId]);

  function close() {
    setAdding((current) => current && { ...current, open: false });
    requestAnimationFrame(() => {
      const target = returnFocus.current;
      returnFocus.current = null;
      if (target?.button.isConnected && !target.button.disabled) target.button.focus();
      else if (target?.heading?.isConnected) target.heading.focus();
      else listHeading.current?.focus();
    });
  }

  // `source` is the snapshot the user reviewed, so a later edit is refused by its confirmation token.
  async function run(item: Item, source: Source, keep: boolean) {
    setBusy(true);
    setError('');
    setNotice('');
    const settle = (outcome?: Outcome) => setOutcomes((previous) => {
      const next = { ...previous };
      if (outcome) next[source.source_id] = outcome;
      else {
        delete next[source.source_id];
        // Added from here, so an earlier refusal of another source no longer describes the item.
        for (const other of item.sources) if (next[other.source_id]?.conflict !== undefined) delete next[other.source_id];
      }
      return next;
    });
    try {
      if (keep) {
        await copyCapability(api, source.source_id);
        settle();
        setNotice(`Copied ${item.name} to Studio. The original stays in ${sourceName(source, item.sources)}.`);
        onChanged();
      } else if (source.confirmation) {
        const result = await moveCapability(api, source.source_id, source.confirmation);
        if (result.kind === 'conflict') settle({ conflict: result.message });
        else {
          // The daemon's partial detail can name local paths, so only the outcome is kept.
          settle(result.kind === 'partial' ? {} : undefined);
          if (result.kind === 'moved') setNotice(`Moved ${item.name} to Studio. ${sourceName(source, item.sources)} no longer has the original.`);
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

  const place = remote ? 'server' : 'computer';
  const noun = kinds.includes('skill') ? 'skills' : 'apps';
  const items = scan.items.filter((item) => kinds.includes(item.kind));
  const present = [...new Set(items.flatMap((item) => item.sources.map((source) => source.harness)))];
  const filter = harness !== 'all' && present.includes(harness) ? harness : 'all';
  const shown = items.flatMap((item) => {
    const sources = filter === 'all' ? item.sources : item.sources.filter((source) => source.harness === filter);
    return sources.length ? [{ item, sources }] : [];
  });
  const isReadOnly = (sources: Source[]) => sources.every((source) => source.access === 'inherited');
  const own = shown.filter((entry) => !isReadOnly(entry.sources));
  const readOnly = shown.filter((entry) => isReadOnly(entry.sources));

  const saved = (source: Source) => Boolean(outcomes[source.source_id] && outcomes[source.source_id].conflict === undefined);
  const imported = (source: Source) => importedSources.includes(source.source_id) || saved(source);
  const canCopy = (source: Source) => !imported(source) && scan.observed.get(source.source_id)?.access === 'copyable';
  const canMove = (source: Source) => Boolean(source.confirmation && scan.observed.get(source.source_id)?.confirmation);

  function row({ item, sources }: { item: Item; sources: Source[] }) {
    const options = sources.filter((source) => source.access === 'copyable' && (!imported(source) || source.confirmation));
    const ready = options.filter((source) => canCopy(source) || canMove(source));
    const problem = sources.find((source) => outcomes[source.source_id]);
    const inStudio = sources.some(imported);
    const mine = adding && item.sources.some((source) => source.source_id === adding.source.source_id) ? adding : undefined;
    const open = Boolean(mine?.open);
    const choose = (source: Source) => setAdding({ source, keep: source !== problem && !imported(source), open: true });
    const label = problem ? 'Try again' : options.every(imported) ? 'Move' : 'Add';
    const reviewed = mine?.source;
    const name = reviewed && sourceName(reviewed, item.sources);
    const copies = Boolean(reviewed && canCopy(reviewed));
    const moves = Boolean(reviewed && canMove(reviewed));
    return (
      <li key={item.sources[0].source_id}>
        <SettingsRow
          media={item.kind === 'server' || item.kind === 'connector' ? <AppTile name={item.name} /> : <SettingsTile icon={BookOpen} />}
          label={<h4 tabIndex={-1} className="text-body font-medium">{item.name}</h4>}
          detail={<>
            <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
              {sources.map((source) => <span key={source.source_id} className="flex items-center gap-1"><HarnessIcon id={source.harness} />{sourceName(source, item.sources)}</span>)}
            </span>
            {sources.filter((source) => source.access === 'inherited').map((source) => <span key={source.source_id} className="block">
              {isReadOnly(sources) ? '' : `${sourceName(source, item.sources)} is read-only. `}{source.reason || 'Native access is managed by the harness.'}
            </span>)}
            {sources.some((source) => !scan.observed.has(source.source_id)) && <span className="block">Source unavailable in the latest scan.</span>}
            {item.studio_matches.length > 0 && !inStudio && <span className="block">May already be in Studio</span>}
          </>}
        >
          {isReadOnly(sources) ? <Lock size={14} role="img" aria-label="Read-only" className="text-[var(--ink-muted)]" /> : <>
            {inStudio && !problem && <span className="flex items-center gap-1 text-body-sm text-[var(--ok)]"><Check size={14} aria-hidden /> In Studio</span>}
            {options.length > 0 && <button type="button" data-ds-raw="disclosure button: Button has no expanded state" aria-expanded={open}
              className="lx-btn lx-btn-quiet lx-btn-sm" disabled={!open && !ready.length}
              onClick={(event) => {
                if (open) { close(); return; }
                returnFocus.current = { button: event.currentTarget, heading: event.currentTarget.closest('li')?.querySelector('h4') ?? null };
                choose(ready.find((source) => source === problem) ?? ready.find(canCopy) ?? ready[0]);
              }}>
              {label === 'Add' && <Plus size={14} aria-hidden />}{label}<span className="sr-only"> {problem ? 'for ' : ''}{item.name}</span>
            </button>}
          </>}
        </SettingsRow>
        {problem && !open && <p role="status" className="px-1 pb-3 text-body-sm text-[var(--warn)]">{saved(problem)
          ? `Added to Studio, but still in ${sourceName(problem, item.sources)}.` : `Not added. ${outcomes[problem.source_id].conflict}`}</p>}
        <Reveal open={open}>
          {reviewed && <div ref={open ? panel : undefined} role="group" aria-label={`Add ${item.name}`}
            className="mb-3 space-y-3 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm"
            onKeyDown={(event) => {
              if (event.key !== 'Escape') return;
              event.stopPropagation();
              if (!busy) close();
            }}>
            {options.length > 1 && <div role="group" aria-label="Add from" className="flex flex-wrap items-center gap-2">
              <span className="text-[var(--ink-secondary)]">Add from</span>
              {options.map((source) => <button key={source.source_id} type="button" data-ds-raw="source chip" aria-pressed={source.source_id === reviewed.source_id}
                disabled={busy || !(canCopy(source) || canMove(source))} className={`${pill} ${pillState(source.source_id === reviewed.source_id)}`} onClick={() => choose(source)}>
                <HarnessIcon id={source.harness} />{sourceName(source, item.sources)}
              </button>)}
            </div>}
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="font-medium">Keep it in {name} too</div>
                <div className="text-[var(--ink-muted)]">{copies && !moves ? reviewed.reason || 'Move is unavailable for this source.'
                  : moves && !copies ? `Already in Studio. Moving removes it from ${name}.`
                    : mine.keep ? `${name} can still use it outside Studio.` : `Removed from ${name} once Studio has checked its copy.`}</div>
              </div>
              <Switch label={`Keep ${item.name} in ${name} too`} checked={mine.keep} disabled={busy || !(mine.keep ? moves : copies)}
                onChange={(keep) => setAdding({ ...mine, keep })} />
            </div>
            <div className="flex justify-end gap-2">
              <Button variant="quiet" size="sm" disabled={busy} onClick={close}>Cancel</Button>
              <Button variant="accent" size="sm" disabled={busy || !(mine.keep ? copies : moves)} onClick={() => void run(item, reviewed, mine.keep)}>
                {mine.keep ? 'Add to Studio' : 'Move to Studio'}
              </Button>
            </div>
          </div>}
        </Reveal>
      </li>
    );
  }

  return (
    <section aria-label={`On this ${place}`} className="space-y-3">
      <h3 ref={listHeading} tabIndex={-1} className="sr-only">On this {place}</h3>
      <div className="flex flex-wrap items-center gap-2">
        <div role="group" aria-label="Filter by source" className="flex flex-1 flex-wrap gap-2">
          {present.length > 0 && (['all', ...present] as const).map((id) => (
            <button key={id} type="button" data-ds-raw="filter chip" aria-pressed={filter === id} className={`${pill} ${pillState(filter === id)}`} onClick={() => setHarness(id)}>
              {id !== 'all' && <HarnessIcon id={id} />}{id === 'all' ? 'All' : HARNESS_NAMES[id]}
            </button>
          ))}
        </div>
        <IconButton icon="refresh" label="Scan again" className={scan.status === 'loading' ? '[&_svg]:animate-spin' : ''} onClick={() => void load()} />
      </div>
      {notice ? <p role="status" className="text-body-sm text-[var(--ink)]">{notice}</p> : null}
      {error ? <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p> : null}
      {scan.status === 'loading' ? <p role="status" className="text-body-sm text-[var(--ink-muted)]">Scanning harnesses…</p> : null}
      {scan.status === 'error' ? (
        <div className="space-y-2">
          <p role="alert" className="text-body-sm text-[var(--danger)]">Could not scan harnesses. {scan.message}</p>
          {scan.lastSuccessfulAt && <p className="text-body-sm text-[var(--ink-muted)]">
            Last successful scan: <time dateTime={scan.lastSuccessfulAt}>{new Date(scan.lastSuccessfulAt).toLocaleString()}</time>
          </p>}
          <Button variant="quiet" size="sm" icon="refresh" onClick={() => void load()}>Retry scan</Button>
        </div>
      ) : null}
      {scan.status === 'ready' && items.length === 0 && (
        <EmptyState icon={Laptop} title={`Nothing found on this ${place}`} detail={`No ${noun} in the harnesses here.`} />
      )}
      {own.length > 0 && <ul className={card}>{own.map(row)}</ul>}
      {readOnly.length > 0 && (
        <div className={card}>
          <button type="button" data-ds-raw="full-width fold row" aria-expanded={showReadOnly} onClick={() => setShowReadOnly(!showReadOnly)}
            className="flex w-full items-center gap-3 rounded-ds-sm px-1 py-3 text-left hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-[var(--accent)]">
            <span className="grid h-8 w-8 shrink-0 place-items-center text-[var(--ink-muted)]"><ChevronDown size={16} aria-hidden className={`transition-transform duration-200 ${showReadOnly ? '' : '-rotate-90'}`} /></span>
            <span>
              <span className="block text-body font-medium">{readOnly.length} read-only</span>
              <span className="block text-body-sm text-[var(--ink-muted)]">Built into a plugin or signed in elsewhere, so Studio cannot add them</span>
            </span>
          </button>
          <Reveal open={showReadOnly}><ul className="divide-y divide-[var(--border-subtle)]">{readOnly.map(row)}</ul></Reveal>
        </div>
      )}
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
      const { original, studio } = scan?.failed ? { original: 'unavailable' as const, studio: 'unavailable' as const } : row;
      return {
        sourceId, original, studio, observedAt: row.source?.observed_at, harness, file: fileName(recorded?.path ?? known?.path),
        ...comparisonText({ original, studio }, recorded?.action === 'move'),
      };
    })
    .map((row, _, all) => ({
      ...row,
      label: row.harness
        ? [HARNESS_NAMES[row.harness], all.filter((other) => other.harness === row.harness).length > 1 && row.file].filter(Boolean).join(' · ')
        : row.sourceId ? `Source ${row.sourceId.slice(0, 12)}` : '',
    }));
  const reviewed = review && (rows.find((row) => row.sourceId === review.sourceId) ?? rows[0]);
  const checking = !scan || (scan.status === 'loading' && !scan.comparisons);

  function close() {
    setReview(undefined);
    requestAnimationFrame(() => (trigger.current?.isConnected ? trigger.current : title.current)?.focus());
  }

  return (
    <section aria-labelledby={titleId} className="space-y-3 border-t border-[var(--border-subtle)] px-1 pt-4 text-body-sm">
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
    <li key={`${item.kind}:${item.managed?.id ?? item.source_id ?? item.name}:${item.delivery}:${index}`} className="space-y-1 px-1 py-2">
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
  const list = (rows: typeof items) => <ul className="divide-y divide-[var(--border-subtle)]">{rows.map(row)}</ul>;
  return (
    <div className="space-y-3">
      <section className="space-y-2">
        <h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">{agentName ? `Next session for ${agentName}` : 'Next session'}</h3>
        {studio.length ? list(studio) : <p className="text-label text-[var(--ink-muted)]">No Studio resources reported</p>}
      </section>
      {availableRows.length ? (
        <section className="space-y-2">
          <h3 className="text-body-sm font-semibold text-[var(--ink-muted)]">Available in Studio</h3>
          <ul className="divide-y divide-[var(--border-subtle)]">
            {availableRows.map((entry) => (
              <li key={entry.id} className="flex items-center justify-between gap-2 px-1 py-2 text-body-sm text-[var(--ink)]">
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
