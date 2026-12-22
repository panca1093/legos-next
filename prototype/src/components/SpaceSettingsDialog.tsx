import { useEffect, useRef, useState } from 'react';
import { Check, Layers, X } from 'lucide-react';
import type { WorkspaceSpace } from '../types/studio';
import { BTN, FOCUS } from './OnboardingV3';
import { colors, emblemTokens, field, fields, footer, frame, header, label } from './AddSpaceModal';

export function SpaceSettingsDialog({ space, dark, onClose, onSave }: {
  space: WorkspaceSpace;
  dark: boolean;
  onClose: () => void;
  onSave: (space: WorkspaceSpace) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const theme = dark ? 'dark' : 'light';
  const current = colors.find((name) => Object.values(emblemTokens[`emblem-${name}`]).includes(space.color)) ?? 'teal';
  const [name, setName] = useState(space.name);
  const [description, setDescription] = useState(space.description);
  const [color, setColor] = useState<(typeof colors)[number]>(current);
  const ink = emblemTokens['emblem-ink'][theme];
  useEffect(() => { dialog.current?.showModal(); }, []);

  function submit(event: React.FormEvent) {
    event.preventDefault();
    if (!name.trim()) return;
    onSave({ ...space, name: name.trim(), description: description.trim(), color: emblemTokens[`emblem-${color}`][theme] });
    onClose();
  }

  return <dialog ref={dialog} className={frame} aria-labelledby="prototype-space-settings-title" onCancel={(event) => {
    event.preventDefault();
    onClose();
  }}>
    <form className="flex max-h-[90dvh] flex-col" onSubmit={submit}>
      <header className={header}>
        <h2 id="prototype-space-settings-title" className="flex items-center gap-2 text-title font-semibold"><Layers size={18} />Space settings</h2>
        <button type="button" className={BTN.ghost} aria-label="Close" onClick={onClose}><X size={16} /></button>
      </header>
      <div className={fields}>
        <div className="grid grid-cols-[auto_minmax(0,1fr)] items-end gap-3">
          <span aria-hidden className="grid h-10 w-10 place-items-center rounded-ds-md text-body font-semibold" style={{ backgroundColor: emblemTokens[`emblem-${color}`][theme], color: ink }}>
            {space.icon}
          </span>
          <label className={label}>Space name
            <input className={field} maxLength={64} value={name} onChange={(event) => setName(event.target.value)} />
          </label>
        </div>
        <div role="radiogroup" aria-label="Color" className="flex items-center gap-2 text-label font-medium text-[var(--muted)]">
          <span className="mr-1">Color</span>
          {colors.map((item) => <button key={item} type="button" role="radio" aria-label={item} aria-checked={color === item} onClick={() => setColor(item)}
            className={`grid h-[22px] w-[22px] place-items-center rounded-full ${FOCUS} ${color === item ? 'outline outline-offset-2 outline-[var(--ink)]' : ''}`}
            style={{ backgroundColor: emblemTokens[`emblem-${item}`][theme], color: ink }}>
            {color === item && <Check size={12} />}
          </button>)}
        </div>
        <label className={label}>Description (optional)
          <input className={field} maxLength={280} value={description} onChange={(event) => setDescription(event.target.value)} />
        </label>
      </div>
      <footer className={footer}>
        <span />
        <div className="flex gap-2">
          <button type="button" className={BTN.ghost} onClick={onClose}>Cancel</button>
          <button type="submit" className={BTN.accent} disabled={!name.trim()}>Save</button>
        </div>
      </footer>
    </form>
  </dialog>;
}
