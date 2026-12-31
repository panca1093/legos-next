import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { FolderOpen, Paperclip, Plus } from 'lucide-react';
import type { Schema } from '../../lib/client';
import { FileView } from './FileView';
import './composer.css';

export type Attachment = NonNullable<Schema['ChatInput']['attachments']>[number];
export type FileSelection = { name: string; kind: 'file' | 'folder'; files: { path: string; file: File }[] };

function read(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',')[1] || '');
    reader.onerror = () => reject(new Error(`Could not read ${file.name}`));
    reader.readAsDataURL(file);
  });
}

export function encodeAttachments(selections: FileSelection[]): Promise<Attachment[]> {
  return Promise.all(selections.map(async ({ name, kind, files }) => ({
    name, kind,
    files: await Promise.all(files.map(async ({ path, file }) => ({ path, data: await read(file) }))),
  })));
}

export function useGrowingComposer(draft: string) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const fit = useCallback(() => {
    const area = ref.current;
    if (!area) return;
    area.style.height = 'auto';
    if (area.scrollHeight) area.style.height = `${area.scrollHeight}px`;
  }, []);
  useLayoutEffect(fit, [draft, fit]);
  useEffect(() => {
    const area = ref.current;
    if (!area) return;
    let width = area.clientWidth;
    const observer = new ResizeObserver(() => {
      if (area.clientWidth === width) return;
      width = area.clientWidth;
      fit();
    });
    observer.observe(area);
    return () => observer.disconnect();
  }, [fit]);
  return ref;
}

// Two pasted pictures may carry the same name, so a selection is told apart by itself.
const ids = new WeakMap<FileSelection, string>();
const idOf = (file: FileSelection) => ids.get(file) || (ids.set(file, crypto.randomUUID()), ids.get(file)!);

export function AttachmentList({ files, disabled, onChange }: {
  files: FileSelection[]; disabled: boolean; onChange: (files: FileSelection[]) => void;
}) {
  return files.length > 0 && <ul className="composer-files" aria-label="Attached files">
    {files.map((file, index) => <FileView key={idOf(file)} small
      file={{ id: idOf(file), name: file.name, kind: file.kind, size: file.files.reduce((total, entry) => total + entry.file.size, 0), load: async () => file.files[0].file }}
      onRemove={disabled ? undefined : () => onChange(files.filter((_, i) => i !== index))} />)}
  </ul>;
}

export function AttachmentPicker({ files, disabled, onChange, onError }: {
  files: FileSelection[]; disabled: boolean; onChange: (files: FileSelection[]) => void; onError: (error: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  useEffect(() => { folderInput.current?.setAttribute('webkitdirectory', ''); }, []);
  useEffect(() => {
    if (!open) return;
    function dismiss(event: PointerEvent) {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    }
    document.addEventListener('pointerdown', dismiss);
    return () => document.removeEventListener('pointerdown', dismiss);
  }, [open]);

  function addFiles(input: HTMLInputElement, folder: boolean) {
    const picked = Array.from(input.files || []);
    input.value = '';
    if (!picked.length) return;
    const added: FileSelection[] = folder ? [{
      name: picked[0].webkitRelativePath.split('/')[0],
      kind: 'folder',
      files: picked.map((file) => ({ path: file.webkitRelativePath.split('/').slice(1).join('/'), file })),
    }] : picked.map((file) => ({ name: file.name, kind: 'file', files: [{ path: file.name, file }] }));
    const next = [...files, ...added];
    const all = next.flatMap((item) => item.files);
    if (next.length > 6 || all.length > 128 || all.reduce((total, entry) => total + entry.file.size, 0) > 8 * 1024 * 1024) {
      onError('Attach up to six selections, 128 files and 8 MiB total');
      return;
    }
    onError('');
    onChange(next);
  }

  function pick(input: HTMLInputElement | null) {
    input?.click();
    setOpen(false);
    trigger.current?.focus();
  }

  return <div className="composer-attachments" ref={root}
    onBlur={(event) => { if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}
    onKeyDown={(event) => {
      if (event.key !== 'Escape' || !open) return;
      event.stopPropagation();
      setOpen(false);
      trigger.current?.focus();
    }}>
    <input type="file" multiple hidden ref={fileInput} onChange={(event) => addFiles(event.currentTarget, false)} />
    <input type="file" multiple hidden ref={folderInput} onChange={(event) => addFiles(event.currentTarget, true)} />
    <button ref={trigger} type="button" className="icon-button attachment-toggle" aria-label="Attachments" aria-expanded={open}
      title="Attach files or a folder" disabled={disabled} onClick={() => setOpen(!open)}>
      <Plus size={18} aria-hidden />
    </button>
    {open && <div className="attachment-menu">
      <button type="button" className="account-action" onClick={() => pick(fileInput.current)}>
        <Paperclip size={14} aria-hidden />Attach files
      </button>
      <button type="button" className="account-action" onClick={() => pick(folderInput.current)}>
        <FolderOpen size={14} aria-hidden />Attach a folder
      </button>
    </div>}
  </div>;
}
