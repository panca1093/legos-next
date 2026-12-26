import { Brain, Pin } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { errorText, type Client, type Schema } from '../../lib/client';
import { Button, IconButton, Select } from 'virtual:legos-design-system';
import { AgentIcon } from './AgentIcon';
import { EmptyState, SettingsTile } from '../ui/SettingsControls';

type Note = Schema['MemoryNote'];
export type MemorySource = { chat_id: string; chat_kind: 'session' | 'agent' | 'issue'; turn_id: string; goal_id?: string; agent_id?: string };
export type MemoryScope = { scope: 'space' | 'agent'; id: string; label: string };

const UNDO_MS = 10_000;
const FIELD = 'block w-full rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-body-sm font-normal text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none';

function ago(iso: string) {
  const minutes = Math.max(0, Math.round((Date.now() - Date.parse(iso)) / 60_000));
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  return hours < 24 ? `${hours} h ago` : `${Math.round(hours / 24)} d ago`;
}

type Props = {
  api: Client; target: MemoryScope; agents: Schema['Agent'][]; refresh: number; onError: (message: string) => void;
  spaces?: Schema['Space'][]; onSource?: (source: MemorySource) => void; selectedNoteId?: string; readOnly?: boolean; includeOutgoingReviews?: boolean;
  /** Takes the place of the scope name in the toolbar. */
  leading?: ReactNode; ownerName?: string; onCount?: (count: number) => void;
};

export function MemoryPanel(props: Props) {
  return <ScopeMemory key={`${props.target.scope}:${props.target.id}`} {...props} />;
}

function ScopeMemory({ api, target, agents, refresh, onError, spaces = [], onSource, selectedNoteId, readOnly, includeOutgoingReviews = true, leading, ownerName, onCount }: Props) {
  const [notes, setNotes] = useState<Note[]>([]);
  const [reviews, setReviews] = useState<Note[]>([]);
  const [status, setStatus] = useState<'loading' | 'ready' | 'failed'>('loading');
  const [loadError, setLoadError] = useState('');
  const [promotion, setPromotion] = useState<{ note: Note; etag: string; spaceId: string }>();
  const [busy, setBusy] = useState(false);
  const requestId = useRef(0);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState({ title: '', body: '' });
  const [open, setOpen] = useState(selectedNoteId || '');
  const moveForm = useRef<HTMLDivElement>(null);
  const moving = promotion?.note.id;
  useEffect(() => { if (moving) moveForm.current?.querySelector('button')?.focus(); }, [moving]);
  useEffect(() => { if (selectedNoteId) setOpen(selectedNoteId); }, [selectedNoteId]);
  const [editing, setEditing] = useState<{ id: string; etag: string }>();
  const [undo, setUndo] = useState<{ note: Note; timer: ReturnType<typeof setTimeout> }>();
  const undoRef = useRef(undo);
  undoRef.current = undo;

  const load = useCallback(async () => {
    const id = ++requestId.current;
    const scope = `scope=${target.scope}&scope_id=${encodeURIComponent(target.id)}`;
    const review = target.scope === 'agent' && includeOutgoingReviews ? `review_agent_id=${encodeURIComponent(target.id)}` : scope;
    try {
      const [saved, pending] = await Promise.all([
        api.request<{ items: Note[] }>(`/memory?${scope}`),
        api.request<{ items: Note[] }>(`/memory?review=pending&${review}`),
      ]);
      if (requestId.current !== id) return;
      setNotes(saved.data.items);
      setReviews(pending.data.items);
      setStatus('ready');
    } catch (error) {
      if (requestId.current !== id) return;
      setLoadError(errorText(error));
      setStatus('failed');
    }
  }, [api, target.scope, target.id, includeOutgoingReviews]);

  useEffect(() => {
    void load();
    return () => { requestId.current += 1; };
  }, [load, refresh]);
  useEffect(() => () => {
    const pending = undoRef.current;
    if (pending) { clearTimeout(pending.timer); void api.request(`/memory/${pending.note.id}`, 'DELETE').catch(() => undefined); }
  }, [api]);

  async function run(action: () => Promise<unknown>) {
    try { await action(); await load(); return true; } catch (error) { onError(errorText(error)); return false; }
  }

  const add = (event: React.FormEvent) => {
    event.preventDefault();
    if (!draft.title.trim() || !draft.body.trim()) return;
    void run(() => api.request('/memory', 'POST', { scope: target.scope, scope_id: target.id, title: draft.title.trim(), body: draft.body.trim() }))
      .then((ok) => { if (ok) { setDraft({ title: '', body: '' }); setAdding(false); } });
  };

  const patch = (note: Note, change: Partial<Pick<Note, 'title' | 'body' | 'pinned'>>, etag?: string) => run(async () => {
    const tag = etag ?? (await api.request<Note>(`/memory/${note.id}`)).etag;
    await api.request(`/memory/${note.id}`, 'PATCH', change, { 'If-Match': tag || '' });
  });

  // The editor keeps the ETag from when it opened, so an edit made elsewhere meanwhile is refused with a 412 instead of overwritten.
  async function edit(note: Note) {
    try { setEditing({ id: note.id, etag: (await api.request<Note>(`/memory/${note.id}`)).etag || '' }); } catch (error) { onError(errorText(error)); }
  }

  async function remove(note: Note) {
    if (undo) { clearTimeout(undo.timer); await api.request(`/memory/${undo.note.id}`, 'DELETE').catch(() => undefined); }
    const timer = setTimeout(() => {
      setUndo(undefined);
      void run(() => api.request(`/memory/${note.id}`, 'DELETE'));
    }, UNDO_MS);
    setUndo({ note, timer });
  }

  async function startPromotion(note: Note) {
    try {
      const { data, etag } = await api.request<Note>(`/memory/${note.id}`);
      setPromotion({ note: data, etag: etag || '', spaceId: '' });
    } catch (error) { onError(errorText(error)); }
  }

  async function confirmPromotion() {
    if (!promotion?.spaceId) return;
    setBusy(true);
    const { note, etag, spaceId } = promotion;
    if (await run(() => api.request(`/memory/${note.id}/promote`, 'POST', { space_id: spaceId }, { 'If-Match': etag }))) {
      setPromotion(undefined);
    }
    setBusy(false);
  }

  async function review(note: Note, decision: 'approve' | 'reject') {
    setBusy(true);
    await run(() => api.request(`/memory/${note.id}/review`, 'POST', { decision }));
    setBusy(false);
  }

  const visible = notes.filter((note) => note.id !== undo?.note.id);
  const saved = visible.filter((note) => note.state === 'saved').length;
  const pending = visible.filter((note) => note.state === 'pending').length;
  useEffect(() => { if (status === 'ready') onCount?.(visible.length); }, [status, visible.length, onCount]);

  return <div className="space-y-3">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <div className="min-w-0">
        {leading ?? <div className="text-body font-semibold text-[var(--ink)]">{target.label}</div>}
      </div>
      {!readOnly && <IconButton icon="plus" label="Add memory" reveal expanded={adding} onClick={() => setAdding(!adding)} />}
    </div>
    {status === 'ready' && Boolean(visible.length || reviews.length) && <p className="text-label text-[var(--ink-muted)]">{saved} saved{pending > 0 && ` · ${pending} pending`}{reviews.length > 0 && ` · ${reviews.length} awaiting review`}</p>}

    {adding && <form onSubmit={add} className="animate-msg-rise space-y-2 rounded-ds-md bg-[var(--surface-subtle)] p-3!">
      <input data-ds-raw="aria-label" type="text" aria-label="Note title" value={draft.title} maxLength={128} placeholder="Rule or convention title…"
        onChange={(event) => setDraft({ ...draft, title: event.target.value })} className={FIELD} />
      <textarea data-ds-raw="multiline" rows={3} aria-label="Note details" value={draft.body} maxLength={4000} placeholder="Reusable lesson…"
        onChange={(event) => setDraft({ ...draft, body: event.target.value })} className={`${FIELD} resize-none`} />
      <div className="flex justify-end gap-2">
        <Button variant="quiet" size="sm" onClick={() => setAdding(false)}>Cancel</Button>
        <Button variant="accent" size="sm" type="submit">Save note</Button>
      </div>
    </form>}

    {status === 'loading' && <p role="status" className="text-body-sm text-[var(--ink-muted)]">Loading memory…</p>}
    {status === 'failed' && <div role="alert" className="space-y-2">
      <p className="text-body-sm text-[var(--danger)]">Could not load memory. {loadError}</p>
      <Button variant="quiet" size="sm" onClick={() => { setStatus('loading'); void load(); }}>Retry</Button>
    </div>}
    {status === 'ready' && <ul className="divide-y divide-[var(--border-subtle)]">
      {!visible.length && !reviews.length && <li><EmptyState icon={Brain} title="Nothing remembered yet"
        detail={target.scope === 'space' ? `Notes shared in ${target.label === 'Space memory' ? 'this space' : target.label} show up here.` : `${ownerName ?? 'This agent'} saves useful lessons here while it works.`} /></li>}
      {[...reviews, ...visible].map((note) => {
        const author = agents.find((agent) => `agent:${agent.id}` === note.saved_by);
        const isOpen = open === note.id;
        const move = promotion?.note.id === note.id ? promotion : undefined;
        const displayedNote = move?.note ?? note;
        const byline = `By ${author?.name || (note.saved_by === 'you' ? 'you' : note.saved_by || 'unknown')}`;
        const awaitingReview = note.review === 'pending';
        const source = note.source?.chat_id && note.source.chat_kind && note.source.turn_id ? {
          ...note.source, chat_id: note.source.chat_id, chat_kind: note.source.chat_kind, turn_id: note.source.turn_id,
        } : undefined;
        const destination = spaces.find((space) => `space:${space.id}` === note.scope_key);
        const canPin = !readOnly && !awaitingReview;
        return <li key={note.id} className={`rounded-ds-sm transition-colors ${isOpen ? 'bg-[var(--surface-subtle)]' : 'hover:bg-[var(--surface-hover)]'}`}>
          <div className="flex items-center gap-1 pr-2">
            <button type="button" data-ds-raw="memory note row" aria-expanded={isOpen} onClick={() => setOpen(isOpen ? '' : note.id)}
              className="flex min-w-0 flex-1 items-center gap-3 rounded-ds-sm px-1 py-3 text-left focus-visible:outline-2 focus-visible:outline-[var(--accent)]">
              {author ? <AgentIcon agent={author} size="sm" /> : <SettingsTile icon={Brain} />}
              <span className="min-w-0 flex-1">
                <span className={`block text-body font-medium text-[var(--ink)] ${move || isOpen ? 'break-words' : 'truncate'}`}>{displayedNote.title}</span>
                <span className="block text-label text-[var(--ink-muted)]">
                  {note.scope === 'space' ? destination?.name || 'Space' : 'Agent'} · {ago(note.created_at)}
                  {note.state === 'saved' && <> · <span>{note.uses > 0 ? 'Saved · Recalled' : 'Saved'}</span></>}
                </span>
                {note.state === 'pending' && <span className="block text-label font-medium text-[var(--warn)]">{awaitingReview ? 'Pending review' : 'Pending'}</span>}
              </span>
            </button>
            {canPin ? <button type="button" data-ds-raw="pin toggle" aria-pressed={note.pinned} aria-label={`${note.pinned ? 'Unpin' : 'Pin'} ${note.title}`} title={note.pinned ? 'Always included' : 'Always include this'}
              onClick={() => void patch(note, { pinned: !note.pinned })}
              className={`rounded-ds-sm p-2 transition-colors hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-[var(--accent)] ${note.pinned ? 'text-[var(--accent)]' : 'text-[var(--ink-muted)]'}`}>
              <Pin size={16} aria-hidden className={note.pinned ? 'fill-current' : ''} />
            </button> : note.pinned && <Pin size={16} className="shrink-0 fill-current text-[var(--accent)]" aria-label="Pinned" />}
          </div>
          {isOpen && <div className="animate-msg-rise space-y-3 px-1 pb-3 pt-1">
            {editing?.id === note.id ? <NoteEditor note={note} onCancel={() => setEditing(undefined)}
              onSave={(title, body) => void patch(note, { title, body }, editing.etag).then((ok) => ok && setEditing(undefined))} /> : <>
              <p className="whitespace-pre-wrap break-words text-body-sm text-[var(--ink-secondary)]">{displayedNote.body}</p>
              <p className="break-words text-label text-[var(--ink-muted)]">{byline}</p>
              {note.uses > 0 && <p className="text-label text-[var(--ink-muted)]">Recalled {note.uses} times · Prompt inclusion unknown</p>}
              {move ? <div ref={moveForm} className="space-y-2">
                <div className="space-y-1 text-label font-medium text-[var(--ink)]">
                  <span className="block">Destination space</span>
                  <Select label="Destination space" align="left" value={move.spaceId} placeholder="Choose a space"
                    onChange={(spaceId: string) => setPromotion({ ...move, spaceId })}
                    options={spaces.map((space) => ({ id: space.id!, label: space.name ?? 'Space' }))} />
                </div>
                <p className="text-label text-[var(--ink-secondary)]">The note will move out of Agent Memory.</p>
                <div className="flex flex-wrap justify-end gap-2">
                  <Button variant="quiet" size="sm" disabled={busy} onClick={() => setPromotion(undefined)}>Cancel</Button>
                  <Button variant="accent" size="sm" disabled={busy || !move.spaceId} onClick={() => void confirmPromotion()}>Confirm move</Button>
                </div>
              </div> : <>
                {canPin && <div className="flex flex-wrap items-center gap-1">
                  <Button variant="quiet" size="sm" icon="pencil" onClick={() => void edit(note)}>Edit</Button>
                  <Button variant="danger" size="sm" onClick={() => void remove(note)}>Delete</Button>
                </div>}
                <div className="flex flex-wrap items-center gap-1">
                  {source && onSource ? <Button variant="quiet" size="sm" onClick={() => onSource(source)}>Open source</Button>
                    : <p className="break-all text-label text-[var(--ink-muted)]">{note.promoted_from ? 'Promoted from Agent Memory' : note.source ? `Source ${note.source.chat_id}` : 'Source unknown'}</p>}
                  {!readOnly && note.scope === 'agent' && note.state === 'saved' && spaces.length > 0
                    && <Button variant="quiet" size="sm" onClick={() => void startPromotion(note)}>Promote to Space Memory</Button>}
                </div>
                {note.evidence && <p className="break-all text-label text-[var(--ink-muted)]">Evidence · {note.evidence.reference}</p>}
                {!readOnly && awaitingReview && <div className="space-y-2">
                  <p className="text-label text-[var(--ink-secondary)]">Proposed for {destination?.name || 'this space'}</p>
                  <div className="flex flex-wrap gap-2">
                    <Button variant="accent" size="sm" disabled={busy} onClick={() => void review(note, 'approve')}>Approve sharing</Button>
                    <Button variant="quiet" size="sm" icon="x" disabled={busy} onClick={() => void review(note, 'reject')}>Reject</Button>
                  </div>
                </div>}
              </>}
            </>}
          </div>}
        </li>;
      })}
    </ul>}

    {undo && <div role="status" className="flex items-center justify-between gap-2 rounded-ds-md bg-[var(--surface-subtle)] px-3 py-2 text-body-sm text-[var(--ink-secondary)]">
      <span className="truncate">Deleted “{undo.note.title}”</span>
      <Button variant="ghost" size="sm" onClick={() => { clearTimeout(undo.timer); setUndo(undefined); }}>Undo</Button>
    </div>}
  </div>;
}

function NoteEditor({ note, onSave, onCancel }: { note: Note; onSave: (title: string, body: string) => void; onCancel: () => void }) {
  const [title, setTitle] = useState(note.title);
  const [body, setBody] = useState(note.body);
  return <div className="space-y-2">
    <input data-ds-raw="aria-label" type="text" aria-label="Note title" value={title} maxLength={128} onChange={(event) => setTitle(event.target.value)} className={FIELD} />
    <textarea data-ds-raw="multiline" rows={3} aria-label="Note details" value={body} maxLength={4000} onChange={(event) => setBody(event.target.value)} className={`${FIELD} resize-none`} />
    <div className="flex justify-end gap-2">
      <Button variant="quiet" size="sm" onClick={onCancel}>Cancel</Button>
      <Button variant="accent" size="sm" icon="check" onClick={() => onSave(title.trim() || note.title, body.trim() || note.body)}>Save</Button>
    </div>
  </div>;
}
