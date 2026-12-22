import { useState } from 'react';
import { ChevronDown, ChevronRight, RotateCcw } from 'lucide-react';
import { Field, Segmented } from 'virtual:legos-design-system';
import type { Schema } from '../lib/client';
import { agentDisplayName } from '../lib/conversations';
import { AgentIcon } from './AgentIcon';
import type { Tree } from './WorkspaceSidebar';
import './library.css';

function formatTime(value?: string | null) {
  if (!value) return '—';
  return new Date(value).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
}

export function SessionHistoryPanel({ sessions, trees, agents, engines, activeSession, activeSpaceId, onOpen }: {
  sessions: Schema['SessionSummary'][];
  trees: Tree[];
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  activeSession?: Schema['SessionSummary'];
  activeSpaceId?: string;
  onOpen: (session: Schema['SessionSummary']) => void;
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
  }).sort((a, b) => (b.last_message_at || b.updated_at || '').localeCompare(a.last_message_at || a.updated_at || ''));

  const spaceNames = new Map(trees.map(({ space }) => [space?.id, space?.name] as const));
  const groups = scope === 'worktree'
    ? [{ id: 'worktree', name: '', sessions: scoped }]
    : scoped.reduce<{ id: string; name: string; sessions: typeof scoped }[]>((all, session) => {
      const id = session.space_id || '';
      const group = all.find((item) => item.id === id);
      if (group) group.sessions.push(session);
      else all.push({ id, name: spaceNames.get(id) || 'No space', sessions: [session] });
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
      <span>{scoped.length} {scoped.length === 1 ? 'session' : 'sessions'}</span><span>Latest first</span>
    </p>
    {scoped.length === 0 ? <p className="text-body-sm text-[var(--muted)]">No closed sessions in this scope.</p> : (
      <div className="space-y-3">
        {groups.map((group) => <div key={group.id} className="space-y-2">
          {group.name && <button type="button" data-ds-raw="history group header" aria-expanded={!folded[group.id]}
            onClick={() => setFolded((current) => ({ ...current, [group.id]: !current[group.id] }))}
            className="flex w-full items-center gap-1 text-body-sm font-semibold text-[var(--ink)]">
            {folded[group.id] ? <ChevronRight size={13} aria-hidden /> : <ChevronDown size={13} aria-hidden />}
            <span className="truncate">{group.name}</span>
            <span className="ml-auto font-mono text-mono-sm font-normal tabular-nums text-[var(--muted)]">{group.sessions.length}</span>
          </button>}
          {!folded[group.id] && group.sessions.map((session) => {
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
  </div>;
}
