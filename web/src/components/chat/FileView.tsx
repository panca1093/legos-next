import { useEffect, useId, useRef, useState } from 'react';
import { FileText, Folder, Image as ImageIcon } from 'lucide-react';
import { IconButton } from 'virtual:legos-design-system';
import './composer.css';

export type ViewedFile = { name: string; size?: number; kind?: 'file' | 'folder'; load?: () => Promise<Blob> };

// SVG is left out: it can carry scripts.
const IMAGE = /\.(png|jpe?g|gif|webp)$/i;
const TEXT = /\.(txt|md|csv|json|ya?ml|toml|log|sql|go|rs|ts|tsx|js|jsx|css|html|py|sh)$/i;
const TEXT_LIMIT = 200_000;
const sizeOf = (bytes: number) => bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${Math.ceil(bytes / 1024)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

type Content = { state: 'loading' | 'failed' | 'ready'; url?: string; text?: string; cut?: boolean };

/** What a file holds, read once when `wanted`. */
function useContent(file: ViewedFile, wanted: boolean): Content {
  const [content, setContent] = useState<Content>({ state: 'loading' });
  const load = useRef(file.load);
  load.current = file.load;
  useEffect(() => {
    if (!wanted || !load.current) return;
    let url = '', alive = true;
    setContent({ state: 'loading' });
    load.current().then(async (blob) => {
      if (IMAGE.test(file.name)) url = URL.createObjectURL(blob);
      const text = TEXT.test(file.name) ? await blob.slice(0, TEXT_LIMIT).text() : undefined;
      if (alive) setContent({ state: 'ready', url, text, cut: blob.size > TEXT_LIMIT });
      else if (url) URL.revokeObjectURL(url);
    }).catch(() => { if (alive) setContent({ state: 'failed' }); });
    return () => { alive = false; if (url) URL.revokeObjectURL(url); };
  }, [file.name, wanted]);
  return content;
}

/** A file as a picture or a named tile; a click shows what it holds. */
export function FileView({ file, small, onRemove }: { file: ViewedFile; small?: boolean; onRemove?: () => void }) {
  const [open, setOpen] = useState(false);
  const picture = file.kind !== 'folder' && IMAGE.test(file.name) && Boolean(file.load);
  const content = useContent(file, picture || open);
  const shown = picture && content.state === 'ready' && content.url;
  const Mark = file.kind === 'folder' ? Folder : IMAGE.test(file.name) ? ImageIcon : FileText;
  const words = <><Mark size={14} aria-hidden /><span>{file.name}</span>{file.size !== undefined && <small>{sizeOf(file.size)}</small>}</>;
  return <li className="file-view" data-small={small || undefined}>
    {file.load && file.kind !== 'folder' ? <button type="button" data-ds-raw="the picture or name of a file is the button" className={shown ? 'file-view-picture' : 'file-view-tile'} aria-label={`Preview ${file.name}`} title={file.name} onClick={() => setOpen(true)}>
      {shown ? <img src={shown} alt="" /> : words}</button> : <span className="file-view-tile">{words}</span>}
    {onRemove && <IconButton icon="x" label={`Remove ${file.name}`} size="sm" onClick={onRemove} />}
    {open && <FileDialog file={file} content={content} onClose={() => setOpen(false)} />}
  </li>;
}

function FileDialog({ file, content, onClose }: { file: ViewedFile; content: Content; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useId();
  useEffect(() => { dialog.current?.showModal(); }, []);
  return <dialog ref={dialog} className="workspace-dialog studio-workspace-dialog file-dialog" aria-labelledby={title}
    onCancel={(event) => { event.preventDefault(); onClose(); }} onClick={(event) => { if (event.target === dialog.current) onClose(); }}>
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
  return files?.length ? <ul className="file-views" aria-label="Attached files">{files.map((file, index) => <FileView key={`${index}:${file.name}`} file={file} small={small} />)}</ul> : null;
}
