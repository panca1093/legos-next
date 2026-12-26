import { useEffect, useState } from 'react';
import { ChevronDown, ChevronRight, RotateCcw } from 'lucide-react';
import { Button, Field, IconButton, Segmented, Tag } from 'virtual:legos-design-system';
import { errorText, type Client, type Schema } from '../../lib/client';
import { usePreview } from '../../lib/code';
import { agentDisplayName } from '../../lib/conversations';
import { AgentIcon } from '../agents/AgentIcon';
import { HarnessIcon } from '../agents/HarnessModelPicker';
import type { Tree } from '../app/WorkspaceSidebar';
import '../ui/library.css';

function formatTime(value?: string | null) {
  if (!value) return '—';
  return new Date(value).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
}

export function SessionHistoryPanel({ api, sessions, trees, agents, engines, activeSession, activeSpaceId, onOpen, onSettings }: {
  api: Client;
  sessions: Schema['SessionSummary'][];
  trees: Tree[];
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  activeSession?: Schema['SessionSummary'];
  activeSpaceId?: string;
  onOpen: (session: Schema['SessionSummary']) => void;
  onSettings: () => void;
}) {
  const [scope, setScope] = useState<'worktree' | 'space' | 'all'>(activeSpaceId ? 'space' : 'all');
  const [query, setQuery] = useState('');
  const [folded, setFolded] = useState<Record<string, boolean>>({});
  const q = query.trim().toLowerCase();

  const locations = new Map(trees.flatMap(({ repos }) => (repos || []).flatMap(({ source, worktrees }) =>
    (worktrees || []).filter(({ id }) => id).map(({ id, branch }) => [id, [source?.name, branch].filter(Boolean).join(' / ')] as const))));
  function whereOf(session: Schema['SessionSummary']) {
    return (session.worktree_id && locations.get(session.worktree_id))
      || trees.find(({ space }) => space?.id === session.space_id)?.space?.name
      || '';
  }

  const params = new URLSearchParams({ limit: '200' });
  if (scope === 'worktree' && activeSession?.worktree_id) params.set('worktree_id', activeSession.worktree_id);
  if (scope === 'space' && activeSpaceId) params.set('space_id', activeSpaceId);
  if (q) params.set('q', q);
  const unscopable = (scope === 'worktree' && !activeSession?.worktree_id) || (scope === 'space' && !activeSpaceId);
  const url = unscopable ? undefined : `/history/external?${params}`;
  const [tick, setTick] = useState(0);
  const [more, setMore] = useState<{ url: string; items: Schema['ExternalSession'][]; next?: string | null }>();
  const [moreError, setMoreError] = useState('');
  const imports = usePreview<Schema['ExternalSessionPage']>(api, url, tick);
  const first = imports?.data;
  // Holds while the next request loads: access belongs to the device, not to the search or scope.
  const [denied, setDenied] = useState(false);
  useEffect(() => { if (imports) setDenied(imports.error === 'terminal_forbidden'); }, [imports]);
  const extra = more?.url === url ? more : undefined;
  const next = extra ? extra.next : first?.next_cursor;
  const imported = [...new Map([...(first?.items ?? []), ...(extra?.items ?? [])].map((item) => [item.id, item])).values()];
  useEffect(() => {
    if (!first?.indexing) return;
    const timer = window.setTimeout(() => setTick((n) => n + 1), 3000);
    return () => window.clearTimeout(timer);
  }, [first, tick]);
  async function loadMore() {
    if (!url || !next) return;
    setMoreError('');
    try {
      const { data } = await api.request<Schema['ExternalSessionPage']>(`${url}&cursor=${next}`);
      setMore({ url, items: [...(extra?.items ?? []), ...data.items], next: data.next_cursor });
    } catch (error) {
      setMoreError(errorText(error));
    }
  }

  const closed = sessions.filter((session) => session.in_history);
  const scoped = closed.filter((session) => {
    if (scope === 'worktree') {
      return Boolean(activeSession?.worktree_id && session.worktree_id === activeSession.worktree_id);
    }
    if (scope === 'space') {
      return Boolean(activeSpaceId && session.space_id === activeSpaceId);
    }
    return true;
  }).filter((session) => {
    if (!q) return true;
    const where = whereOf(session).toLowerCase();
    return (session.title || '').toLowerCase().includes(q)
      || (session.snippet || '').toLowerCase().includes(q)
      || where.includes(q);
  });
  const entries = [
    ...scoped.map((session) => ({ at: session.last_message_at || session.updated_at || '', spaceId: session.space_id || '', session })),
    ...imported.map((external) => ({ at: external.updated_at || '', spaceId: external.space_id || '', external })),
  ].sort((a, b) => b.at.localeCompare(a.at));

  const spaceNames = new Map(trees.map(({ space }) => [space?.id, space?.name] as const));
  const groups = scope === 'worktree'
    ? [{ id: 'worktree', name: '', entries }]
    : entries.reduce<{ id: string; name: string; entries: typeof entries }[]>((all, entry) => {
      const group = all.find((item) => item.id === entry.spaceId);
      if (group) group.entries.push(entry);
      else all.push({ id: entry.spaceId, name: spaceNames.get(entry.spaceId) || 'No space', entries: [entry] });
      return all;
    }, []);

  return <div className="space-y-2 session-history" aria-label="Session history">
    <Segmented label="History scope" value={scope} onChange={(value) => setScope(value as typeof scope)} options={[
      { value: 'worktree', label: 'Worktree' },
      { value: 'space', label: 'Space' },
      { value: 'all', label: 'All' },
    ]} />
    <Field label="Search past sessions" className="home-search" icon="search" value={query} placeholder="Search past sessions…"
      onChange={(event: React.ChangeEvent<HTMLInputElement>) => setQuery(event.target.value)} />
    <p className="flex justify-between text-label tabular-nums text-[var(--muted)]">
      <span>{entries.length} {entries.length === 1 ? 'session' : 'sessions'}</span><span>Latest first</span>
    </p>
    {(denied || imports?.error) && <div role="status" className="space-y-2 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm text-[var(--ink-secondary)]">
      {denied ? <>
        <p>Claude and Codex sessions are hidden because this device has no terminal access. Turn it on for this device from one that has access.</p>
        <Button variant="quiet" size="sm" onClick={onSettings}>Open General</Button>
      </> : <>
        <p>Claude and Codex sessions could not load. {imports?.error}</p>
        <Button variant="quiet" size="sm" onClick={() => setTick((n) => n + 1)}>Retry</Button>
      </>}
    </div>}
    {entries.length === 0 ? <p className="text-body-sm text-[var(--muted)]">No closed sessions in this scope.</p> : (
      <div className="space-y-3">
        {groups.map((group) => <div key={group.id} className="space-y-2">
          {group.name && <button type="button" data-ds-raw="history group header" aria-expanded={!folded[group.id]}
            onClick={() => setFolded((current) => ({ ...current, [group.id]: !current[group.id] }))}
            className="flex w-full items-center gap-1 text-body-sm font-semibold text-[var(--ink)]">
            {folded[group.id] ? <ChevronRight size={13} aria-hidden /> : <ChevronDown size={13} aria-hidden />}
            <span className="truncate">{group.name}</span>
            <span className="ml-auto font-mono text-mono-sm font-normal tabular-nums text-[var(--muted)]">{group.entries.length}</span>
          </button>}
          {!folded[group.id] && group.entries.map((entry) => {
          if ('external' in entry) return <ImportedRow key={entry.external.id} session={entry.external} />;
          const { session } = entry;
          const agent = agents.find((item) => item.id === session.lead_agent_id);
          const agentName = agentDisplayName(agent, engines) || 'Agent';
          const engine = engines.find((item) => item.id === agent?.engine_id)?.name;
          const where = whereOf(session);
          const isActive = activeSession?.id === session.id;
          const missing = Boolean(session.worktree_id && !locations.has(session.worktree_id));
          return <button key={session.id} type="button" data-ds-raw="session history card" onClick={() => onOpen(session)} disabled={missing}
            className={`w-full space-y-1 rounded-ds-md border p-2 text-left ${
              isActive
                ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                : 'border-[var(--line)] bg-[var(--surface)] enabled:hover:border-[var(--line-strong)]'
            }`}>
            <div className="flex items-center gap-2">
              <strong className="truncate text-body-sm font-semibold text-[var(--ink)]">{session.title || 'Session'}</strong>
              {!missing && <RotateCcw size={13} className="ml-auto shrink-0 text-[var(--accent)]" aria-label="Reopen session" />}
            </div>
            {where && where !== group.name && <p className="truncate font-mono text-mono-sm text-[var(--muted)]" title={where}>{where}</p>}
            {missing && <p className="text-label text-[var(--muted)]">Worktree unavailable. This session remains in history.</p>}
            <p className="line-clamp-2 text-label text-[var(--muted)]">{session.snippet || 'Session started.'}</p>
            <div className="flex items-center gap-2 pt-1 text-label tabular-nums text-[var(--muted)]">
              {agent && <AgentIcon agent={agent} size="xs" showTooltip={false} />}
              <span className="truncate">{agentName}{engine ? ` · ${engine}` : ''} · {session.messages ?? 0} msgs</span>
              <span className="ml-auto shrink-0 font-mono text-mono-sm">{formatTime(session.last_message_at || session.updated_at)}</span>
            </div>
          </button>;
          })}
        </div>)}
      </div>
    )}
    {first?.indexing && <p className="text-label text-[var(--muted)]">Indexing Claude and Codex transcripts…</p>}
    {next && !first?.indexing && <Button variant="quiet" size="sm" onClick={() => void loadMore()}>Load more imported sessions</Button>}
    {moreError && <p className="text-label text-[var(--danger)]">{moreError}</p>}
  </div>;
}

function ImportedRow({ session }: { session: Schema['ExternalSession'] }) {
  const [state, setState] = useState<'' | 'Copied' | 'Copy failed'>('');
  async function copy() {
    try {
      await navigator.clipboard.writeText(session.resume_command);
      setState('Copied');
    } catch {
      setState('Copy failed');
    }
    window.setTimeout(() => setState(''), 1500);
  }
  return <div className="space-y-1 rounded-ds-md border border-[var(--line)] bg-[var(--surface)] p-2" aria-label={`Imported ${session.engine} session`}>
    <div className="flex items-center gap-2">
      <HarnessIcon id={session.engine} />
      <strong className="truncate text-body-sm font-semibold text-[var(--ink)]">{session.title}</strong>
      <Tag>Imported</Tag>
      <IconButton icon={state === 'Copied' ? 'check' : state ? 'x' : 'copy'} size="sm" className="ml-auto" label={state || 'Copy resume command'} onClick={() => void copy()} />
    </div>
    <p className="truncate font-mono text-mono-sm text-[var(--muted)]" title={session.cwd}>{session.cwd}</p>
    {session.snippet && <p className="line-clamp-2 text-label text-[var(--muted)]">{session.snippet}</p>}
    <div className="flex items-center gap-2 pt-1 text-label tabular-nums text-[var(--muted)]">
      <span className="truncate">{session.engine === 'codex' ? 'Codex' : 'Claude'} · {session.messages ?? 0} msgs</span>
      <span className="ml-auto shrink-0 font-mono text-mono-sm">{formatTime(session.updated_at)}</span>
    </div>
  </div>;
}
