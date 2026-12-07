import { Check, Pencil, Pin, Plus, Trash2, User } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { errorText, type Client, type Schema } from '../lib/client';
import { AgentIcon } from './AgentIcon';

type Note = Schema['MemoryNote'];
export type MemoryScope = { scope: 'space' | 'agent'; id: string; label: string };

const UNDO_MS = 10_000;

function ago(iso: string) {
  const minutes = Math.max(0, Math.round((Date.now() - Date.parse(iso)) / 60_000));
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  return hours < 24 ? `${hours} h ago` : `${Math.round(hours / 24)} d ago`;
}

export function MemoryPanel({ api, target, agents, refresh, onError }: {
  api: Client; target: MemoryScope; agents: Schema['Agent'][]; refresh: number; onError: (message: string) => void;
}) {
  const [notes, setNotes] = useState<Note[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState({ title: '', body: '' });
  const [open, setOpen] = useState('');
  const [editing, setEditing] = useState<{ id: string; etag: string }>();
  const [undo, setUndo] = useState<{ note: Note; timer: ReturnType<typeof setTimeout> }>();
  const undoRef = useRef(undo);
  undoRef.current = undo;

  const load = useCallback(async () => {
    const { data } = await api.request<{ items?: Note[] }>(`/memory?scope=${target.scope}&scope_id=${target.id}`);
    setNotes(data.items || []);
    setLoaded(true);
  }, [api, target.scope, target.id]);

  useEffect(() => { void load().catch((error) => onError(errorText(error))); }, [load, refresh, onError]);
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

  const visible = notes.filter((note) => note.id !== undo?.note.id);

  return <div className="space-y-3.5">
    <div className="flex items-center justify-between">
      <div>
        <div className="font-display text-sm font-semibold text-[var(--ink)]">{target.label}</div>
        <div className="text-xs text-[var(--ink-muted)]">{visible.length} {visible.length === 1 ? 'note' : 'notes'}</div>
      </div>
      <button type="button" aria-expanded={adding} onClick={() => setAdding(!adding)}
        className="flex items-center gap-1 rounded-md border border-[var(--border-subtle)] px-2.5 py-1 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]">
        <Plus className="h-3.5 w-3.5" aria-hidden />Add
      </button>
    </div>

    {adding && <form onSubmit={add} className="space-y-2 rounded-xl border border-[var(--accent)] bg-[var(--surface-subtle)] p-3">
      <input type="text" aria-label="Note title" value={draft.title} maxLength={128} placeholder="Rule or convention title…"
        onChange={(event) => setDraft({ ...draft, title: event.target.value })}
        className="w-full rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
      <textarea rows={3} aria-label="Note details" value={draft.body} maxLength={4000} placeholder="Details every agent here should remember…"
        onChange={(event) => setDraft({ ...draft, body: event.target.value })}
        className="w-full resize-none rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
      <div className="flex justify-end gap-1.5">
        <button type="button" onClick={() => setAdding(false)} className="rounded-md px-2.5 py-1 text-xs text-[var(--ink-muted)] hover:text-[var(--ink)]">Cancel</button>
        <button type="submit" className="rounded-md bg-[var(--accent)] px-3 py-1 text-xs font-medium text-[var(--on-accent)]">Save note</button>
      </div>
    </form>}

    <div className="space-y-2">
      {loaded && !visible.length && <div className="rounded-xl border border-dashed border-[var(--border-strong)] p-4 text-center text-xs text-[var(--ink-muted)]">
        No memory notes saved yet. Add conventions your agents should always follow.
      </div>}
      {visible.map((note) => {
        const author = agents.find((agent) => `agent:${agent.id}` === note.saved_by);
        const isOpen = open === note.id;
        return <div key={note.id} className={`rounded-xl border transition-colors ${isOpen ? 'border-[var(--border-strong)] bg-[var(--surface-subtle)]' : 'border-[var(--border-subtle)] bg-[var(--surface)]'}`}>
          <button type="button" aria-expanded={isOpen} onClick={() => setOpen(isOpen ? '' : note.id)} className="flex w-full items-start gap-2.5 p-3 text-left">
            {author ? <AgentIcon agent={author} size="sm" className="mt-0.5" /> :
              <span aria-hidden className="mt-0.5 inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-[var(--surface-3)] text-[var(--ink-secondary)]"><User className="h-3 w-3" /></span>}
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-2">
                <span className="truncate text-xs font-semibold text-[var(--ink)]">{note.title}</span>
                {note.pinned && <Pin className="h-3 w-3 shrink-0 text-[var(--accent)]" aria-label="Pinned" />}
                {note.state === 'pending' && <span className="text-xs font-medium text-[var(--warn)]">Pending</span>}
              </div>
              <div className="mt-0.5 text-xs text-[var(--ink-muted)]">{target.scope === 'space' ? 'Space' : 'Agent'} · {ago(note.created_at)}</div>
            </div>
          </button>
          {isOpen && <div className="space-y-2.5 border-t border-[var(--border-subtle)] px-3 py-3">
            {editing?.id === note.id ? <NoteEditor note={note} onCancel={() => setEditing(undefined)}
              onSave={(title, body) => void patch(note, { title, body }, editing.etag).then((ok) => ok && setEditing(undefined))} /> : <>
              <p className="whitespace-pre-wrap text-xs leading-5 text-[var(--ink-secondary)]">{note.body}</p>
              <div className="flex items-center justify-between pt-1 text-xs text-[var(--ink-muted)]">
                <span>By {author?.name || 'you'} · used {note.uses}×</span>
                <div className="flex items-center gap-2">
                  <button type="button" onClick={() => void patch(note, { pinned: !note.pinned })} className="flex items-center gap-1 text-[var(--ink-secondary)] hover:text-[var(--ink)]">
                    <Pin className="h-3 w-3" aria-hidden />{note.pinned ? 'Unpin' : 'Pin'}
                  </button>
                  <button type="button" onClick={() => void edit(note)} className="flex items-center gap-1 text-[var(--ink-secondary)] hover:text-[var(--ink)]">
                    <Pencil className="h-3 w-3" aria-hidden />Edit
                  </button>
                  <button type="button" onClick={() => void remove(note)} className="flex items-center gap-1 text-[var(--danger)] hover:underline">
                    <Trash2 className="h-3 w-3" aria-hidden />Delete
                  </button>
                </div>
              </div>
            </>}
          </div>}
        </div>;
      })}
    </div>

    {undo && <div role="status" className="flex items-center justify-between rounded-xl border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-xs text-[var(--ink-secondary)]">
      <span className="truncate">Deleted “{undo.note.title}”</span>
      <button type="button" className="font-medium text-[var(--accent)] hover:underline" onClick={() => { clearTimeout(undo.timer); setUndo(undefined); }}>Undo</button>
    </div>}
  </div>;
}

function NoteEditor({ note, onSave, onCancel }: { note: Note; onSave: (title: string, body: string) => void; onCancel: () => void }) {
  const [title, setTitle] = useState(note.title);
  const [body, setBody] = useState(note.body);
  return <div className="space-y-2">
    <input type="text" aria-label="Note title" value={title} maxLength={128} onChange={(event) => setTitle(event.target.value)}
      className="w-full rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs font-medium text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
    <textarea rows={3} aria-label="Note details" value={body} maxLength={4000} onChange={(event) => setBody(event.target.value)}
      className="w-full resize-none rounded-md border border-[var(--border-subtle)] bg-[var(--surface)] px-2.5 py-1.5 text-xs leading-5 text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
    <div className="flex justify-end gap-1.5">
      <button type="button" onClick={onCancel} className="rounded-md px-2.5 py-1 text-xs text-[var(--ink-muted)]">Cancel</button>
      <button type="button" onClick={() => onSave(title.trim() || note.title, body.trim() || note.body)}
        className="flex items-center gap-1 rounded-md bg-[var(--accent)] px-2.5 py-1 text-xs font-medium text-[var(--on-accent)]"><Check className="h-3 w-3" aria-hidden />Save</button>
    </div>
  </div>;
}
