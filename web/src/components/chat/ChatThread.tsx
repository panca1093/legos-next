import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Brain, Check, ChevronDown, ChevronRight, MessageCircleQuestion, Paperclip, Quote as QuoteIcon, X } from 'lucide-react';
import { Button, ChatCorner, Icon, IconButton, Kbd, MessageActions, QueuedMessage, QuickReplies, SendButton, WorkContext } from 'virtual:legos-design-system';
import { AgentIcon, agentMarkProps } from '../agents/AgentIcon';
import { AttachmentList, AttachmentPicker, encodeAttachments, type Attachment, type FileSelection } from './ComposerAttachments';
import { ComposerEditor, type ComposerHandle } from './ComposerEditor';
import { ApprovalCard } from '../ui/ApprovalCard';
import { ChatSettingsMenu, chatSurfaceStyle, loadChatPrefs, saveChatPrefs } from './ChatSettings';
import { morphed, type Schema } from '../../lib/client';
import type { Message, Tab } from '../../lib/conversations';
import type { Goal } from '../../lib/goals';
import { GoalCard, type GoalAction } from '../work/GoalCard';
import { HandoffCard } from './HandoffCard';
import { DraftCard, HomeEntriesCard, HomeNameCard, HomeSetupCard, HomeWorkCard, homeReplies, type HomeContext } from './HomeCards';
import { Markdown } from '../ui/Markdown';

function MemoryReceipt({ memory, onOpen }: { memory: NonNullable<Message['memory']>; onOpen?: (scopeKey: string, noteId: string) => void }) {
  const label = {
    saved: 'Saved memory', pending: 'Memory pending', none: 'No new memory notes',
    disabled: 'Memory disabled', unavailable: 'Memory tools unavailable',
    denied: 'Memory write denied', failed: 'Memory write failed',
  }[memory.learning || 'unavailable'];
  const scopeLabel = (scope = '') => scope.startsWith('agent:') ? 'Agent Memory' : scope.startsWith('space:') ? 'Space Memory' : 'User Memory';
  return <details className="mt-1 text-label text-[var(--ink-muted)]">
    <summary className="cursor-pointer">{label} · {memory.included?.length || 0} recalled</summary>
    {memory.retrieval === 'unavailable' && <p>Semantic memory retrieval unavailable</p>}
    {memory.included?.map((note) => <div key={note.note_id}>
      {onOpen && note.scope_key && note.note_id && note.scope_key !== 'user'
        ? <button type="button" className="underline" onClick={() => onOpen(note.scope_key!, note.note_id!)}>Recalled from {scopeLabel(note.scope_key)}</button>
        : <span>Recalled from {scopeLabel(note.scope_key)}</span>}
      {note.partial && ' · partial'}
    </div>)}
    {memory.writes?.map((note) => <div key={note.note_id}>
      {onOpen && note.scope_key && note.note_id && note.scope_key !== 'user'
        ? <button type="button" className="underline" onClick={() => onOpen(note.scope_key!, note.note_id!)}>{note.state === 'saved' ? 'Saved in' : 'Pending in'} {scopeLabel(note.scope_key)}</button>
        : <span>{note.state === 'saved' ? 'Saved in' : 'Pending in'} {scopeLabel(note.scope_key)}</span>}
    </div>)}
  </details>;
}

type Part = Message['parts'][number];

const stripCd = (command: string) => command.replace(/^cd (?:\/[\w.-]+)*\/worktrees\/wt_[A-Z0-9]+\s*(?:;|&&)\s*/, '');

function ToolStep({ part }: { part: Part }) {
  const raw = part.title || '';
  const title = stripCd(raw);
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
      {(title.length > 72 || title.includes('\n')) && <pre className="tool-step-body">{raw}</pre>}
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
  const [pending, setPending] = useState<string>();
  const title = typeof value.tool_call?.title === 'string' ? value.tool_call.title : undefined;
  const command = (value.tool_call?.rawInput as { command?: unknown } | undefined)?.command;
  const name = agents.find((agent) => agent.id === value.agent_id)?.name || 'the agent';
  const action = value.tool_call?.kind === 'execute' ? 'run a command' : title || 'continue';
  const options = value.options?.filter((option) => option.kind !== 'allow_always' || value.can_remember) || [];
  const button = (option: (typeof options)[number]) => {
    const reject = Boolean(option.kind?.startsWith('reject'));
    return <Button key={option.optionId} size="sm" variant={option.kind === 'allow_once' ? 'accent' : 'quiet'}
      icon={reject ? 'x' : option.kind === 'allow_once' ? 'check' : 'shield'}
      busy={pending !== undefined && pending === option.optionId}
      disabled={!option.optionId || (pending !== undefined && pending !== option.optionId)}
      onClick={() => {
        const { optionId } = option;
        if (!value.id || !optionId || pending) return;
        setPending(optionId);
        void morphed().then(() => onAnswer(value.id!, optionId, option.kind === 'allow_always')).finally(() => setPending(undefined));
      }}>{option.name || 'Answer'}</Button>;
  };
  return <ApprovalCard title={`Allow ${name} to ${action}?`} aside={<Countdown until={value.expires_at} />}
    actions={<>
      {options.filter((option) => !option.kind?.startsWith('reject')).map(button)}
      <span className="flex-1" />
      {options.filter((option) => option.kind?.startsWith('reject')).map(button)}
    </>}>
    {(typeof command === 'string' || title) && <code className="permission-command">
      <span>{typeof command === 'string' ? <><b>$</b> {command}</> : title}</span></code>}
  </ApprovalCard>;
}

type Quote = NonNullable<Schema['ChatInput']['quotes']>[number];
type Delivery = Schema['ChatInput']['delivery'];
type SendOptions = { delivery?: Delivery; quotes?: Quote[] };
type SideQuestionTurn = { role: 'user' | 'assistant'; text: string };
type TextSelection = { text: string; messageId?: string; top: number; left: number };
type SideQuestionState = {
  quote: string;
  messageId?: string;
  history: SideQuestionTurn[];
  draft: string;
  loading: boolean;
  error: string;
};

function messageText(message: Message) {
  return message.parts.filter((part) => part.type === 'text').map((part) => part.text).join('\n');
}

function MessageTime({ at }: { at: string }) {
  const date = new Date(at);
  const minutes = Math.max(0, Math.floor((Date.now() - date.getTime()) / 60_000));
  const recent = minutes < 60;
  const [, tick] = useState(0);
  useEffect(() => {
    if (!recent) return;
    const timer = setInterval(() => tick((count) => count + 1), 30_000);
    return () => clearInterval(timer);
  }, [recent]);
  return <time dateTime={at} title={date.toLocaleString()}>
    {!recent ? date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })
      : minutes < 1 ? 'just now' : `${minutes} minute${minutes === 1 ? '' : 's'} ago`}
  </time>;
}

function AttachmentRow({ part }: { part: Part }) {
  return <p className="tool-row">
    <span className="flex items-center gap-2"><Paperclip size={14} aria-hidden />{part.name}</span>
    {part.size !== undefined && <span>{Math.ceil(part.size / 1024)} KiB</span>}
  </p>;
}

/** What a message says: work folded into groups, words and files. `card` draws a part itself, `null` leaves it out. */
export function MessageParts({ message, card }: { message: Message; card?: (part: Part, index: number) => React.ReactNode | undefined }) {
  return message.parts.map((part, index) => {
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
    const drawn = card?.(part, index);
    if (drawn !== undefined) return drawn;
    if (part.type === 'text') return <Markdown key={index} text={part.text} />;
    if (part.type === 'attachment') return <AttachmentRow key={index} part={part} />;
    return null;
  });
}

type Props = {
  archived?: boolean;
  label: string;
  kind: Tab['kind'];
  lead?: Schema['Agent'];
  spaceName?: string;
  repo?: string;
  branch?: string;
  messages: Message[];
  agents: Schema['Agent'][];
  permissions: Schema['PermissionRequest'][];
  goals: Goal[];
  handoffs: Schema['Handoff'][];
  busy: boolean;
  accessControl?: React.ReactNode;
  agentControl?: React.ReactNode;
  effortControl?: React.ReactNode;
  changes?: React.ReactNode;
  home?: HomeContext;
  onSend: (text: string, key: string, files: Attachment[], options?: SendOptions) => Promise<string | false>;
  onCancelQueued?: (messageId: string) => Promise<boolean>;
  onFork?: (messageId: string) => void;
  onSideQuestion?: (input: Schema['SideQuestionInput']) => Promise<{ answer: string }>;
  onStop: () => void;
  onOpenMemory?: (scopeKey: string, noteId: string) => void;
  onAnswer: (id: string, option: string, remember?: boolean) => Promise<void>;
  onDiff: (goal: Goal) => void;
  onTask: (id: string) => void;
  onGoal: (id: string, action: GoalAction) => Promise<void>;
  onAcceptHandoff: (id: string) => Promise<void>;
  onDeclineHandoff: (id: string) => Promise<void>;
  onOpenSession: (id: string) => void;
};

// Outside the component, so switching tabs does not lose them before Edit.
const queuedExtras = new Map<string, { files: FileSelection[]; quotes: Quote[] }>();

export function ChatThread({ archived, label, kind, lead, spaceName, repo, branch, messages, agents, permissions, goals, handoffs, busy, accessControl, agentControl, effortControl, changes, home, onSend, onCancelQueued, onFork, onSideQuestion, onStop, onOpenMemory, onAnswer, onGoal, onDiff, onTask, onAcceptHandoff, onDeclineHandoff, onOpenSession }: Props) {
  const [draft, setDraft] = useState('');
  const [prefs, setPrefs] = useState(loadChatPrefs);
  const [settingsOpen, setSettingsOpen] = useState(false);
  useEffect(() => saveChatPrefs(prefs), [prefs]);
  const [sending, setSending] = useState(false);
  const [files, setFiles] = useState<FileSelection[]>([]);
  const [quotes, setQuotes] = useState<Quote[]>([]);
  const [fileError, setFileError] = useState('');
  const withdrawing = useRef(false);
  const [selection, setSelection] = useState<TextSelection | null>(null);
  const [sideQuestion, setSideQuestion] = useState<SideQuestionState | null>(null);
  const composerRef = useRef<ComposerHandle>(null);
  const threadRef = useRef<HTMLElement>(null);
  const chatColumnRef = useRef<HTMLDivElement>(null);
  const sideQuestionInputRef = useRef<HTMLInputElement>(null);
  const request = useRef<{ signature: string; key: string } | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const canQueue = true;
  const queuedMessages = canQueue ? messages.filter((message) => message.author.kind === 'user' && message.state === 'queued') : [];
  const visibleMessages = messages.filter((message) => !message.withdrawn && !(canQueue && message.author.kind === 'user' && message.state === 'queued'));
  useEffect(() => {
    for (const message of messages) if (message.state !== 'queued') queuedExtras.delete(message.id);
  }, [messages]);
  const latestHomeCard = new Map<string, string>();
  const seenDrafts = new Set<string>();
  if (home) visibleMessages.forEach((message) => message.parts.forEach((part, index) => {
    if (part.type === 'card' && part.card?.startsWith('home_')) latestHomeCard.set(part.card, `${message.id}:${index}`);
  }));
  useEffect(() => {
    if (follow.current && scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [messages, home?.showWork]);

  const readSelection = useCallback((): TextSelection | null => {
    const column = chatColumnRef.current;
    const thread = threadRef.current;
    if (!column || !thread) return null;
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null;
    const text = sel.toString().trim();
    if (!text) return null;
    const range = sel.getRangeAt(0);
    const ancestor = range.commonAncestorContainer;
    if (!column.contains(ancestor)) return null;
    const element = ancestor instanceof Element ? ancestor : ancestor.parentElement;
    const article = element?.closest<HTMLElement>('[data-message-id]');
    if (!article || !column.contains(article)) return null;
    const rect = range.getBoundingClientRect();
    const threadRect = thread.getBoundingClientRect();
    if (!rect.width && !rect.height) return null;
    const top = Math.max(8, rect.top - threadRect.top - 44);
    const left = Math.min(Math.max(96, rect.left - threadRect.left + rect.width / 2), Math.max(96, threadRect.width - 96));
    return {
      text: text.slice(0, 4000),
      messageId: article.dataset.messageId,
      top,
      left,
    };
  }, []);

  const syncSelection = useCallback(() => {
    setSelection(readSelection());
  }, [readSelection]);

  const attachQuote = useCallback((picked: { text: string; messageId?: string }) => {
    const clean = picked.text.trim().slice(0, 4000);
    if (!clean) return;
    setQuotes((prev) => {
      if (prev.some((item) => item.text === clean && item.message_id === picked.messageId)) return prev;
      if (prev.length >= 4) return prev;
      return [...prev, { ...(picked.messageId ? { message_id: picked.messageId } : {}), text: clean }];
    });
    request.current = null;
    window.getSelection()?.removeAllRanges();
    setSelection(null);
    requestAnimationFrame(() => composerRef.current?.focus());
  }, []);

  const openSideQuestion = useCallback((picked: { text: string; messageId?: string }) => {
    if (!onSideQuestion) return;
    const clean = picked.text.trim().slice(0, 4000);
    if (!clean) return;
    setSideQuestion({
      quote: clean,
      messageId: picked.messageId,
      history: [],
      draft: '',
      loading: false,
      error: '',
    });
    window.getSelection()?.removeAllRanges();
    setSelection(null);
    requestAnimationFrame(() => sideQuestionInputRef.current?.focus());
  }, [onSideQuestion]);

  useEffect(() => {
    const onSelectionChange = () => syncSelection();
    document.addEventListener('selectionchange', onSelectionChange);
    return () => document.removeEventListener('selectionchange', onSelectionChange);
  }, [syncSelection]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        if (selection) {
          event.preventDefault();
          window.getSelection()?.removeAllRanges();
          setSelection(null);
        } else if (sideQuestion) {
          event.preventDefault();
          setSideQuestion(null);
        }
        return;
      }
      if (!event.metaKey && !event.ctrlKey) return;
      const lower = event.key.toLowerCase();
      if (lower !== 'l' && lower !== 'e') return;
      const current = readSelection() || selection;
      if (!current) return;
      if (lower === 'l') {
        event.preventDefault();
        attachQuote(current);
      } else if (lower === 'e' && onSideQuestion) {
        event.preventDefault();
        openSideQuestion(current);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [attachQuote, onSideQuestion, openSideQuestion, readSelection, selection, sideQuestion]);

  function updateFiles(next: FileSelection[]) {
    request.current = null;
    setFiles(next);
  }

  async function send(explicitDelivery?: Delivery, shortcut?: string) {
    const text = (shortcut ?? draft).trim();
    const picked = shortcut ? [] : files;
    const cited = shortcut ? [] : quotes;
    if ((!text && !picked.length) || sending) return;
    const delivery: Delivery | undefined = canQueue && busy ? (explicitDelivery ?? 'queue') : undefined;
    const signature = JSON.stringify({ text, delivery: delivery ?? null, quotes: cited });
    if (request.current?.signature !== signature) request.current = { signature, key: crypto.randomUUID() };
    const key = request.current.key;
    setSending(true);
    try {
      setFileError('');
      const encoded = await encodeAttachments(picked);
      const options: SendOptions | undefined = delivery || cited.length
        ? { ...(delivery ? { delivery } : {}), ...(cited.length ? { quotes: cited } : {}) }
        : undefined;
      const sent = await onSend(text, key, encoded, options);
      if (sent) {
        if (delivery === 'queue' && (picked.length || cited.length)) queuedExtras.set(sent, { files: picked, quotes: cited });
        if (!shortcut) { setDraft(''); setFiles([]); setQuotes([]); }
        request.current = null;
        follow.current = true;
      }
    } catch (error) {
      setFileError(error instanceof Error ? error.message : String(error));
    } finally { setSending(false); }
  }

  const replies = home && !busy ? homeReplies(home, goals, messages, (text) => void send(undefined, text)) : [];

  function restoreDraft(text: string) {
    request.current = null;
    setDraft((prev) => [text, prev].filter((value) => value.trim()).join('\n\n'));
    requestAnimationFrame(() => composerRef.current?.focusEnd());
  }

  async function editQueued(message: Message) {
    if (!onCancelQueued || withdrawing.current) return;
    withdrawing.current = true;
    const extras = queuedExtras.get(message.id);
    const taken = await onCancelQueued(message.id);
    withdrawing.current = false;
    if (!taken) return;
    restoreDraft(messageText(message));
    if (extras) {
      setFiles((prev) => [...extras.files, ...prev]);
      setQuotes((prev) => [...extras.quotes, ...prev]);
    } else if (message.parts.some((part) => part.type === 'attachment')) {
      setFileError('Attach the files again. They are not kept after Studio reloads.');
    }
  }

  async function submitSideQuestion() {
    if (!sideQuestion || !onSideQuestion || sideQuestion.loading) return;
    const question = sideQuestion.draft.trim();
    if (!question) return;
    const priorHistory = sideQuestion.history.slice(-8);
    const quote = sideQuestion.quote;
    const messageId = sideQuestion.messageId;
    setSideQuestion((prev) => prev ? {
      ...prev,
      draft: '',
      loading: true,
      error: '',
      history: [...prev.history, { role: 'user', text: question }],
    } : null);
    try {
      const response = await onSideQuestion({
        question,
        quote,
        ...(messageId ? { message_id: messageId } : {}),
        ...(priorHistory.length ? { history: priorHistory } : {}),
      });
      setSideQuestion((prev) => prev ? {
        ...prev,
        loading: false,
        history: [...prev.history, { role: 'assistant', text: response.answer }],
      } : null);
    } catch (error) {
      setSideQuestion((prev) => prev ? {
        ...prev,
        loading: false,
        error: error instanceof Error ? error.message : String(error),
      } : null);
    }
  }

  const cornerAgents = useMemo(() => {
    const seen = new Set<string>();
    return [
      ...(lead ? [lead] : []),
      ...messages
        .filter((m) => m.author.kind === 'agent' && m.author.agent_id)
        .map((m) => agents.find((a) => a.id === m.author.agent_id))
        .filter((a): a is Schema['Agent'] => Boolean(a)),
    ].filter((a) => {
      const key = a.id || a.name || '';
      if (!key || seen.has(key)) return false;
      seen.add(key);
      return true;
    }).map((a) => agentMarkProps(a, Boolean(busy && a.id === lead?.id)));
  }, [lead, messages, agents, busy]);

  return <section className="chat-thread" ref={threadRef} aria-label={label}>
    <h1 className="sr-only">{label}</h1>
    <ChatCorner agents={cornerAgents} onSettings={() => setSettingsOpen((open) => !open)} />
    <ChatSettingsMenu open={settingsOpen} onClose={() => setSettingsOpen(false)} prefs={prefs} onChange={setPrefs} />
    <div className="chat-scroll" ref={scrollRef} onScroll={(event) => {
      const node = event.currentTarget;
      follow.current = node.scrollHeight - node.scrollTop - node.clientHeight < 72;
      if (selection) setSelection(null);
    }}>
      <div className="chat-column" ref={chatColumnRef} style={chatSurfaceStyle(prefs)} onMouseUp={syncSelection} onKeyUp={syncSelection}>
        {visibleMessages.map((message) => {
          const ask = message.author.kind === 'system' && message.parts.every((part) => part.type === 'card' && part.card === 'permission')
            ? permissions.find((value) => value.id === message.parts[0]?.ref) : undefined;
          if (message.author.kind === 'system' && message.parts.length && message.parts.every((part) => part.type === 'card' && part.card === 'permission') && ask?.state !== 'pending') return null;
          const sender = agents.find((agent) => agent.id === (ask?.agent_id ?? message.author.agent_id));
          const who = message.author.kind === 'user' ? 'You' : ask || message.author.kind !== 'system' ? sender?.name || 'Agent' : 'Legos';
          const time = message.created_at && <MessageTime at={message.completed_at || message.created_at} />;
          const user = message.author.kind === 'user';
          const system = message.author.kind === 'system' && !ask;
          return <article className={`message lx-msg ${user ? 'user-message' : system ? 'system-message' : 'agent-message'}`} data-message-id={message.id} key={message.id}>
            {sender && <AgentIcon agent={sender} size="md" showTooltip={false} />}
            <div className="message-body">
              <header className={user ? 'sr-only' : undefined}>
                <strong>{who}</strong>
                {sender?.role && <span>{sender.role}</span>}
              </header>
              <MessageParts message={message} card={(part, index) => {
                if (!archived && part.type === 'text' && message.parts[index + 1]?.card === 'handoff') return null;
                if (archived && part.type === 'card') return null;
                if (part.type === 'card' && part.card === 'permission') {
                  const permission = permissions.find((value) => value.id === part.ref);
                  return permission && <PermissionCard key={part.ref} value={permission} agents={agents} onAnswer={onAnswer} />;
                }
                if (part.type === 'card' && (part.card === 'goal_proposal' || part.card === 'goal_result')) {
                  return <GoalCard key={`${message.id}:${index}`} goal={goals.find((value) => value.id === part.ref)} agents={agents} result={part.card === 'goal_result'} onAction={onGoal} onDiff={onDiff} onOpen={onTask} onRevise={(target) => {
                    const prefix = `Revise "${target.title || target.id}": `;
                    setDraft((prev) => (!prev.trim() || /^Revise ".*":\s*$/.test(prev) ? prefix : prev));
                    requestAnimationFrame(() => {
                      composerRef.current?.focusEnd();
                    });
                  }} />;
                }
                if (home && part.type === 'card' && part.card) {
                  const id = `${message.id}:${index}`;
                  if (part.card === 'home_intro') return <HomeSetupCard key={id} api={home.api} agentId={home.home.agent_id} onApps={home.onApps} />;
                  if (part.card === 'home_name') return latestHomeCard.get('home_name') === id
                    ? <HomeNameCard key={id} home={home.home} onName={home.onName} /> : null;
                  if (part.card === 'home_entries') return latestHomeCard.get('home_entries') === id && home.home.state === 'entries' && home.home.mode === 'none'
                    ? <HomeEntriesCard key={id} onEntry={home.onEntry} onTour={home.onTour} /> : null;
                  if (part.card === 'home_work') return latestHomeCard.get('home_work') === id && home.home.state === 'work' && !home.showWork
                    ? <HomeWorkCard key={id} ctx={home} goals={goals} agents={agents} /> : null;
                  if (part.card === 'draft' && part.ref && !seenDrafts.has(part.ref)) {
                    seenDrafts.add(part.ref);
                    return <DraftCard key={part.ref} draft={home.drafts.find((value) => value.id === part.ref)} goals={goals} agents={agents} ctx={home} onGoal={onGoal} onDiff={onDiff}
                      approvals={(issueIds) => permissions.filter((value) => value.state === 'pending' && issueIds.includes(value.issue_id || value.session_id || ''))
                        .map((value) => <PermissionCard key={value.id} value={value} agents={agents} onAnswer={onAnswer} />)} />;
                  }
                  return null;
                }
                if (part.type === 'card' && part.card === 'handoff') {
                  return <HandoffCard key={part.ref || `${message.id}:${index}`} handoff={handoffs.find((value) => value.id === part.ref)} onAccept={onAcceptHandoff} onDecline={onDeclineHandoff} onOpen={onOpenSession} onTask={onTask} />;
                }
                return undefined;
              }} />
              {message.state === 'streaming' && <span role="status" className="working"><span className="working-ring" aria-hidden /> Responding</span>}
              {message.memory && message.state !== 'streaming' && <MemoryReceipt memory={message.memory} onOpen={onOpenMemory} />}
              {message.state === 'failed' && <p role="alert" className="form-error">{message.error || 'Turn failed'}</p>}
              {message.state === 'cancelled' && <p className="text-[var(--muted)]">{user ? 'Not sent' : 'Stopped'}</p>}
              {!user && message.state !== 'streaming' && <MessageActions align="start" time={time} />}
            </div>
            {user && <MessageActions time={time} copyText={messageText(message)}
              onEdit={!archived && messageText(message) ? () => restoreDraft(messageText(message)) : undefined}
              onFork={onFork && (() => onFork(message.id))} />}
          </article>;
        })}
        {home?.showWork && <article className="message agent-message">
          {lead && <AgentIcon agent={lead} size="md" showTooltip={false} />}
          <div className="message-body">
            {home.home.preferred_name && <p className="message-text">Here is your work, {home.home.preferred_name}.</p>}
            <HomeWorkCard ctx={home} goals={goals} agents={agents} />
          </div>
        </article>}
        {changes}
        {queuedMessages.map((message, index) => <QueuedMessage key={message.id}
          onEdit={onCancelQueued && (() => void editQueued(message))}
          onSteer={busy && index === queuedMessages.length - 1 ? onStop : undefined}
          steerLabel={queuedMessages.length > 1 ? 'Steer all' : undefined}>
          {message.parts.map((part, at) => part.type === 'text' ? <Markdown key={at} text={part.text} />
            : part.type === 'attachment' ? <AttachmentRow key={at} part={part} /> : null)}
        </QueuedMessage>)}
      </div>
    </div>
    {archived ? <p className="border-t border-[var(--line)] p-4 text-center text-body-sm text-[var(--muted)]">This chat is archived. Restore the agent to continue.</p> : <>
    {selection && (
      <div
        className="selection-popover"
        role="toolbar"
        aria-label="Selection actions"
        style={{ top: selection.top, left: selection.left }}
        onMouseDown={(event) => event.preventDefault()}
      >
        <Button variant="ghost" size="sm" onClick={() => attachQuote(selection)}>
          <QuoteIcon size={13} aria-hidden />
          <span>Quote</span>
          <Kbd>⌘L</Kbd>
        </Button>
        {onSideQuestion && (
          <Button variant="ghost" size="sm" onClick={() => openSideQuestion(selection)}>
            <MessageCircleQuestion size={13} aria-hidden />
            <span>Side Question</span>
            <Kbd>⌘E</Kbd>
          </Button>
        )}
      </div>
    )}
    <div className="composer-region" data-tour="composer">
      <div className="composer-wrap" style={chatSurfaceStyle(prefs)}>
        {sideQuestion && (
          <section className="side-question-panel" role="dialog" aria-label="Side question">
            <header className="side-question-head">
              <div className="flex min-w-0 items-center gap-2">
                <MessageCircleQuestion size={14} aria-hidden />
                <strong>Side question</strong>
                <span className="side-question-note">Isolated · won&apos;t affect main chat</span>
              </div>
              <IconButton icon="x" label="Close side question" size="sm" onClick={() => setSideQuestion(null)} />
            </header>
            <blockquote className="side-question-quote">{sideQuestion.quote}</blockquote>
            {(sideQuestion.history.length > 0 || sideQuestion.loading || sideQuestion.error) && (
              <div className="side-question-body">
                {sideQuestion.history.map((turn, index) => (
                  <div className={`side-question-turn side-question-${turn.role}`} key={index}>
                    {turn.role === 'user'
                      ? <p className="side-question-user-text">{turn.text}</p>
                      : <Markdown text={turn.text} />}
                  </div>
                ))}
                {sideQuestion.loading && (
                  <span role="status" className="working"><span className="working-ring" aria-hidden /> Thinking</span>
                )}
                {sideQuestion.error && <p role="alert" className="form-error">{sideQuestion.error}</p>}
              </div>
            )}
            <form className="side-question-form" onSubmit={(event) => { event.preventDefault(); void submitSideQuestion(); }}>
              <input
                ref={sideQuestionInputRef}
                data-ds-raw="side question input needing ref focus"
                className="side-question-input"
                type="text"
                aria-label="Side question input"
                placeholder="Ask about this excerpt…"
                value={sideQuestion.draft}
                maxLength={4000}
                disabled={sideQuestion.loading}
                onChange={(event) => setSideQuestion((prev) => prev ? { ...prev, draft: event.target.value } : null)}
              />
              <Button type="submit" variant="primary" size="sm" disabled={sideQuestion.loading || !sideQuestion.draft.trim()}>
                Ask
              </Button>
            </form>
          </section>
        )}
        {replies.length > 0 && <QuickReplies options={replies} />}
        <form className="lx-composer lx-composer-grow studio-composer" onSubmit={(event) => { event.preventDefault(); void send(); }}>
          <div className="lx-composer-card">
            {quotes.length > 0 && (
              <ul className="quote-chips" aria-label="Attached quotes">
                {quotes.map((quote, index) => (
                  <li className="quote-chip" key={`${quote.message_id || ''}:${quote.text}`}>
                    <QuoteIcon size={12} aria-hidden />
                    <span className="quote-chip-text" title={quote.text}>{quote.text}</span>
                    <IconButton
                      icon="x"
                      label="Remove quote"
                      size="sm"
                      onClick={() => {
                        setQuotes((prev) => prev.filter((_, i) => i !== index));
                        request.current = null;
                      }}
                    />
                  </li>
                ))}
              </ul>
            )}
            <AttachmentList files={files} disabled={sending} onChange={updateFiles} />
            <ComposerEditor ref={composerRef} value={draft} onChange={setDraft} label="Message" maxLength={20_000}
              placeholder={busy && canQueue ? 'Queue a follow-up (Enter) or steer (⌘↵)' : (lead?.name ? `Message ${lead.name}…` : 'Message…')}
              onEnter={(modified) => void send(modified && busy && canQueue ? 'interrupt' : undefined)} />
            {fileError && <p role="alert" className="form-error">{fileError}</p>}
            <div className="lx-composer-bar composer-toolbar">
              <AttachmentPicker files={files} disabled={sending} onChange={updateFiles} onError={setFileError} />
              <div className="composer-actions">
                <SendButton
                  type="submit"
                  label={busy && canQueue ? 'Queue message' : 'Send message'}
                  title={busy && canQueue ? 'Queue message (Enter), steer (⌘↵)' : 'Send message (Enter)'}
                  disabled={sending || (!draft.trim() && !files.length)}
                  onStop={busy && !draft.trim() && !files.length ? onStop : undefined}
                />
              </div>
            </div>
          </div>
          <div className="composer-meta composer-meta-chat">
            <div className="composer-scope">
              {agentControl}
              {kind !== 'agent' && <WorkContext icon={repo ? 'branch' : 'folder'} title={[spaceName, repo, branch].filter(Boolean).join(' · ')}>
                {repo ? [repo, branch].filter(Boolean).join(' / ') : [spaceName, 'no worktree'].filter(Boolean).join(' · ')}
              </WorkContext>}
            </div>
            <div className="composer-pickers">{effortControl}{accessControl}</div>
          </div>
        </form>
      </div>
    </div>
    </>}
  </section>;
}
