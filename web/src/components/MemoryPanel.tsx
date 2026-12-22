import { Pencil, Pin, Plus, Trash2, User } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { errorText, type Client, type Schema } from '../lib/client';
import { Button } from 'virtual:legos-design-system';
import { AgentIcon } from './AgentIcon';

type Note = Schema['MemoryNote'];
export type MemorySource = { chat_id: string; chat_kind: 'session' | 'agent' | 'issue'; turn_id: string; goal_id?: string; agent_id?: string };
export type MemoryScope = { scope: 'space' | 'agent'; id: string; label: string };

const UNDO_MS = 10_000;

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
};

export function MemoryPanel(props: Props) {
  return <ScopeMemory key={`${props.target.scope}:${props.target.id}`} {...props} />;
}

function ScopeMemory({ api, target, agents, refresh, onError, spaces = [], onSource, selectedNoteId, readOnly, includeOutgoingReviews = true }: Props) {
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

  return <div className="space-y-4">
    <div className="flex items-center justify-between">
      <div>
        <div className="font-display text-body font-semibold text-[var(--ink)]">{target.label}</div>
        {status === 'ready' && <div className="text-label text-[var(--ink-muted)]">{saved} saved{pending > 0 && ` · ${pending} pending`}{reviews.length > 0 && ` · ${reviews.length} awaiting review`}</div>}
      </div>
      {!readOnly && <button type="button" aria-expanded={adding} onClick={() => setAdding(!adding)}
        className="flex items-center gap-1 rounded-ds-sm border border-[var(--border-subtle)] px-3 py-1 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]">
        <Plus className="h-3.5 w-3.5" aria-hidden />Add
      </button>}
    </div>

    {adding && <form onSubmit={add} className="space-y-2 rounded-ds-md border border-[var(--accent)] bg-[var(--surface-subtle)] p-3">
      <input data-ds-raw="aria-label" type="text" aria-label="Note title" value={draft.title} maxLength={128} placeholder="Rule or convention title…"
        onChange={(event) => setDraft({ ...draft, title: event.target.value })}
        className="w-full rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
      <textarea data-ds-raw="multiline" rows={3} aria-label="Note details" value={draft.body} maxLength={4000} placeholder="Reusable lesson…"
        onChange={(event) => setDraft({ ...draft, body: event.target.value })}
        className="w-full resize-none rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
      <div className="flex justify-end gap-2">
        <button type="button" onClick={() => setAdding(false)} className="rounded-ds-sm px-3 py-1 text-label text-[var(--ink-muted)] hover:text-[var(--ink)]">Cancel</button>
        <Button variant="accent" size="sm" type="submit">Save note</Button>
      </div>
    </form>}

    {status === 'loading' && <p role="status" className="text-label text-[var(--ink-muted)]">Loading memory…</p>}
    {status === 'failed' && <div role="alert" className="space-y-2">
      <p className="text-label text-[var(--danger)]">Could not load memory. {loadError}</p>
      <Button variant="ghost" size="sm" onClick={() => { setStatus('loading'); void load(); }}>Retry</Button>
    </div>}
    {status === 'ready' && <div className="space-y-2">
      {!visible.length && !reviews.length && <div className="rounded-ds-md border border-dashed border-[var(--border-strong)] p-4 text-center text-label text-[var(--ink-muted)]">
        No memories saved
      </div>}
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
        return <div key={note.id} className={`rounded-ds-md border transition-colors ${isOpen ? 'border-[var(--border-strong)] bg-[var(--surface-subtle)]' : 'border-[var(--border-subtle)] bg-[var(--surface)]'}`}>
          <button type="button" aria-expanded={isOpen} onClick={() => setOpen(isOpen ? '' : note.id)} className="flex w-full items-start gap-3 p-3 text-left">
            {author ? <AgentIcon agent={author} size="sm" className="mt-1" /> :
              <span aria-hidden className="mt-1 inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-ds-sm bg-[var(--surface-3)] text-[var(--ink-secondary)]"><User className="h-3 w-3" /></span>}
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-2">
                <span className={`min-w-0 text-label font-semibold text-[var(--ink)] ${move ? 'break-words' : 'truncate'}`}>{displayedNote.title}</span>
                {note.pinned && <Pin className="h-3 w-3 shrink-0 text-[var(--accent)]" aria-label="Pinned" />}
                {note.state === 'pending' && <span className="text-label font-medium text-[var(--warn)]">{awaitingReview ? 'Pending review' : 'Pending'}</span>}
                {note.state === 'saved' && <span className="text-label text-[var(--ink-secondary)]">{note.uses > 0 ? 'Saved · Recalled' : 'Saved'}</span>}
              </div>
              <div className="mt-1 text-label text-[var(--ink-muted)]">{note.scope === 'space' ? destination?.name || 'Space' : 'Agent'} · {ago(note.created_at)}</div>
            </div>
          </button>
          {isOpen && <div className="space-y-3 border-t border-[var(--border-subtle)] px-3 py-3">
            {editing?.id === note.id ? <NoteEditor note={note} onCancel={() => setEditing(undefined)}
              onSave={(title, body) => void patch(note, { title, body }, editing.etag).then((ok) => ok && setEditing(undefined))} /> : <>
              <p className="whitespace-pre-wrap break-words text-label leading-5 text-[var(--ink-secondary)]">{displayedNote.body}</p>
              <p className="break-words text-label text-[var(--ink-muted)]">{byline}</p>
              {note.uses > 0 && <p className="text-label text-[var(--ink-muted)]">Recalled {note.uses} times · Prompt inclusion unknown</p>}
              {move ? <div className="space-y-3 border-t border-[var(--border-subtle)] pt-3">
                <label className="block space-y-1 text-label text-[var(--ink)]">
                  <span className="font-medium">Destination space</span>
                  <select autoFocus className="block w-full rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface)] p-2"
                    value={move.spaceId} onChange={(event) => setPromotion({ ...move, spaceId: event.target.value })}>
                    <option value="">Choose a space</option>
                    {spaces.map((space) => <option key={space.id} value={space.id}>{space.name}</option>)}
                  </select>
                </label>
                <p className="text-label text-[var(--ink-secondary)]">The note will move out of Agent Memory.</p>
                <div className="flex flex-wrap justify-end gap-2">
                  <Button variant="ghost" size="sm" disabled={busy} onClick={() => setPromotion(undefined)}>Cancel</Button>
                  <Button variant="accent" size="sm" disabled={busy || !move.spaceId} onClick={() => void confirmPromotion()}>Confirm move</Button>
                </div>
              </div> : <>
                {!readOnly && !awaitingReview && <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-label">
                  <button type="button" onClick={() => void patch(note, { pinned: !note.pinned })} className="flex items-center gap-1 text-[var(--ink-secondary)] hover:text-[var(--ink)]">
                    <Pin className="h-3 w-3" aria-hidden />{note.pinned ? 'Unpin' : 'Pin'}
                  </button>
                  <button type="button" onClick={() => void edit(note)} className="flex items-center gap-1 text-[var(--ink-secondary)] hover:text-[var(--ink)]">
                    <Pencil className="h-3 w-3" aria-hidden />Edit
                  </button>
                  <button type="button" onClick={() => void remove(note)} className="flex items-center gap-1 text-[var(--danger)] hover:underline">
                    <Trash2 className="h-3 w-3" aria-hidden />Delete
                  </button>
                </div>}
                <div className="flex flex-wrap items-center gap-1">
                  {source && onSource ? <Button variant="ghost" size="sm" onClick={() => onSource(source)}>Open source</Button>
                    : <p className="break-all text-label text-[var(--ink-muted)]">{note.promoted_from ? 'Promoted from Agent Memory' : note.source ? `Source ${note.source.chat_id}` : 'Source unknown'}</p>}
                  {!readOnly && note.scope === 'agent' && note.state === 'saved' && spaces.length > 0
                    && <Button variant="ghost" size="sm" onClick={() => void startPromotion(note)}>Promote to Space Memory</Button>}
                </div>
                {note.evidence && <p className="break-all text-label text-[var(--ink-muted)]">Evidence · {note.evidence.reference}</p>}
                {!readOnly && awaitingReview && <div className="space-y-2">
                  <p className="text-label text-[var(--ink-secondary)]">Proposed for {destination?.name || 'this space'}</p>
                  <div className="flex flex-wrap gap-2">
                    <Button variant="ghost" size="sm" disabled={busy} onClick={() => void review(note, 'reject')}>Reject</Button>
                    <Button variant="accent" size="sm" disabled={busy} onClick={() => void review(note, 'approve')}>Approve sharing</Button>
                  </div>
                </div>}
              </>}
            </>}
          </div>}
        </div>;
      })}
    </div>}

    {undo && <div role="status" className="flex items-center justify-between rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink-secondary)]">
      <span className="truncate">Deleted “{undo.note.title}”</span>
      <button type="button" className="font-medium text-[var(--accent)] hover:underline" onClick={() => { clearTimeout(undo.timer); setUndo(undefined); }}>Undo</button>
    </div>}
  </div>;
}

function NoteEditor({ note, onSave, onCancel }: { note: Note; onSave: (title: string, body: string) => void; onCancel: () => void }) {
  const [title, setTitle] = useState(note.title);
  const [body, setBody] = useState(note.body);
  return <div className="space-y-2">
    <input data-ds-raw="aria-label" type="text" aria-label="Note title" value={title} maxLength={128} onChange={(event) => setTitle(event.target.value)}
      className="w-full rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-label font-medium text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
    <textarea data-ds-raw="multiline" rows={3} aria-label="Note details" value={body} maxLength={4000} onChange={(event) => setBody(event.target.value)}
      className="w-full resize-none rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-label leading-5 text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
    <div className="flex justify-end gap-2">
      <button type="button" onClick={onCancel} className="rounded-ds-sm px-3 py-1 text-label text-[var(--ink-muted)]">Cancel</button>
      <Button variant="accent" size="sm" icon="check" onClick={() => onSave(title.trim() || note.title, body.trim() || note.body)}>Save</Button>
    </div>
  </div>;
}
