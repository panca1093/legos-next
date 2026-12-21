import { useEffect, useId, useRef, useState } from 'react';
import { Check, Copy, Download, Lock, Plus } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { FOUND_IN_HARNESSES, type FoundItem, type FoundSource } from '../data/agentHome';
import type { AgentProfile, EngineId, McpServer } from '../types/studio';

import { allApps, useConnectors } from '../data/connectors';
import { AppTile, ConnectorCatalog } from './ConnectorCatalog';
import { BTN, FOCUS } from './OnboardingV3';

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

export function FoundInHarnesses({
  kind, studioIds, outcomes, onOutcome, onImport, inlineReview, studioMatches = [],
}: {
  kind: FoundItem['kind'];
  inlineReview?: boolean;
  studioMatches?: string[];
  studioIds: string[];
  outcomes: Record<string, SourceOutcome>;
  onOutcome: (sourceId: string, outcome: SourceOutcome) => void;
  onImport: (item: FoundItem, source: FoundSource, mode: 'copy' | 'move') => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const returnFocus = useRef<{ button: HTMLButtonElement; heading: HTMLHeadingElement | null }>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const titleId = useId();
  const detailId = useId();
  const [action, setAction] = useState<{
    item: FoundItem;
    mode: 'copy' | 'move';
    sources: FoundSource[];
    source?: FoundSource;
  }>();
  const [harnessFilter, setHarnessFilter] = useState<EngineId | 'all'>('all');
  const items = FOUND_IN_HARNESSES.filter((item) => item.kind === kind);
  const visibleItems = harnessFilter === 'all' ? items : items
    .map((item) => ({ ...item, sources: item.sources.filter((entry) => entry.harness === harnessFilter) }))
    .filter((item) => item.sources.length > 0);
  const [selectedId, setSelectedId] = useState('');
  const source = action?.source;
  const retry = source && outcomes[source.id] === 'partial';

  useEffect(() => {
    if (inlineReview && action) reviewHeading.current?.focus();
    const modal = dialog.current;
    if (!action || !modal) return;
    if (!modal.open) modal.showModal();
    if (action.source) modal.querySelector('button')?.focus();
  }, [action, inlineReview]);

  const finish = (item: FoundItem, selected: FoundSource, mode: 'copy' | 'move') => {
    const previous = outcomes[selected.id];
    if (mode === 'move' && selected.moveResult === 'conflict' && previous !== 'conflict') {
      onOutcome(selected.id, 'conflict');
      return;
    }
    if (!studioIds.includes(item.id)) onImport(item, selected, mode);
    if (mode === 'move') {
      onOutcome(selected.id, selected.moveResult === 'partial' && previous !== 'partial' ? 'partial' : 'moved');
    }
  };

  const restoreFocus = () => {
    const target = returnFocus.current;
    if (target) (target.button.isConnected ? target.button : target.heading)?.focus();
    returnFocus.current = null;
  };

  const start = (button: HTMLButtonElement, item: FoundItem, mode: 'copy' | 'move', sources: FoundSource[]) => {
    returnFocus.current = { button, heading: button.closest('li')?.querySelector('h4') ?? null };
    const singleSource = sources.length === 1 ? sources[0] : undefined;
    if (mode === 'copy' && singleSource && !inlineReview) {
      finish(item, singleSource, mode);
      requestAnimationFrame(restoreFocus);
      return;
    }
    setSelectedId('');
    setAction({ item, mode, sources, source: singleSource });
  };

  const close = () => {
    dialog.current?.close();
    setAction(undefined);
    if (inlineReview) requestAnimationFrame(restoreFocus);
  };

  const Review = inlineReview ? 'section' : 'dialog';
  return (
    <section aria-label="Found in your harnesses" className="space-y-4 border-t border-[var(--border-subtle)] pt-4">
      <div>
        <h3 className="sr-only">Found in your harnesses</h3>
        <p className="text-body-sm text-[var(--ink-secondary)]">Copy keeps the original. Move removes it after you confirm and Studio verifies the copy.</p>
      </div>
      {inlineReview && !action ? (
        <div className="flex flex-wrap gap-2" aria-label="Filter by harness">
          <Chip label={`All sources (${items.reduce((count, item) => count + item.sources.filter((entry) => outcomes[entry.id] !== 'moved').length, 0)})`} on={harnessFilter === 'all'} onClick={() => setHarnessFilter('all')} />
          {ENGINE_IDS.map((engineId) => {
            const count = items.reduce((total, item) => total + item.sources.filter((entry) => entry.harness === engineId && outcomes[entry.id] !== 'moved').length, 0);
            return count ? <Chip key={engineId} label={`${ENGINES[engineId].name} (${count})`} on={harnessFilter === engineId} onClick={() => setHarnessFilter(engineId)} /> : null;
          })}
        </div>
      ) : null}
      <ul hidden={inlineReview && Boolean(action)} className="divide-y divide-[var(--border-subtle)]">
        {visibleItems.map((item) => {
          const inStudio = studioIds.includes(item.id);
          const sources = item.sources.filter((entry) => outcomes[entry.id] !== 'moved');
          return (
            <li key={item.id} className="flex flex-wrap items-start gap-3 py-4">
              {kind === 'mcp' && <AppTile name={item.name.replace(/ MCP$/, '')} />}
              <div className="min-w-0 flex-1 basis-48 space-y-1 break-words">
                <h4 tabIndex={-1} className={`text-body font-semibold text-[var(--ink)] ${FOCUS}`}>{item.name}</h4>
                <p className="text-body-sm text-[var(--ink-secondary)]">{item.detail}</p>
                <ul aria-label={`Sources for ${item.name}`} className="space-y-1">
                  {item.sources.map((entry) => {
                    const outcome = outcomes[entry.id];
                    return (
                      <li key={entry.id} className="text-label text-[var(--ink-muted)]">
                        {ENGINES[entry.harness].name} · {entry.location}
                        <div role="status" className="text-[var(--ink)]">
                          {outcome === 'moved' ? 'Original moved to Studio.' : null}
                          {outcome === 'conflict' ? 'Move conflict. The source changed and the original is still in the harness.' : null}
                          {outcome === 'partial' ? 'Move incomplete. The Studio copy is saved and the original is still in the harness.' : null}
                        </div>
                      </li>
                    );
                  })}
                </ul>
                {item.inherited ? <p className="text-label text-[var(--ink-muted)]">Native access is managed by the harness.</p> : null}
                {!inStudio && studioMatches.includes(item.id) ? <p className="text-label text-[var(--ink-muted)]">Possible Studio match</p> : null}
                {inStudio && sources.length > 0 ? <p className="text-label text-[var(--ink-muted)]">Harness originals retain native access independently of Studio scope.</p> : null}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {item.inherited ? (
                  <span className="flex items-center gap-1 text-label text-[var(--ink-muted)]">
                    <Lock className="h-4 w-4" aria-hidden /> Inherited
                  </span>
                ) : (
                  <>
                    {inStudio ? (
                      <span className="flex items-center gap-1 text-label text-[var(--ink)]"><Check className="h-4 w-4" aria-hidden /> In Studio</span>
                    ) : (
                      <button type="button" aria-label={`Copy ${item.name}`} className={BTN.quiet} onClick={(event) => start(event.currentTarget, item, 'copy', sources)}>
                        <Copy className="h-4 w-4" aria-hidden /> Copy
                      </button>
                    )}
                    {sources.some((entry) => outcomes[entry.id] !== 'partial') ? (
                      <button type="button" aria-label={`Move ${item.name}`} className={BTN.quiet} onClick={(event) => start(event.currentTarget, item, 'move', sources.filter((entry) => outcomes[entry.id] !== 'partial'))}>Move</button>
                    ) : null}
                    {sources.filter((entry) => outcomes[entry.id] === 'partial').map((entry) => (
                      <button key={entry.id} type="button" aria-label={`Retry move of ${item.name} from ${ENGINES[entry.harness].name}`} className={BTN.quiet} onClick={(event) => start(event.currentTarget, item, 'move', [entry])}>Retry move</button>
                    ))}
                  </>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      <Review
        hidden={inlineReview && !action}
        ref={inlineReview ? undefined : dialog}
        aria-labelledby={titleId}
        aria-describedby={detailId}
        onClose={() => {
          setAction(undefined);
          restoreFocus();
        }}
        className={inlineReview ? 'space-y-4 border-t border-[var(--border-subtle)] pt-4' : 'm-auto w-full max-w-md space-y-4 rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5 text-[var(--ink)] shadow-[var(--shadow-pop)] backdrop:bg-[var(--canvas)]/60'}
      >
        {action ? (
          <>
            <h3 id={titleId} ref={reviewHeading} tabIndex={-1} className="text-heading font-semibold">{action.mode === 'copy' ? 'Copy' : retry ? 'Retry move of' : 'Move'} {action.item.name}</h3>
            {source ? (
              <div id={detailId} className="space-y-2 text-body">
                <p>{ENGINES[source.harness].name}</p>
                <p className="break-all font-mono text-mono-sm">{source.location}</p>
                {action.mode === 'move' ? (
                  <p>Studio will {retry ? 'verify its saved copy again' : 'verify its copy'} before removing this original. {ENGINES[source.harness].name} will lose native access from this source.</p>
                ) : (
                  <p>Initial Studio scope: {ENGINES[source.harness].name}. The original stays in the harness.</p>
                )}
              </div>
            ) : (
              <fieldset id={detailId} className="space-y-2 text-body">
                <legend className="pb-2">Choose one source</legend>
                {action.sources.map((entry) => (
                  <label key={entry.id} className="flex items-start gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
                    <input className={`mt-1 accent-[var(--accent)] ${FOCUS}`} type="radio" name={titleId} value={entry.id} checked={selectedId === entry.id} onChange={() => setSelectedId(entry.id)} />
                    <span>{ENGINES[entry.harness].name}<span className="block break-all font-mono text-mono-sm text-[var(--ink-muted)]">{entry.location}</span></span>
                  </label>
                ))}
              </fieldset>
            )}
            <form
              className="flex justify-end gap-2"
              onSubmit={(event) => {
                event.preventDefault();
                if (!source) {
                  const selected = action.sources.find((entry) => entry.id === selectedId);
                  if (selected && action.mode === 'copy' && !inlineReview) {
                    finish(action.item, selected, action.mode);
                    close();
                  } else if (selected) {
                    setAction({ ...action, source: selected });
                  }
                  return;
                }
                finish(action.item, source, action.mode);
                close();
              }}
            >
              <button type="button" className={BTN.quiet} onClick={close}>Cancel</button>
              <button type="submit" disabled={!source && !selectedId} className={BTN.accent}>{source ? (action.mode === 'copy' ? 'Confirm copy' : 'Confirm move') : 'Continue'}</button>
            </form>
          </>
        ) : null}
      </Review>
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

/** Agent drawer connectors list, in D63 order: allowed, available in Studio, inherited read-only. */
export function AgentConnectors({ agent, agents, inherited }: { agent: AgentProfile; agents: AgentProfile[]; inherited: string }) {
  const store = useConnectors();
  const [adding, setAdding] = useState(false);
  const apps = allApps(store.custom).filter((a) => store.connected.includes(a.id));
  const allowed = apps.filter((a) => store.allowed[a.id]?.includes(agent.id));
  const available = apps.filter((a) => !store.allowed[a.id]?.includes(agent.id));
  const row = (a: (typeof apps)[number], on: boolean) => (
    <li key={a.id} className="flex items-center justify-between gap-3 px-3 py-2">
      <span>
        <span className="block text-body text-[var(--ink)]">{a.name}</span>
        <span className="block text-label text-[var(--ink-muted)]">{on ? `${a.tools.length} tools` : a.line}</span>
      </span>
      <input type="checkbox" aria-label={`${a.name} for ${agent.name}`} checked={on} onChange={() => (on ? store.revoke(a.id, agent.id) : store.allow(a.id, [agent.id]))} className="h-4 w-4 accent-[var(--accent-bright)]" />
    </li>
  );
  const group = (title: string, list: typeof apps, on: boolean) => (
    <section className="space-y-2">
      <h3 className="text-label font-medium text-[var(--ink-muted)]">{title}</h3>
      {list.length ? <ul className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)]">{list.map((a) => row(a, on))}</ul> : <p className="text-label text-[var(--ink-muted)]">None</p>}
    </section>
  );
  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-label font-medium text-[var(--ink-muted)]">Connectors</h3>
        <button type="button" className={BTN.quiet} onClick={() => setAdding(true)}><Plus className="h-4 w-4" aria-hidden /> Add apps</button>
      </div>
      {group(`Allowed for ${agent.name}`, allowed, true)}
      {group('Available in Studio', available, false)}
      <section className="space-y-2">
        <h3 className="text-label font-medium text-[var(--ink-muted)]">Inherited from {inherited}</h3>
        <p className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3 text-label text-[var(--ink-muted)]"><Lock className="h-4 w-4" aria-hidden /> Managed by the harness; Studio shows them, it does not hand them over.</p>
      </section>
      {adding ? <ConnectorCatalog agents={agents} agent={agent} onClose={() => setAdding(false)} /> : null}
    </div>
  );
}
