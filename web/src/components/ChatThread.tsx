import { useEffect, useRef, useState } from 'react';
import { ArrowUp, CircleAlert, FolderOpen, Loader2, Paperclip, Square, X } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import type { Schema } from '../lib/client';
import type { Message } from '../lib/conversations';

export function PermissionCard({ value, onAnswer }: {
  value: Schema['PermissionRequest']; onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
}) {
  const [pending, setPending] = useState(false);
  const title = value.tool_call?.title;
  const details = (value.tool_call?.rawInput as { command?: unknown } | undefined)?.command;
  return <section className="permission-card">
    <div className="flex items-center gap-2 font-semibold"><CircleAlert size={15} aria-hidden /> {value.state === 'resolved' ? 'Permission resolved' : 'Permission requested'}</div>
    {typeof title === 'string' && <p>{title}</p>}
    {typeof details === 'string' && <code>{details}</code>}
    {value.state === 'resolved' ? <p className="text-[var(--muted)]">
      {value.options?.find((option) => option.optionId === value.selected_option_id)?.name || value.outcome?.replaceAll('_', ' ')}
    </p> : <div className="flex flex-wrap gap-2">
      {value.options?.filter((option) => option.kind !== 'allow_always' || value.can_remember).map((option) =>
        <button className="secondary-button" key={option.optionId} type="button" disabled={pending || !option.optionId}
          onClick={() => {
            if (!value.id || !option.optionId) return;
            setPending(true);
            void onAnswer(value.id, option.optionId, option.kind === 'allow_always').finally(() => setPending(false));
          }}>{option.name || 'Answer'}</button>
      )}
    </div>}
  </section>;
}

type Attachment = NonNullable<Schema['ChatInput']['attachments']>[number];
type Selection = { name: string; kind: 'file' | 'folder'; files: { path: string; file: File }[] };

function read(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',')[1] || '');
    reader.onerror = () => reject(new Error(`Could not read ${file.name}`));
    reader.readAsDataURL(file);
  });
}

type Props = {
  label: string;
  messages: Message[];
  agents: Schema['Agent'][];
  permissions: Schema['PermissionRequest'][];
  busy: boolean;
  canStop: boolean;
  canAttach: boolean;
  headerAction?: React.ReactNode;
  onSend: (text: string, key: string, files: Attachment[]) => Promise<boolean>;
  onStop: () => void;
  onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
};

export function ChatThread({ label, messages, agents, permissions, busy, canStop, canAttach, headerAction, onSend, onStop, onAnswer }: Props) {
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [files, setFiles] = useState<Selection[]>([]);
  const [fileError, setFileError] = useState('');
  const fileInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  useEffect(() => { folderInput.current?.setAttribute('webkitdirectory', ''); }, []);
  const request = useRef<{ text: string; key: string } | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    if (follow.current && scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [messages]);

  function addFiles(input: HTMLInputElement, folder: boolean) {
    const picked = Array.from(input.files || []);
    input.value = '';
    if (!picked.length) return;
    const added: Selection[] = folder ? [{
      name: picked[0].webkitRelativePath.split('/')[0],
      kind: 'folder',
      files: picked.map((file) => ({ path: file.webkitRelativePath.split('/').slice(1).join('/'), file })),
    }] : picked.map((file) => ({ name: file.name, kind: 'file', files: [{ path: file.name, file }] }));
    const next = [...files, ...added];
    const all = next.flatMap((item) => item.files);
    if (next.length > 6 || all.length > 128 || all.reduce((total, entry) => total + entry.file.size, 0) > 8 * 1024 * 1024) {
      setFileError('Attach up to six selections, 128 files and 8 MiB total');
      return;
    }
    setFileError('');
    request.current = null;
    setFiles(next);
  }

  async function send() {
    const text = draft.trim();
    if ((!text && !files.length) || sending) return;
    if (request.current?.text !== text) request.current = { text, key: crypto.randomUUID() };
    setSending(true);
    try {
      setFileError('');
      const encoded = await Promise.all(files.map(async (selection) => ({
        name: selection.name, kind: selection.kind,
        files: await Promise.all(selection.files.map(async ({ path, file }) => ({ path, data: await read(file) }))),
      })));
      if (await onSend(text, request.current.key, encoded)) {
        setDraft('');
        setFiles([]);
        request.current = null;
        follow.current = true;
      }
    } catch (error) {
      setFileError(error instanceof Error ? error.message : String(error));
    } finally { setSending(false); }
  }

  return <section className="chat-thread" aria-label={label}>
    <header className="chat-header"><h1 className="flex-1">{label}</h1>{headerAction}</header>
    <div className="chat-scroll" ref={scrollRef} onScroll={(event) => {
      const node = event.currentTarget;
      follow.current = node.scrollHeight - node.scrollTop - node.clientHeight < 72;
    }}>
      <div className="chat-column">
        {messages.map((message) => {
          const sender = agents.find((agent) => agent.id === message.author.agent_id);
          const who = message.author.kind === 'user' ? 'You' : message.author.kind === 'system' ? 'Legos' : sender?.name || 'Agent';
          return <article className={message.author.kind === 'user' ? 'message user-message' : 'message'} key={message.id}>
            <header>
              {sender && <AgentIcon agent={sender} size="sm" showTooltip={false} />}
              <strong>{who}</strong>
              {sender?.role && <span>{sender.role}</span>}
              {message.created_at && <time dateTime={message.created_at}>{new Date(message.created_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>}
            </header>
            {message.parts.map((part, index) => {
              if (part.type === 'text') return <p className="message-text" key={index}>{part.text}</p>;
              if (part.type === 'attachment') return <p className="tool-row" key={index}>
                <span className="flex items-center gap-2"><Paperclip size={14} aria-hidden />{part.name}</span>
                {part.size !== undefined && <span>{Math.ceil(part.size / 1024)} KiB</span>}
              </p>;
              if (part.type === 'thought') return <details key={index}><summary>Thoughts</summary><p className="message-text">{part.text}</p></details>;
              if (part.type === 'tool') return <p className="tool-row" key={index}>{part.title || part.kind} <span>{part.status?.replaceAll('_', ' ')}</span></p>;
              if (part.type === 'card' && part.card === 'permission') {
                const permission = permissions.find((value) => value.id === part.ref);
                return permission && <PermissionCard key={part.ref} value={permission} onAnswer={onAnswer} />;
              }
              return null;
            })}
            {message.state === 'streaming' && <span role="status" className="working"><Loader2 size={14} className="animate-spin" aria-hidden /> Responding</span>}
            {message.state === 'failed' && <p role="alert" className="form-error">{message.error || 'Turn failed'}</p>}
            {message.state === 'cancelled' && <p className="text-[var(--muted)]">Stopped</p>}
          </article>;
        })}
      </div>
    </div>
    <form className="composer" onSubmit={(event) => { event.preventDefault(); void send(); }}>
      <textarea value={draft} onChange={(event) => setDraft(event.target.value)} aria-label="Message" placeholder="Message the agent…"
        rows={2} maxLength={20_000} onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); void send(); }
        }} />
      {fileError && <p role="alert" className="form-error">{fileError}</p>}
      {files.length > 0 && <ul className="flex flex-wrap gap-2">
        {files.map((file, index) => <li className="flex items-center gap-2" key={`${index}:${file.name}`}>
          <span>{file.name}</span><button type="button" className="icon-button" aria-label={`Remove ${file.name}`} disabled={sending}
            onClick={() => { setFiles(files.filter((_, i) => i !== index)); request.current = null; }}><X size={13} aria-hidden /></button>
        </li>)}
      </ul>}
      <div className="flex gap-2">
        {canAttach && <>
          <input type="file" multiple hidden ref={fileInput} onChange={(event) => addFiles(event.currentTarget, false)} />
          <input type="file" multiple hidden ref={folderInput} onChange={(event) => addFiles(event.currentTarget, true)} />
          <button type="button" className="icon-button" aria-label="Attach files" disabled={sending} onClick={() => fileInput.current?.click()}><Paperclip size={15} aria-hidden /></button>
          <button type="button" className="icon-button" aria-label="Attach a folder" disabled={sending} onClick={() => folderInput.current?.click()}><FolderOpen size={15} aria-hidden /></button>
        </>}
        <span className="flex-1" />
        {busy && canStop && <button type="button" className="icon-button" aria-label="Stop turn" onClick={onStop}><Square size={14} aria-hidden /></button>}
        <button type="submit" className="send-button" aria-label="Send message" disabled={sending || (!draft.trim() && !files.length)}><ArrowUp size={16} aria-hidden /></button>
      </div>
    </form>
  </section>;
}
