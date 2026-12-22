import { useEffect, useRef, useState } from 'react';
import { Button, Field, Icon, IconButton } from 'virtual:legos-design-system';
import { emblems, spaceInitials } from './AddSpaceModal';
import { errorText, type Client, type Schema } from '../lib/client';
import './library.css';

export function SpaceSettingsDialog({ api, space, onClose, onSaved }: {
  api: Client;
  space: Schema['Space'] & { id: string };
  onClose: () => void;
  onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState(space.name);
  const [description, setDescription] = useState(space.description || '');
  const [color, setColor] = useState(space.color);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => { dialog.current?.showModal(); }, []);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (saving || !name.trim()) return;
    setSaving(true);
    setError('');
    try {
      const { etag } = await api.request<Schema['Space']>(`/spaces/${space.id}`);
      await api.request(`/spaces/${space.id}`, 'PATCH', { name: name.trim(), description: description.trim(), color }, etag ? { 'If-Match': etag } : undefined);
      onSaved();
      onClose();
    } catch (failure) { setError(errorText(failure)); }
    finally { setSaving(false); }
  }

  return <dialog ref={dialog} className="workspace-dialog studio-workspace-dialog" aria-labelledby="space-settings-title"
    onCancel={(event) => { event.preventDefault(); if (!saving) onClose(); }}>
    <form onSubmit={submit}>
      <header className="workspace-dialog-header">
        <div className="workspace-dialog-title-row">
          <Icon name="spaces" size={18} />
          <h2 id="space-settings-title" className="title">Space settings</h2>
        </div>
        <IconButton icon="x" label="Close" onClick={() => { if (!saving) onClose(); }} />
      </header>
      <div className="workspace-dialog-fields">
        <fieldset className="space-title-row">
          <span className="space-mark space-emblem-preview" data-emblem={color} aria-hidden>{space.icon || spaceInitials(name)}</span>
          <Field label="Space name" value={name} maxLength={64}
            onChange={(event: React.ChangeEvent<HTMLInputElement>) => setName(event.target.value)} />
        </fieldset>
        <fieldset className="space-color-row">
          <span className="dialog-label">Color</span>
          <div className="emblem-swatches" role="radiogroup" aria-label="Color">
            {emblems.map((item) => <button data-ds-raw="color swatch" key={item} type="button" role="radio" aria-checked={color === item} aria-label={item}
              data-emblem={item} onClick={() => setColor(item)}>
              {color === item && <Icon name="check" size={12} stroke={2.6} />}
            </button>)}
          </div>
        </fieldset>
        <Field label="Description (optional)" value={description} maxLength={280}
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => setDescription(event.target.value)} />
      </div>
      <footer className="workspace-dialog-footer">
        {error ? <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p> : <span />}
        <div className="flex gap-2">
          <Button variant="ghost" disabled={saving} onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="accent" disabled={saving || !name.trim()}>{saving ? 'Saving…' : 'Save'}</Button>
        </div>
      </footer>
    </form>
  </dialog>;
}
