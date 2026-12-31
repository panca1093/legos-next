import { createContext, useContext, useEffect, useId, useRef, useState } from 'react';
import { FileText, Folder, Image as ImageIcon } from 'lucide-react';
import { IconButton } from 'virtual:legos-design-system';
import type { Client } from '../../lib/client';
import { contentOf, isImage, isPicture } from '../../lib/files';
import './composer.css';

/** `id` tells two files of the same name apart. */
export type ViewedFile = { id?: string; name: string; size?: number; kind?: 'file' | 'folder'; load?: () => Promise<Blob> };
/** The server whose stored files are shown. */
export const FilesFrom = createContext<Client | undefined>(undefined);

const sizeOf = (bytes: number) => bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${Math.ceil(bytes / 1024)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

type Content = { state: 'loading' | 'failed' | 'ready'; url?: string; text?: string; cut?: boolean };

/** What a file holds, read when `wanted`, and again when `attempt` changes. */
function useContent(file: ViewedFile, wanted: boolean, attempt: number): Content {
  const [content, setContent] = useState<Content>({ state: 'loading' });
  const load = useRef(file.load);
  load.current = file.load;
  useEffect(() => {
    if (!wanted || !load.current) return;
    let url = '', alive = true;
    setContent({ state: 'loading' });
    load.current().then(async (blob) => {
      const words = await contentOf(file.name, blob);
      if (!alive) return;
      if (isImage(file.name)) url = URL.createObjectURL(blob);
      setContent({ state: 'ready', url, ...words });
    }).catch(() => { if (alive) setContent({ state: 'failed' }); });
    return () => { alive = false; if (url) URL.revokeObjectURL(url); };
  }, [file.id, file.name, wanted, attempt]);
  return content;
}

/** A file as a picture or a named tile; a click shows what it holds. */
export function FileView({ file, small, onRemove }: { file: ViewedFile; small?: boolean; onRemove?: () => void }) {
  const [open, setOpen] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const picture = isPicture(file.name, file.kind) && Boolean(file.load);
  const content = useContent(file, picture || open, attempt);
  // A file that only has the name of a picture stays a named tile.
  const [broken, setBroken] = useState('');
  const shown = picture && content.state === 'ready' && content.url !== broken && content.url;
  const Mark = file.kind === 'folder' ? Folder : isImage(file.name) ? ImageIcon : FileText;
  const words = <><Mark size={14} aria-hidden /><span>{file.name}</span>{file.size !== undefined && <small>{sizeOf(file.size)}</small>}</>;
  return <li className="file-view" data-small={small || undefined}>
    {file.load && file.kind !== 'folder' ? <button type="button" data-ds-raw="the picture or name of a file is the button" className={shown ? 'file-view-picture' : 'file-view-tile'} aria-label={`Preview ${file.name}`} title={file.name} onClick={() => { if (content.state === 'failed') setAttempt((count) => count + 1); setOpen(true); }}>
      {shown ? <img src={shown} alt="" onError={() => setBroken(shown)} /> : words}</button> : <span className="file-view-tile">{words}</span>}
    {onRemove && <IconButton icon="x" label={`Remove ${file.name}`} size="sm" onClick={onRemove} />}
    {open && <FileDialog file={file} content={content} onClose={() => setOpen(false)} />}
  </li>;
}

function FileDialog({ file, content, onClose }: { file: ViewedFile; content: Content; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useId();
  useEffect(() => { dialog.current?.showModal(); }, []);
  return <dialog ref={dialog} className="workspace-dialog studio-workspace-dialog file-dialog" aria-labelledby={title}
    onCancel={(event) => { event.preventDefault(); event.stopPropagation(); onClose(); }} onClick={(event) => { event.stopPropagation(); if (event.target === dialog.current) onClose(); }}>
    <header className="workspace-dialog-header">
      <h2 id={title} className="title">{file.name}</h2>
      <IconButton icon="x" label="Close preview" size="sm" onClick={onClose} />
    </header>
    <div className="file-dialog-body">
      {content.state === 'loading' ? <p role="status">Loading…</p> : content.state === 'failed' ? <p role="alert">The file could not be read.</p>
        : content.url ? <img src={content.url} alt={file.name} />
          : content.text !== undefined ? <><pre>{content.text}</pre>{content.cut && <p>Only the first part is shown.</p>}</>
            : <p>No preview for this kind of file. The agent gets it as it is.</p>}
    </div>
  </dialog>;
}

export function FileViews({ files, small }: { files?: ViewedFile[]; small?: boolean }) {
  return files?.length ? <ul className="file-views" aria-label="Attached files">{files.map((file, index) => <FileView key={file.id || `${index}:${file.name}`} file={file} small={small} />)}</ul> : null;
}

/** The files of a chat message, which the server keeps under the message. */
export function SentFiles({ message }: { message: { id?: string; parts: { type: string; name?: string; kind?: string; size?: number; index?: number }[] } }) {
  const api = useContext(FilesFrom);
  return <FileViews files={message.parts.filter(({ type }) => type === 'attachment').map(({ name, kind, size, index }) => ({
    id: `${message.id}/${index}`, name: name || 'File', size, kind: kind === 'folder' ? 'folder' : 'file',
    load: api && message.id && index !== undefined ? () => api.file(`/messages/${message.id}/files/${index}`) : undefined,
  }))} />;
}
