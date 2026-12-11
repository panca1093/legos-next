import { useEffect, useRef, useState } from 'react';
import { ArrowUp, Brain, Check, ChevronDown, ChevronRight, FolderGit2, FolderOpen, GitBranch, Paperclip, Square, X } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { ApprovalCard } from './ApprovalCard';
import { ChatSettingsButton, chatSurfaceStyle, loadChatPrefs, saveChatPrefs } from './ChatSettings';
import type { Schema } from '../lib/client';
import type { Message, Tab } from '../lib/conversations';
import type { Goal } from '../lib/goals';
import { GoalCard, type GoalAction } from './GoalCard';
import { HandoffCard } from './HandoffCard';
import { Markdown } from './Markdown';

type Part = Message['parts'][number];

function ToolStep({ part }: { part: Part }) {
  const title = part.title || '';
  const expandable = !!part.output || title.length > 72 || title.includes('\n');
  const [open, setOpen] = useState(false);
  const row = <>
    <span className="tool-step-kind">{part.kind}</span>
    <span className="tool-step-title">{title.split('\n')[0]}</span>
    {part.extra && <span className="tool-step-extra">{part.extra}</span>}
    {part.status === 'failed' && <span className="tool-step-failed">failed{part.exit_code ? ` ${part.exit_code}` : ''}</span>}
    {part.duration_ms !== undefined && <span className="tool-step-time">{(part.duration_ms / 1000).toFixed(1)}s</span>}
  </>;
  return <div>
    {expandable
      ? <button type="button" className="tool-step" aria-expanded={open} onClick={() => setOpen(!open)}>{row}{open ? <ChevronDown size={12} aria-hidden /> : <ChevronRight size={12} aria-hidden />}</button>
      : <div className="tool-step" title={title}>{row}</div>}
    {open && <>
      {(title.length > 72 || title.includes('\n')) && <pre className="tool-step-body">{title}</pre>}
      {part.output && <pre className="tool-step-body">{part.output}</pre>}
    </>}
  </div>;
}

const isWork = (part?: Part) => part?.type === 'tool' || part?.type === 'thought';

function ToolGroup({ parts, live }: { parts: Part[]; live: boolean }) {
  const [open, setOpen] = useState(live);
  const [toggled, setToggled] = useState(false);
  const startedAt = useRef<number | null>(live ? Date.now() : null);
  const [wallMs, setWallMs] = useState(0);
  useEffect(() => {
    if (live) {
      if (startedAt.current === null) startedAt.current = Date.now();
    } else {
      if (startedAt.current !== null) {
        setWallMs(Date.now() - startedAt.current);
        startedAt.current = null;
      }
      if (!toggled) setOpen(false);
    }
  }, [live, toggled]);
  const tools = parts.filter((part) => part.type === 'tool');
  const toolMs = parts.reduce((sum, part) => sum + (part.duration_ms ?? 0), 0);
  const seconds = Math.max(toolMs, wallMs) / 1000;
  const stepsLabel = `${tools.length} ${tools.length === 1 ? 'step' : 'steps'}`;
  const label = live
    ? `Working · ${stepsLabel}`
    : seconds >= 60
      ? `Worked for ${Math.floor(seconds / 60)}m ${Math.round(seconds % 60)}s`
      : seconds >= 1
        ? `Worked for ${Math.round(seconds)}s`
        : `Worked · ${stepsLabel}`;
  return <div className="tool-group">
    <button type="button" className="tool-group-toggle" aria-expanded={open} onClick={() => { setToggled(true); setOpen(!open); }}>
      {label}{open ? <ChevronDown size={12} aria-hidden /> : <ChevronRight size={12} aria-hidden />}
    </button>
    {open && <div className="tool-group-rows">
      {parts.map((part, index) => {
        if (part.type === 'tool') return <ToolStep part={part} key={part.tool_call_id || index} />;
        const text = part.text?.trim();
        if (!text) return null;
        return <div className="tool-thought" key={index}>
          <Brain size={12} aria-hidden />
          <div className="thought-body"><Markdown text={text} /></div>
        </div>;
      })}
    </div>}
  </div>;
}

function Countdown({ until }: { until?: string }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const timer = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(timer); }, []);
  if (!until) return null;
  const seconds = Math.max(0, Math.ceil((Date.parse(until) - now) / 1000));
  return <span className="permission-timer">Auto-reject in {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, '0')}</span>;
}

export function PermissionCard({ value, agents = [], onAnswer }: {
  value: Schema['PermissionRequest']; agents?: Schema['Agent'][]; onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
}) {
  const [pending, setPending] = useState(false);
  const title = typeof value.tool_call?.title === 'string' ? value.tool_call.title : undefined;
  const command = (value.tool_call?.rawInput as { command?: unknown } | undefined)?.command;
  const name = agents.find((agent) => agent.id === value.agent_id)?.name || 'the agent';
  const action = value.tool_call?.kind === 'execute' ? 'run a command' : title || 'continue';
  return <ApprovalCard title={`Allow ${name} to ${action}?`} aside={<Countdown until={value.expires_at} />}
    actions={value.options?.filter((option) => option.kind !== 'allow_always' || value.can_remember).map((option) =>
      <button className={option.kind === 'allow_once' ? 'primary-button' : option.kind?.startsWith('reject') ? 'ghost-button' : 'secondary-button'}
        key={option.optionId} type="button" disabled={pending || !option.optionId}
        onClick={() => {
          if (!value.id || !option.optionId) return;
          setPending(true);
          void onAnswer(value.id, option.optionId, option.kind === 'allow_always').finally(() => setPending(false));
        }}>{option.kind === 'allow_once' && <Check size={14} aria-hidden />}{option.name || 'Answer'}</button>
    )}>
    {(typeof command === 'string' || title) && <code className="permission-command">
      <span>{typeof command === 'string' ? <><b>$</b> {command}</> : title}</span></code>}
  </ApprovalCard>;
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
  kind: Tab['kind'];
  lead?: Schema['Agent'];
  repo?: string;
  branch?: string;
  messages: Message[];
  agents: Schema['Agent'][];
  permissions: Schema['PermissionRequest'][];
  goals: Goal[];
  handoffs: Schema['Handoff'][];
  busy: boolean;
  accessControl?: React.ReactNode;
  engineControl?: React.ReactNode;
  onSend: (text: string, key: string, files: Attachment[]) => Promise<boolean>;
  onStop: () => void;
  onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
  onDiff: (goal: Goal) => void;
  onGoal: (id: string, action: GoalAction) => Promise<void>;
  onAcceptHandoff: (id: string) => Promise<void>;
  onDeclineHandoff: (id: string) => Promise<void>;
};

export function ChatThread({ label, kind, lead, repo, branch, messages, agents, permissions, goals, handoffs, busy, accessControl, engineControl, onSend, onStop, onAnswer, onGoal, onDiff, onAcceptHandoff, onDeclineHandoff }: Props) {
  const [draft, setDraft] = useState('');
  const [prefs, setPrefs] = useState(loadChatPrefs);
  useEffect(() => saveChatPrefs(prefs), [prefs]);
  const [sending, setSending] = useState(false);
  const [attachmentsOpen, setAttachmentsOpen] = useState(false);
  const [files, setFiles] = useState<Selection[]>([]);
  const [fileError, setFileError] = useState('');
  const fileInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  const composerRef = useRef<HTMLTextAreaElement>(null);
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
    <header className="chat-header">
      <div className="flex min-w-0 items-center gap-3">
        <h1 className="truncate">{label}</h1>
        <span className="text-[var(--line-strong)]" aria-hidden>/</span>
        <span className="thread-context">{kind === 'goals' ? 'Space goals' : 'Exploration · no goal'}</span>
      </div>
      <div className="flex items-center gap-2">
        {lead && <AgentIcon agent={lead} size="sm" />}
        <ChatSettingsButton prefs={prefs} onChange={setPrefs} />
      </div>
    </header>
    <div className="chat-scroll" ref={scrollRef} onScroll={(event) => {
      const node = event.currentTarget;
      follow.current = node.scrollHeight - node.scrollTop - node.clientHeight < 72;
    }}>
      <div className="chat-column" style={chatSurfaceStyle(prefs)}>
        {messages.map((message) => {
          const ask = message.author.kind === 'system' && message.parts.every((part) => part.type === 'card' && part.card === 'permission')
            ? permissions.find((value) => value.id === message.parts[0]?.ref) : undefined;
          if (message.author.kind === 'system' && message.parts.length && message.parts.every((part) => part.type === 'card' && part.card === 'permission') && ask?.state !== 'pending') return null;
          const sender = agents.find((agent) => agent.id === (ask?.agent_id ?? message.author.agent_id));
          const who = message.author.kind === 'user' ? 'You' : ask || message.author.kind !== 'system' ? sender?.name || 'Agent' : 'Legos';
          const time = message.created_at && <time dateTime={message.created_at}>{new Date(message.created_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })}</time>;
          const user = message.author.kind === 'user';
          const system = message.author.kind === 'system' && !ask;
          return <article className={`message ${user ? 'user-message' : system ? 'system-message' : 'agent-message'}`} key={message.id}>
            {sender && <AgentIcon agent={sender} size="md" showTooltip={false} />}
            <div className="message-body">
              <header className={user ? 'sr-only' : undefined}>
                <strong>{who}</strong>
                {sender?.role && <span>{sender.role}</span>}
                {time}
              </header>
              {message.parts.map((part, index) => {
                if (isWork(part)) {
                  if (isWork(message.parts[index - 1])) return null;
                  const run: Part[] = [];
                  for (let i = index; isWork(message.parts[i]); i++) run.push(message.parts[i]);
                  if (run.some((item) => item.type === 'tool')) {
                    return <ToolGroup key={index} parts={run} live={message.state === 'streaming' && index + run.length >= message.parts.length} />;
                  }
                  const text = run.map((item) => item.text?.trim()).filter(Boolean).join('\n\n');
                  return text ? <details className="thought" key={index}><summary><Brain size={12} aria-hidden /> Thinking</summary><div className="thought-body"><Markdown text={text} /></div></details> : null;
                }
                if (part.type === 'text') return user ? <p className="message-text" key={index}>{part.text}</p> : <Markdown key={index} text={part.text} />;
                if (part.type === 'attachment') return <p className="tool-row" key={index}>
                  <span className="flex items-center gap-2"><Paperclip size={14} aria-hidden />{part.name}</span>
                  {part.size !== undefined && <span>{Math.ceil(part.size / 1024)} KiB</span>}
                </p>;
                if (part.type === 'card' && part.card === 'permission') {
                  const permission = permissions.find((value) => value.id === part.ref);
                  return permission && <PermissionCard key={part.ref} value={permission} agents={agents} onAnswer={onAnswer} />;
                }
                if (part.type === 'card' && (part.card === 'goal_proposal' || part.card === 'goal_result')) {
                  return <GoalCard key={`${message.id}:${index}`} goal={goals.find((value) => value.id === part.ref)} agents={agents} result={part.card === 'goal_result'} onAction={onGoal} onDiff={onDiff} onRevise={(target) => {
                    const prefix = `Revise "${target.title || target.id}": `;
                    setDraft((prev) => (!prev.trim() || /^Revise ".*":\s*$/.test(prev) ? prefix : prev));
                    requestAnimationFrame(() => {
                      const el = composerRef.current;
                      if (!el) return;
                      el.focus();
                      el.setSelectionRange(el.value.length, el.value.length);
                    });
                  }} />;
                }
                if (part.type === 'card' && part.card === 'handoff') {
                  return <HandoffCard key={part.ref || `${message.id}:${index}`} handoff={handoffs.find((value) => value.id === part.ref)} onAccept={onAcceptHandoff} onDecline={onDeclineHandoff} />;
                }
                return null;
              })}
              {message.state === 'streaming' && <span role="status" className="working"><span className="working-ring" aria-hidden /> Responding</span>}
              {message.state === 'failed' && <p role="alert" className="form-error">{message.error || 'Turn failed'}</p>}
              {message.state === 'cancelled' && <p className="text-[var(--muted)]">Stopped</p>}
            </div>
          </article>;
        })}
      </div>
    </div>
    <div className="composer-region">
      <div className="composer-wrap" style={chatSurfaceStyle(prefs)}>
        <form className="composer" onSubmit={(event) => { event.preventDefault(); void send(); }}>
          <textarea ref={composerRef} data-ds-raw="multiline composer needing onKeyDown" value={draft} onChange={(event) => setDraft(event.target.value)} aria-label="Message"
            placeholder="Ask anything, @ to mention agents, / for commands"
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
          <div className="composer-toolbar">
            {kind !== 'goals' && <>
              <input type="file" multiple hidden ref={fileInput} onChange={(event) => addFiles(event.currentTarget, false)} />
              <input type="file" multiple hidden ref={folderInput} onChange={(event) => addFiles(event.currentTarget, true)} />
              <button type="button" className="icon-button attachment-toggle" aria-label="Attachments" aria-expanded={attachmentsOpen}
                disabled={sending} onClick={() => setAttachmentsOpen(!attachmentsOpen)}>
                <Paperclip size={14} aria-hidden /><span className="font-mono">{files.length}</span>
              </button>
              {attachmentsOpen && <div className="attachment-menu" onKeyDown={(event) => {
                if (event.key === 'Escape') setAttachmentsOpen(false);
              }}>
                <button type="button" className="account-action" onClick={() => { fileInput.current?.click(); setAttachmentsOpen(false); }}>
                  <Paperclip size={14} aria-hidden />Attach files
                </button>
                <button type="button" className="account-action" onClick={() => { folderInput.current?.click(); setAttachmentsOpen(false); }}>
                  <FolderOpen size={14} aria-hidden />Attach a folder
                </button>
              </div>}
            </>}
            {accessControl}
            <span className="flex-1" />
            {engineControl && <div className="composer-engine">{lead && <AgentIcon agent={lead} size="xs" showTooltip={false} />}{engineControl}</div>}
            {busy && kind === 'session' && <button type="button" className="icon-button" aria-label="Stop turn" onClick={onStop}><Square size={14} aria-hidden /></button>}
            <button type="submit" className="send-button" aria-label="Send message" disabled={sending || (!draft.trim() && !files.length)}><ArrowUp size={16} strokeWidth={2.2} aria-hidden /></button>
          </div>
        </form>
        <div className="thread-breadcrumb">
          {kind === 'agent' && lead ? <><AgentIcon agent={lead} size="xs" showTooltip={false} /> Direct · {lead.name}</>
            : repo ? <><FolderGit2 size={13} aria-hidden />{repo}
              {branch && <><GitBranch size={13} aria-hidden />{branch}</>}</>
              : kind === 'session' ? 'No worktree' : 'Space goals'}
        </div>
      </div>
    </div>
  </section>;
}
