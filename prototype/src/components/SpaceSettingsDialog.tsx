import { useEffect, useRef, useState } from 'react';
import { Layers, X } from 'lucide-react';
import type { WorkspaceSpace } from '../types/studio';
import { BTN } from './OnboardingV3';
import { SpaceIdentityFields, colors, emblemTokens, fields, footer, frame, header } from './AddSpaceModal';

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
        <SpaceIdentityFields theme={theme} badge={space.icon} name={name} onName={setName}
          color={color} onColor={setColor} description={description} onDescription={setDescription} />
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
