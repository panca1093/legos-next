import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Apple, Columns2, Loader2, Maximize2, Minimize2, Rows2, SquareTerminal, X } from 'lucide-react';
import type { SessionRecord } from '../types/studio';

/* Terminal workspace: split panes, each a mock shell on one worktree, themed with the app tokens. */

type Tone = 'cmd' | 'muted' | 'ok' | 'err' | 'warn' | 'plain';
interface Prompt {
  dir: string;
  branch: string;
  mod: number;
}
interface Line {
  tone: Tone;
  text: string;
  p?: Prompt;
}
interface Worktree {
  key: string;
  repo: string;
  branch: string;
}
interface Pane {
  wt: string;
  title: string;
  lines: Line[];
  input: string;
  running: boolean;
  cwd: string;
  hist: string[];
  hi: number;
  caret: number;
}
type Node =
  | { kind: 'pane'; id: string }
  | { kind: 'split'; id: string; dir: 'row' | 'col'; size: number; a: Node; b: Node };

const TONE: Record<Tone, string> = {
  cmd: 'text-[var(--ink)] font-semibold',
  muted: 'text-[var(--muted)]',
  ok: 'text-[var(--ok)]',
  err: 'text-[var(--danger)]',
  warn: 'text-[var(--warn)]',
  plain: 'text-[var(--ink-2)]',
};

const TEST_RUN: Line[] = [
  { tone: 'muted', text: 'go test ./...' },
  { tone: 'ok', text: 'ok    handlers      0.412s' },
  { tone: 'ok', text: 'ok    internal/db   1.208s' },
  { tone: 'ok', text: 'ok    internal/auth 0.371s' },
  { tone: 'ok', text: '✓ 3 packages passed · 1.99s' },
];

const HELP: Line[] = [
  { tone: 'muted', text: 'try: git status · git log · git worktree list · ls · go test ./... · clear' },
  { tone: 'muted', text: 'agents can drive this: legos run --label tests --split=below -- go test ./...' },
];

let nextId = 1;
const uid = (p: string) => `${p}${nextId++}`;

const splitLeaf = (n: Node, id: string, dir: 'row' | 'col', fresh: string): Node =>
  n.kind === 'pane'
    ? n.id === id
      ? { kind: 'split', id: uid('s'), dir, size: 50, a: n, b: { kind: 'pane', id: fresh } }
      : n
    : { ...n, a: splitLeaf(n.a, id, dir, fresh), b: splitLeaf(n.b, id, dir, fresh) };

const removeLeaf = (n: Node, id: string): Node | null => {
  if (n.kind === 'pane') return n.id === id ? null : n;
  const a = removeLeaf(n.a, id);
  const b = removeLeaf(n.b, id);
  if (!a) return b;
  if (!b) return a;
  return { ...n, a, b };
};

const resize = (n: Node, id: string, size: number): Node =>
  n.kind === 'pane' ? n : n.id === id ? { ...n, size } : { ...n, a: resize(n.a, id, size), b: resize(n.b, id, size) };

const leaves = (n: Node): string[] => (n.kind === 'pane' ? [n.id] : [...leaves(n.a), ...leaves(n.b)]);

const DIRS = ['cmd', 'handlers', 'internal'];
const FILES = ['go.mod', 'go.sum', 'README.md'];
const COMMANDS = ['git status', 'git log', 'git worktree list', 'go test ./...', 'ls', 'cd', 'pwd', 'cat', 'echo', 'whoami', 'date', 'history', 'clear', 'help', 'legos run --label tests --split=below -- go test ./...'];

function respond(cmd: string, pane: Pane, wt: Worktree, worktrees: Worktree[]): { lines: Line[]; cwd?: string } {
  const c = cmd.trim();
  const [head, ...args] = c.split(/\s+/);
  const plain = (...t: string[]): { lines: Line[] } => ({ lines: t.map((text) => ({ tone: 'plain' as const, text })) });
  if (c === 'git status') return { lines: [{ tone: 'plain', text: `On branch ${wt.branch}` }, { tone: 'ok', text: 'nothing to commit, working tree clean' }] };
  if (c === 'git log' || c === 'git log --oneline -3') return plain('3e1a2c4 Add health handler and tests', '8dc01b2 Bump pgx to 5.7', '91ab0c2 Retry webhook delivery');
  if (c === 'git worktree list')
    return plain(...worktrees.filter((w) => w.repo === wt.repo).map((w) => `~/code/${w.repo}${w.branch === 'main' ? '' : `/.legos/wt/${w.branch.split('/').pop()}`}  [${w.branch}]`));
  if (head === 'ls') return plain(pane.cwd ? 'handler.go  handler_test.go' : [...DIRS.map((d) => `${d}/`), ...FILES].join('  '));
  if (head === 'pwd') return plain(`/Users/panca/code/${wt.repo}${pane.cwd ? `/${pane.cwd}` : ''}`);
  if (head === 'whoami') return plain('panca');
  if (head === 'date') return plain(new Date().toString().replace(/ GMT.*/, ''));
  if (head === 'echo') return plain(args.join(' '));
  if (head === 'history') return plain(...pane.hist.map((h, i) => `${String(i + 1).padStart(4)}  ${h}`));
  if (head === 'cat') return args[0] === 'go.mod' ? plain(`module github.com/amartha/${wt.repo}`, '', 'go 1.23') : args[0] === 'README.md' ? plain(`# ${wt.repo}`, 'Payments API.') : { lines: [{ tone: 'err', text: `cat: ${args[0] ?? ''}: No such file or directory` }] };
  if (head === 'cd') {
    const t = args[0] ?? '';
    if (!t || t === '~' || t === '..' || t === '/') return { lines: [], cwd: '' };
    if (DIRS.includes(t.replace(/\/$/, ''))) return { lines: [], cwd: t.replace(/\/$/, '') };
    return { lines: [{ tone: 'err', text: `cd: no such file or directory: ${t}` }] };
  }
  if (c === 'help') return { lines: HELP };
  return { lines: [{ tone: 'err', text: `zsh: command not found: ${head}` }] };
}

const promptOf = (pane: Pane, wt: Worktree): Prompt => ({
  dir: `${wt.repo}${pane.cwd ? `/${pane.cwd}` : ''}`,
  branch: wt.branch,
  mod: wt.branch === 'main' ? 0 : (wt.branch.length % 4) + 1,
});

/* powerlevel10k-style segments: OS, directory, git. Arrow shapes via clip-path. */
const ARROW = 'polygon(0 0, calc(100% - 9px) 0, 100% 50%, calc(100% - 9px) 100%, 0 100%)';
const CAP = 'polygon(9px 0, calc(100% - 9px) 0, 100% 50%, calc(100% - 9px) 100%, 9px 100%, 0 50%)';

function PromptBar({ p }: { p: Prompt }) {
  const seg = 'inline-flex h-[var(--type-mono-line)] items-center whitespace-nowrap pr-4 pl-2 text-label';
  const clean = p.mod === 0;
  return (
    <div className="my-1 inline-flex items-center font-mono">
      <span className={`${seg} -mr-2 bg-[var(--term-os)] pl-3 pr-4 text-[var(--term-os-ink)]`} style={{ clipPath: CAP }} aria-hidden="true">
        <Apple className="h-3 w-3" />
      </span>
      <span className={`${seg} -mr-2 bg-[var(--term-dir)] text-[var(--term-dir-ink)]`} style={{ clipPath: ARROW }}>
        ~/Doc/M/P/<b>{p.dir}</b>
      </span>
      <span className={`${seg} ${clean ? 'bg-[var(--term-clean)] text-[var(--term-clean-ink)]' : 'bg-[var(--term-dirty)] text-[var(--term-dirty-ink)]'}`} style={{ clipPath: ARROW }}>
        ⎇ {p.branch}
        {clean ? '' : ` !${p.mod}`}
      </span>
    </div>
  );
}


export function TerminalWorkspace({ sessions, activeSession }: { sessions: SessionRecord[]; activeSession?: SessionRecord }) {
  const worktrees = useMemo(() => {
    const seen = new Map<string, Worktree>();
    const repo = activeSession?.repoName;
    for (const s of sessions) {
      if (!s.repoName || (repo && s.repoName !== repo)) continue;
      const branch = s.branch || 'main';
      const key = `${s.repoName}:${branch}`;
      if (!seen.has(key)) seen.set(key, { key, repo: s.repoName, branch });
    }
    if (seen.size === 0) seen.set('scratch:main', { key: 'scratch:main', repo: 'scratch', branch: 'main' });
    return [...seen.values()];
  }, [sessions, activeSession?.repoName]);

  const firstWt = activeSession?.repoName ? `${activeSession.repoName}:${activeSession.branch || 'main'}` : worktrees[0].key;
  const wtOf = (key: string) => worktrees.find((w) => w.key === key) ?? worktrees[0];

  const [initial] = useState(() => uid('p'));
  const [tree, setTree] = useState<Node>({ kind: 'pane', id: initial });
  const [panes, setPanes] = useState<Record<string, Pane>>({
    [initial]: { wt: firstWt, title: 'zsh', lines: [{ tone: 'plain', text: `Last login: ${new Date().toString().slice(0, 24)} on console` }, { tone: 'plain', text: 'You have new mail.' }, { tone: 'muted', text: 'type help to see what works in this prototype' }], input: '', running: false, cwd: '', hist: [], hi: -1, caret: 0 },
  });
  const [focus, setFocus] = useState(initial);
  const [zoom, setZoom] = useState<string | null>(null);

  const patch = useCallback((id: string, fn: (p: Pane) => Pane) => setPanes((all) => (all[id] ? { ...all, [id]: fn(all[id]) } : all)), []);
  const append = useCallback((id: string, lines: Line[]) => patch(id, (p) => ({ ...p, lines: [...p.lines, ...lines] })), [patch]);

  const addPane = (from: string, dir: 'row' | 'col', init?: Partial<Pane>) => {
    const id = uid('p');
    setPanes((all) => ({ ...all, [id]: { wt: all[from]?.wt ?? firstWt, title: 'zsh', lines: [], input: '', running: false, cwd: '', hist: [], hi: -1, caret: 0, ...init } }));
    setTree((t) => splitLeaf(t, from, dir, id));
    setFocus(id);
    setZoom(null);
    return id;
  };

  const closePane = (id: string) => {
    setTree((t) => {
      const next = removeLeaf(t, id);
      if (!next) return t;
      setFocus((f) => (f === id ? leaves(next)[0] : f));
      setPanes((all) => {
        const { [id]: _gone, ...rest } = all;
        return rest;
      });
      return next;
    });
    setZoom((z) => (z === id ? null : z));
  };

  const streamTests = (id: string, wt: Worktree, then?: () => void) => {
    cancelled.current.delete(id);
    patch(id, (p) => ({ ...p, running: true }));
    TEST_RUN.forEach((line, i) =>
      setTimeout(() => {
        if (cancelled.current.has(id)) {
          if (i === TEST_RUN.length - 1) cancelled.current.delete(id);
          return;
        }
        append(id, [{ ...line, text: line.text.replace('handlers', `${wt.repo}/handlers`.slice(0, 40)) }]);
        if (i === TEST_RUN.length - 1) {
          patch(id, (p) => ({ ...p, running: false }));
          then?.();
        }
      }, 380 * (i + 1))
    );
  };

  const run = (id: string) => {
    const pane = panes[id];
    const raw = pane.input.trim();
    if (pane.running) return;
    const wt = wtOf(pane.wt);
    patch(id, (p) => ({ ...p, input: '', caret: 0, hi: -1, hist: raw && p.hist[p.hist.length - 1] !== raw ? [...p.hist, raw] : p.hist }));
    if (!raw) return append(id, [{ tone: 'cmd', text: '', p: promptOf(pane, wt) }]);
    if (raw === 'clear') return patch(id, (p) => ({ ...p, lines: [] }));
    append(id, [{ tone: 'cmd', text: raw, p: promptOf(pane, wt) }]);
    const drive = /^legos run (?:--label (\S+) )?--split=(below|right) -- (.+)$/.exec(raw);
    if (drive) {
      const [, label = 'run', where, command] = drive;
      const fresh = addPane(id, where === 'below' ? 'col' : 'row', { title: label, wt: pane.wt, lines: [{ tone: 'cmd', text: command, p: promptOf(pane, wt) }] });
      append(id, [{ tone: 'ok', text: `✓ started block ${fresh.slice(1).padStart(4, '0')}7f3e` }, { tone: 'muted', text: `  labelled ${label}, running in a pane ${where}` }]);
      if (command.startsWith('go test') || command.startsWith('make test')) streamTests(fresh, wt);
      else setTimeout(() => append(fresh, respond(command, pane, wt, worktrees).lines), 300);
      return;
    }
    if (raw.startsWith('go test')) return streamTests(id, wt);
    setTimeout(() => {
      const out = respond(raw, pane, wt, worktrees);
      append(id, out.lines);
      if (out.cwd !== undefined) patch(id, (p) => ({ ...p, cwd: out.cwd as string }));
    }, 90);
  };

  const cancel = (id: string) => {
    patch(id, (p) => ({ ...p, running: false, input: '', caret: 0, lines: [...p.lines, { tone: 'err', text: '^C' }] }));
    cancelled.current.add(id);
  };
  const cancelled = useRef(new Set<string>());

  const dragRef = useRef<HTMLDivElement | null>(null);
  const render = (n: Node): React.ReactNode =>
    n.kind === 'pane' ? (
      <PaneView
        key={n.id}
        pane={panes[n.id]}
        worktrees={worktrees}
        wt={wtOf(panes[n.id].wt)}
        focused={focus === n.id}
        zoomed={zoom === n.id}
        single={leaves(tree).length === 1}
        onFocus={() => setFocus(n.id)}
        onInput={(v) => patch(n.id, (p) => ({ ...p, input: v }))}
        onRun={() => run(n.id)}
        onCancel={() => cancel(n.id)}
        onClear={() => patch(n.id, (p) => ({ ...p, lines: [] }))}
        onPatch={(fn) => patch(n.id, fn)}
        onWorktree={(k) => patch(n.id, (p) => ({ ...p, wt: k }))}
        onSplit={(dir) => addPane(n.id, dir)}
        onZoom={() => setZoom((z) => (z === n.id ? null : n.id))}
        onClose={() => closePane(n.id)}
      />
    ) : (
      <SplitView key={n.id} node={n} onResize={(size) => setTree((t) => resize(t, n.id, size))}>
        {render(n.a)}
        {render(n.b)}
      </SplitView>
    );

  return (
    <div ref={dragRef} aria-label="Terminal" className="flex min-h-0 flex-1 bg-[var(--canvas)] p-2">
      {zoom && panes[zoom] ? render({ kind: 'pane', id: zoom }) : render(tree)}
    </div>
  );
}

function SplitView({ node, onResize, children }: { node: Extract<Node, { kind: 'split' }>; onResize: (size: number) => void; children: React.ReactNode[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const row = node.dir === 'row';
  const onDown = (e: React.PointerEvent) => {
    const el = ref.current;
    if (!el) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const r = el.getBoundingClientRect();
      const pct = row ? ((ev.clientX - r.left) / r.width) * 100 : ((ev.clientY - r.top) / r.height) * 100;
      onResize(Math.min(80, Math.max(20, pct)));
    };
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  };
  return (
    <div ref={ref} className={`flex min-h-0 min-w-0 flex-1 ${row ? 'flex-row' : 'flex-col'}`}>
      <div className="flex min-h-0 min-w-0" style={{ flex: `${node.size} 1 0%` }}>{children[0]}</div>
      <div
        role="separator"
        aria-orientation={row ? 'vertical' : 'horizontal'}
        onPointerDown={onDown}
        className={`group flex shrink-0 items-center justify-center ${row ? 'w-2 cursor-col-resize' : 'h-2 cursor-row-resize'}`}
      >
        <span className={`rounded-full bg-[var(--line)] transition-colors group-hover:bg-[var(--accent)] ${row ? 'h-8 w-0.5' : 'h-0.5 w-8'}`} />
      </div>
      <div className="flex min-h-0 min-w-0" style={{ flex: `${100 - node.size} 1 0%` }}>{children[1]}</div>
    </div>
  );
}

interface PaneViewProps {
  pane: Pane;
  worktrees: Worktree[];
  wt: Worktree;
  focused: boolean;
  zoomed: boolean;
  single: boolean;
  onFocus: () => void;
  onInput: (v: string) => void;
  onRun: () => void;
  onCancel: () => void;
  onClear: () => void;
  onPatch: (fn: (p: Pane) => Pane) => void;
  onWorktree: (key: string) => void;
  onSplit: (dir: 'row' | 'col') => void;
  onZoom: () => void;
  onClose: () => void;
}

function PaneView({ pane, worktrees, wt, focused, zoomed, single, onFocus, onInput, onRun, onCancel, onClear, onPatch, onWorktree, onSplit, onZoom, onClose }: PaneViewProps) {
  const endRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' });
  }, [pane.lines.length, pane.input, pane.running]);
  useEffect(() => {
    if (focused) inputRef.current?.focus();
  }, [focused, pane.running]);

  const icon = 'rounded-ds-xs p-1 text-[var(--muted)] transition-colors hover:bg-[var(--surface-3)] hover:text-[var(--ink)]';
  return (
    <section
      tabIndex={-1}
      onMouseDown={onFocus}
      onKeyDown={(e) => {
        if (pane.running && e.ctrlKey && e.key === 'c') onCancel();
      }}
      className={`term-pane group/pane flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-ds-md border bg-[var(--surface)] transition-[border-color,box-shadow] duration-200 ${
        focused ? 'border-[var(--accent)]/45 shadow-[0_0_0_3px_var(--accent-tint)]' : 'border-[var(--line)]'
      }`}
    >
      <header className="flex h-8 shrink-0 items-center gap-2 px-3 font-mono text-label text-[var(--ink-2)]">
        {pane.running ? <Loader2 className="h-3 w-3 animate-spin text-[var(--accent)]" /> : <SquareTerminal className="h-3 w-3 text-[var(--muted)]" />}
        <span className="font-semibold text-[var(--ink)]">{pane.title}</span>
        <select
          value={wt.key}
          onChange={(e) => onWorktree(e.target.value)}
          aria-label="Worktree"
          className="min-w-0 max-w-56 truncate rounded-ds-xs bg-transparent text-[var(--muted)] outline-none hover:text-[var(--ink)]"
        >
          {worktrees.map((w) => (
            <option key={w.key} value={w.key} className="bg-[var(--surface)]">
              {w.repo} · {w.branch}
            </option>
          ))}
        </select>
        <span className="flex-1" />
        <div className="flex items-center gap-1 opacity-0 transition-opacity group-hover/pane:opacity-100 focus-within:opacity-100">
          <button type="button" onClick={() => onSplit('row')} title="Split right" aria-label="Split right" className={icon}>
            <Columns2 className="h-3.5 w-3.5" />
          </button>
          <button type="button" onClick={() => onSplit('col')} title="Split below" aria-label="Split below" className={icon}>
            <Rows2 className="h-3.5 w-3.5" />
          </button>
          {!single || zoomed ? (
            <button type="button" onClick={onZoom} title={zoomed ? 'Restore' : 'Maximize'} aria-label={zoomed ? 'Restore pane' : 'Maximize pane'} className={icon}>
              {zoomed ? <Minimize2 className="h-3.5 w-3.5" /> : <Maximize2 className="h-3.5 w-3.5" />}
            </button>
          ) : null}
          {!single ? (
            <button type="button" onClick={onClose} title="Close pane" aria-label="Close pane" className={icon}>
              <X className="h-3.5 w-3.5" />
            </button>
          ) : null}
        </div>
      </header>

      <div className="min-h-0 flex-1 cursor-text overflow-auto px-3 pb-3 font-mono text-body-sm leading-[var(--type-mono-line)] whitespace-pre-wrap" onClick={() => inputRef.current?.focus()}>
        {pane.lines.map((l, i) => (
          <div key={i} className={`term-line ${TONE[l.tone]}`}>
            {l.p ? <PromptBar p={l.p} /> : null}
            {l.p ? (l.text ? <div>{l.text}</div> : null) : l.text || ' '}
          </div>
        ))}
        {pane.running ? null : (
          <div className="relative text-[var(--ink)]">
            <PromptBar p={promptOf(pane, wt)} />
            <div className="flex flex-wrap items-center">
            <span>{pane.input.slice(0, pane.caret)}</span>
            <span className={`term-cursor inline-block h-4 w-2 ${focused ? 'bg-[var(--accent)]' : 'border border-[var(--accent)]'}`} />
            <span>{pane.input.slice(pane.caret)}</span>
            </div>
            <input
              ref={inputRef}
              value={pane.input}
              onChange={(e) => onPatch((p) => ({ ...p, input: e.target.value, caret: e.target.selectionStart ?? e.target.value.length }))}
              onSelect={(e) => {
                const c = e.currentTarget.selectionStart ?? 0;
                if (c !== pane.caret) onPatch((p) => ({ ...p, caret: c }));
              }}
              onKeyDown={(e) => {
                const k = e.key;
                if (k === 'Enter') return onRun();
                if (e.ctrlKey && k === 'l') {
                  e.preventDefault();
                  return onClear();
                }
                if (e.ctrlKey && k === 'c') {
                  e.preventDefault();
                  return onPatch((p) => ({ ...p, lines: [...p.lines, { tone: 'cmd', text: `${p.input}^C`, p: promptOf(p, wt) }], input: '', caret: 0 }));
                }
                if (k === 'ArrowUp' || k === 'ArrowDown') {
                  e.preventDefault();
                  return onPatch((p) => {
                    const hi = k === 'ArrowUp' ? Math.min(p.hist.length - 1, p.hi + 1) : Math.max(-1, p.hi - 1);
                    const v = hi < 0 ? '' : p.hist[p.hist.length - 1 - hi];
                    return { ...p, hi, input: v, caret: v.length };
                  });
                }
                if (k === 'Tab') {
                  e.preventDefault();
                  return onPatch((p) => {
                    const hit = p.input ? COMMANDS.filter((c) => c.startsWith(p.input)) : [];
                    if (hit.length === 1) return { ...p, input: hit[0], caret: hit[0].length };
                    const base = p.input.split(' ');
                    const last = base[base.length - 1];
                    const names = [...DIRS.map((d) => `${d}/`), ...FILES].filter((n) => last && n.startsWith(last));
                    if (names.length === 1 && base.length > 1) {
                      const v = [...base.slice(0, -1), names[0]].join(' ');
                      return { ...p, input: v, caret: v.length };
                    }
                    return p;
                  });
                }
              }}
              aria-label={`Command in ${wt.repo}`}
              autoCapitalize="off"
              autoComplete="off"
              spellCheck={false}
              className="absolute inset-0 h-full w-full opacity-0"
            />
          </div>
        )}
        <div ref={endRef} />
      </div>
    </section>
  );
}
