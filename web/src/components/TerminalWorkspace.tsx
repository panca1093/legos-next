import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { Columns2, Maximize2, Minimize2, PanelTop, Plus, Rows2, SquareTerminal, X } from 'lucide-react';
import { Terminal, type ITheme } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { ApiError, errorText, type Client, type Schema } from '../lib/client';
import { streamUrl } from '../lib/stream';
import { ResizeHandle } from './ResizeHandle';
import '@xterm/xterm/css/xterm.css';

export type TerminalTarget = { id: string; label: string; spaceId?: string; kind: 'source_id' | 'worktree_id' };
type Layout = { id: string; target: TerminalTarget }
  | { id: string; direction: 'right' | 'below'; size: number; first: Layout; second: Layout };
type Bounds = { x: number; y: number; w: number; h: number };
type Leaf = Extract<Layout, { target: TerminalTarget }>;
type Divider = Extract<Layout, { direction: string }>;

function edit(layout: Layout, id: string, change: (node: Layout) => Layout | null): Layout | null {
  if (layout.id === id) return change(layout);
  if ('target' in layout) return layout;
  const first = edit(layout.first, id, change);
  const second = edit(layout.second, id, change);
  return first && second ? { ...layout, first, second } : first || second;
}

function place(layout: Layout, bounds: Bounds, panes: (Leaf & Bounds)[], dividers: (Divider & Bounds)[]) {
  if ('target' in layout) {
    panes.push({ ...layout, ...bounds });
    return;
  }
  const { x, y, w, h } = bounds;
  const first = layout.size / 100;
  if (layout.direction === 'right') {
    const split = w * first;
    dividers.push({ ...layout, x: x + split, y, w, h });
    place(layout.first, { x, y, w: split, h }, panes, dividers);
    place(layout.second, { x: x + split, y, w: w - split, h }, panes, dividers);
  } else {
    const split = h * first;
    dividers.push({ ...layout, x, y: y + split, w, h });
    place(layout.first, { x, y, w, h: split }, panes, dividers);
    place(layout.second, { x, y: y + split, w, h: h - split }, panes, dividers);
  }
}

const whole = { x: 0, y: 0, w: 100, h: 100 };
const newPane = (target: TerminalTarget): Leaf => ({ id: crypto.randomUUID(), target });
const position = ({ x, y, w, h }: Bounds): CSSProperties => ({ left: `${x}%`, top: `${y}%`, width: `${w}%`, height: `${h}%` });

export function TerminalWorkspace({ api, targets, preferred, visible, dark, docked, onExpand }: {
  api: Client; targets: TerminalTarget[]; preferred?: TerminalTarget; visible: boolean;
  dark: boolean; docked: boolean; onExpand: () => void;
}) {
  const [initial] = useState(() => preferred ? newPane(preferred) : null);
  const [layout, setLayout] = useState<Layout | null>(initial);
  const [focused, setFocused] = useState(initial?.id);
  const [zoom, setZoom] = useState<string>();
  const [measured, setMeasured] = useState({ width: 0, height: 0 });
  const frame = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const observer = new ResizeObserver(([{ contentRect: { width, height } }]) => setMeasured({ width, height }));
    if (frame.current) observer.observe(frame.current);
    return () => observer.disconnect();
  }, []);

  const panes: (Leaf & Bounds)[] = [];
  const dividers: (Divider & Bounds)[] = [];
  if (layout) place(layout, whole, panes, dividers);

  function start(target: TerminalTarget) {
    const pane = newPane(target);
    setLayout(pane);
    setFocused(pane.id);
  }

  function split(pane: Leaf, direction: Divider['direction']) {
    const next = newPane(pane.target);
    setLayout((old) => old && edit(old, pane.id, (first) => ({
      id: crypto.randomUUID(), direction, size: 50, first, second: next,
    })));
    setFocused(next.id);
    setZoom(undefined);
  }

  function close(id: string) {
    setLayout((old) => old && edit(old, id, () => null));
    if (zoom === id) setZoom(undefined);
    if (focused === id) setFocused(panes.find((pane) => pane.id !== id)?.id);
  }

  return <div aria-label="Terminal workspace" className="terminal-workspace">
    {docked && <header className="terminal-dock-header">
      <span>Terminal</span>
      <button type="button" className="icon-button" aria-label="Open Terminal tab" title="Open Terminal tab" onClick={onExpand}>
        <PanelTop size={14} aria-hidden />
      </button>
    </header>}
    <div className="terminal-grid" ref={frame}>
      {!layout && <div className="terminal-empty">
        {preferred || targets[0] ? <button className="secondary-button" type="button" onClick={() => start(preferred || targets[0])}>
          <Plus size={14} aria-hidden /> New terminal
        </button> : <p>Add a repository or folder to open a terminal.</p>}
      </div>}
      {panes.map((pane) => <div key={pane.id} className="terminal-cell"
        hidden={Boolean(zoom && zoom !== pane.id)} style={position(zoom === pane.id ? whole : pane)}>
        <Pane api={api} pane={pane} targets={targets} dark={dark} active={visible && (!zoom || zoom === pane.id)}
          focused={focused === pane.id} zoomed={zoom === pane.id} split={panes.length > 1}
          onFocus={() => setFocused(pane.id)}
          onTarget={(target) => setLayout((old) => old && edit(old, pane.id, () => ({ id: pane.id, target })))}
          onSplit={(direction) => split(pane, direction)} onZoom={() => setZoom(zoom ? undefined : pane.id)}
          onClose={() => close(pane.id)} />
      </div>)}
      {!zoom && dividers.map((divider) => {
        const vertical = divider.direction === 'right';
        return <div className="terminal-divider" key={divider.id} style={{
          left: `${divider.x}%`, top: `${divider.y}%`,
          height: vertical ? `${divider.h}%` : undefined, width: vertical ? undefined : `${divider.w}%`,
        }}>
          <ResizeHandle orientation={vertical ? 'vertical' : 'horizontal'} label="Resize terminal panes"
            value={divider.size} min={20} max={80} defaultValue={50}
            pxPerUnit={Math.max(1, (vertical ? measured.width * divider.w : measured.height * divider.h) / 10_000)}
            onChange={(size) => setLayout((old) => old && edit(old, divider.id, (node) => ({ ...node, size })))} />
        </div>;
      })}
    </div>
  </div>;
}

function terminalTheme(css: CSSStyleDeclaration): ITheme {
  const color = (key: string) => css.getPropertyValue(`--${key}`).trim();
  return {
    background: color('surface'), foreground: color('ink'), cursor: color('accent'),
    cursorAccent: color('surface'), selectionBackground: color('accent-tint'),
    black: color('ink'), red: color('danger'), green: color('ok'), yellow: color('warn'),
    blue: color('code-fn'), magenta: color('code-str'), cyan: color('accent'), white: color('ink'),
    brightBlack: color('muted'), brightRed: color('danger'), brightGreen: color('ok'),
    brightYellow: color('warn'), brightBlue: color('code-fn'), brightMagenta: color('code-str'),
    brightCyan: color('accent'), brightWhite: color('ink'),
  };
}

function Pane({ api, pane, targets, active, dark, focused, zoomed, split, onFocus, onTarget, onSplit, onZoom, onClose }: {
  api: Client; pane: Leaf; targets: TerminalTarget[]; active: boolean; dark: boolean; focused: boolean;
  zoomed: boolean; split: boolean; onFocus: () => void; onTarget: (target: TerminalTarget) => void;
  onSplit: (direction: Divider['direction']) => void; onZoom: () => void; onClose: () => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const emulator = useRef<Terminal | null>(null);
  const wantsFocus = useRef(focused);
  wantsFocus.current = focused;
  const [title, setTitle] = useState('Terminal');
  const [status, setStatus] = useState('Connecting…');
  const [retry, setRetry] = useState(0);
  const [finished, setFinished] = useState(false);

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const css = getComputedStyle(element);
    const fontSize = Number.parseFloat(css.getPropertyValue('--type-mono-size'));
    const fontFamily = css.getPropertyValue('--font-mono').replace('ui-monospace', '"Symbols Nerd Font Mono", "MesloLGS NF", ui-monospace');
    const term = new Terminal({
      allowProposedApi: false, fontFamily, fontSize,
      theme: terminalTheme(css), minimumContrastRatio: 4.5,
    });
    const fitter = new FitAddon();
    term.loadAddon(fitter);
    term.open(element);
    emulator.current = term;
    setTitle('Terminal');
    setStatus('Connecting…');
    setFinished(false);
    let alive = true;
    let socket: WebSocket | undefined;
    let terminalId: string | undefined;
    let ready = false;
    let delay = 300;
    let reconnect: ReturnType<typeof setTimeout> | undefined;
    let requested = false;

    const resize = () => {
      if (ready && socket?.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify({ op: 'resize', cols: term.cols, rows: term.rows }));
      }
    };
    const fit = () => {
      if (!alive || !element.clientWidth || !element.clientHeight) return;
      const size = fitter.proposeDimensions();
      if (!size) return;
      term.resize(Math.min(size.cols, 1000), Math.min(size.rows, 1000));
      if (!requested) {
        requested = true;
        void open();
      }
    };
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    const fitFont = () => {
      if (!alive) return;
      const rowHeight = element.querySelector('.xterm-rows > div')?.getBoundingClientRect().height;
      if (rowHeight) term.options.lineHeight = Math.max(1, Number.parseFloat(css.getPropertyValue('--type-mono-line')) / rowHeight);
      fit();
    };
    void document.fonts.load(`${fontSize}px ${fontFamily.split(',')[0]}`).then(fitFont, fitFont);
    const send = (bytes: Uint8Array<ArrayBuffer>) => {
      if (!ready || socket?.readyState !== WebSocket.OPEN) return;
      const frameSize = 64 * 1024;
      for (let i = 0; i < bytes.length; i += frameSize) socket.send(bytes.subarray(i, i + frameSize));
    };
    const subscriptions = [
      term.onResize(resize),
      term.onData((text) => send(new TextEncoder().encode(text))),
      term.onBinary((data) => send(Uint8Array.from(data, (char) => char.charCodeAt(0)))),
    ];

    function fail(error: unknown) {
      if (!alive) return;
      setStatus(errorText(error));
      setFinished(true);
    }

    async function attach(id: string) {
      try {
        const url = await streamUrl(api, { target: 'terminal', terminal_id: id });
        if (!alive) return;
        const stream = new WebSocket(url);
        socket = stream;
        stream.binaryType = 'arraybuffer';
        stream.onmessage = ({ data }) => {
          if (!alive) return;
          if (data instanceof ArrayBuffer) {
            term.write(new Uint8Array(data));
            return;
          }
          const frame = JSON.parse(data);
          if (frame.op === 'ready') {
            term.reset();
            ready = true;
            delay = 300;
            setStatus('');
            resize();
          } else if (frame.op === 'exit') {
            setStatus(frame.code == null ? 'Shell exited' : `Shell exited (${frame.code})`);
            setFinished(true);
          }
        };
        stream.onclose = ({ code, reason }) => {
          if (!alive) return;
          ready = false;
          if (code === 1000 || code === 4003 || code === 4009 || code === 4010) {
            if (code !== 1000) setStatus(reason || 'Terminal closed');
            setFinished(true);
            return;
          }
          setStatus('Reconnecting…');
          reconnect = setTimeout(() => void attach(id), delay);
          delay = Math.min(delay * 2, 5_000);
        };
      } catch (error) {
        if (!alive) return;
        if (error instanceof ApiError && [401, 403, 404, 409].includes(error.status)) fail(error);
        else {
          setStatus('Reconnecting…');
          reconnect = setTimeout(() => void attach(id), delay);
          delay = Math.min(delay * 2, 5_000);
        }
      }
    }

    async function remove(id: string) {
      await api.request(`/terminals/${id}`, 'DELETE', undefined, undefined, true).catch(() => undefined);
    }

    function closeOnPageHide(event: PageTransitionEvent) {
      if (!event.persisted && terminalId) void remove(terminalId);
    }

    async function open() {
      try {
        const { data } = await api.request<Schema['Terminal']>('/terminals', 'POST', {
          [pane.target.kind]: pane.target.id, cols: term.cols, rows: term.rows,
        });
        terminalId = data.id;
        if (!alive) { await remove(data.id); return; }
        setTitle(data.title);
        await attach(data.id);
      } catch (error) { fail(error); }
    }

    window.addEventListener('pagehide', closeOnPageHide);
    fit();
    return () => {
      alive = false;
      window.removeEventListener('pagehide', closeOnPageHide);
      clearTimeout(reconnect);
      socket?.close();
      if (terminalId) void remove(terminalId);
      observer.disconnect();
      subscriptions.forEach((subscription) => subscription.dispose());
      emulator.current = null;
      term.dispose();
    };
  }, [api, pane.target.id, pane.target.kind, retry]);

  useEffect(() => {
    if (active && wantsFocus.current) emulator.current?.focus();
  }, [active, retry, pane.target.id]);

  useEffect(() => {
    if (emulator.current && host.current) emulator.current.options.theme = terminalTheme(getComputedStyle(host.current));
  }, [dark]);

  const options = targets.some(({ id }) => id === pane.target.id) ? targets : [pane.target, ...targets];
  return <section className="terminal-pane" aria-label={`Terminal in ${pane.target.label}`}
    data-focused={focused} onFocus={onFocus} onPointerDown={onFocus}>
    <header className="terminal-pane-header">
      <SquareTerminal size={12} aria-hidden />
      <strong>{title}</strong>
      <select aria-label="Worktree" value={pane.target.id} onChange={(event) => {
        const target = options.find(({ id }) => id === event.target.value);
        if (target) onTarget(target);
      }}>
        {options.map((target) => <option key={target.id} value={target.id}>{target.label}</option>)}
      </select>
      <span className="flex-1" />
      <div className="terminal-actions">
        <button type="button" className="icon-button" title="Split right" aria-label="Split right" onClick={() => onSplit('right')}><Columns2 size={14} aria-hidden /></button>
        <button type="button" className="icon-button" title="Split below" aria-label="Split below" onClick={() => onSplit('below')}><Rows2 size={14} aria-hidden /></button>
        {split && <button type="button" className="icon-button" title={zoomed ? 'Restore pane' : 'Maximize pane'}
          aria-label={zoomed ? 'Restore pane' : 'Maximize pane'} onClick={onZoom}>
          {zoomed ? <Minimize2 size={14} aria-hidden /> : <Maximize2 size={14} aria-hidden />}
        </button>}
        <button type="button" className="icon-button" title="Close pane" aria-label="Close pane" onClick={onClose}><X size={14} aria-hidden /></button>
      </div>
    </header>
    <div className="terminal-screen" ref={host} />
    {status && <div className="terminal-notice" role="status">
      {status}
      {finished && <button className="secondary-button" type="button" onClick={() => setRetry(retry + 1)}>Restart shell</button>}
    </div>}
  </section>;
}
