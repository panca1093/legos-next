import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Asterisk,
  Blocks,
  Check,
  CheckCircle2,
  Circle,
  CodeXml,
  ExternalLink,
  FlaskConical,
  Loader2,
  Moon,
  Orbit,
  Pi,
  Sun,
  XCircle,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { AgentFigure, FIGURE_OUTFITS, FigureOutfitContext } from './AgentFigure';
import type { FigureOutfit } from './AgentFigure';
import { OrchestratorChat } from './OrchestratorChat';
import type { ChatState, Client, OpeningResult } from './OrchestratorChat';

export const FOCUS = 'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]';
const pill = `inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap rounded-ds-pill font-medium transition-colors disabled:cursor-default disabled:opacity-40 ${FOCUS}`;
export const BTN = {
  primary: `${pill} h-control-lg px-5 text-body-sm bg-[var(--primary)] text-[var(--on-primary)] hover:opacity-90`,
  accent: `${pill} h-control-md px-4 text-body-sm bg-[var(--accent)] text-[var(--on-accent)] hover:opacity-90`,
  quiet: `${pill} h-control-md px-4 text-body-sm border border-[var(--line)] bg-[var(--surface)] text-[var(--ink-2)] hover:bg-[var(--surface-3)] hover:text-[var(--ink)]`,
  ghost: `${pill} h-control-md px-3 text-body-sm text-[var(--muted)] hover:bg-[var(--surface-3)] hover:text-[var(--ink)]`,
  link: `rounded-ds-xs text-body-sm font-medium text-[var(--accent)] underline-offset-2 hover:underline ${FOCUS}`,
};

type Login = 'paste' | 'device' | 'google' | 'none';
type EngineKey = 'claude' | 'codex' | 'antigravity' | 'pi';
interface Engine {
  key: EngineKey;
  name: string;
  icon: LucideIcon;
  login: Login;
  /** Mock: how long preparing takes, and whether a login already exists. */
  prepMs: number;
  signedIn?: boolean;
  models: string[];
}

const ENGINES: Engine[] = [
  { key: 'claude', name: 'Claude Code', icon: Asterisk, login: 'paste', prepMs: 2000, models: ['Opus', 'Sonnet', 'Haiku'] },
  { key: 'codex', name: 'Codex', icon: CodeXml, login: 'device', prepMs: 1500, signedIn: true, models: ['GPT-5', 'GPT-5 Codex', 'GPT-5 Codex Mini'] },
  { key: 'antigravity', name: 'Antigravity', icon: Orbit, login: 'google', prepMs: 6500, models: ['Gemini 3 Pro', 'Gemini 3 Flash'] },
  { key: 'pi', name: 'Pi', icon: Pi, login: 'none', prepMs: 1200, signedIn: true, models: ['claude-sonnet', 'gpt-5'] },
];
const engineOf = (k: EngineKey) => ENGINES.find((e) => e.key === k)!;

type Cause = 'offline' | 'disk' | 'cancelled' | 'expired' | 'rejected' | 'node';
const CAUSE: Record<Cause, (engine: string) => string> = {
  offline: () => "You're offline. Connect to the internet, then try again.",
  disk: () => 'Your disk is full. Free some space, then try again.',
  cancelled: () => 'Sign-in was cancelled in the browser.',
  expired: () => 'The sign-in code expired.',
  rejected: () => 'The sign-in page did not accept that code.',
  node: (engine) => `Legos needs Node.js to set up ${engine}. Install it from nodejs.org, then try again.`,
};

type Panel =
  | { s: 'preparing'; slow: boolean }
  | { s: 'signin'; step: 'start' | 'paste' | 'finishing' | 'waiting' }
  | { s: 'signed-in' }
  | { s: 'switch' }
  | { s: 'failed'; cause: Cause };

type Screen = 'setup' | 'preparing' | 'chat' | 'figures';
const STEPS = (name: string, engine: string) => [`Create ${name}'s profile`, `Start ${engine}`, 'Check workspace access', 'Prepare first message'];
const STATUS = (model: string) => ['Setting up your orchestrator…', `Opening a session with ${model}…`, 'Checking which apps are connected…', 'Ready. Opening Home chat…'];

/** Every state the prototype can show, reachable from the States menu and from ?onboarding=v0.3&state=<id>. */
const STATES: { id: string; group: string; label: string; engine?: EngineKey; panel?: Panel; screen: Screen; step?: number; chat?: ChatState }[] = [
  { id: 'pick', group: 'Meet your first agent', label: 'Ready to start', engine: 'codex', panel: { s: 'signed-in' }, screen: 'setup' },
  { id: 'prep', group: 'Meet your first agent', label: 'Preparing the harness', engine: 'claude', panel: { s: 'preparing', slow: false }, screen: 'setup' },
  { id: 'prep-slow', group: 'Meet your first agent', label: 'Preparing, after 5 s', engine: 'antigravity', panel: { s: 'preparing', slow: true }, screen: 'setup' },
  { id: 'claude-signin', group: 'Meet your first agent', label: 'Claude: open sign-in page', engine: 'claude', panel: { s: 'signin', step: 'start' }, screen: 'setup' },
  { id: 'claude-paste', group: 'Meet your first agent', label: 'Claude: paste the code', engine: 'claude', panel: { s: 'signin', step: 'paste' }, screen: 'setup' },
  { id: 'claude-finishing', group: 'Meet your first agent', label: 'Claude: finishing', engine: 'claude', panel: { s: 'signin', step: 'finishing' }, screen: 'setup' },
  { id: 'codex-code', group: 'Meet your first agent', label: 'Codex: device code', engine: 'codex', panel: { s: 'signin', step: 'start' }, screen: 'setup' },
  { id: 'agy-google', group: 'Meet your first agent', label: 'Antigravity: Google', engine: 'antigravity', panel: { s: 'signin', step: 'start' }, screen: 'setup' },
  { id: 'switch', group: 'Meet your first agent', label: 'Switch account', engine: 'claude', panel: { s: 'switch' }, screen: 'setup' },
  ...(['offline', 'cancelled', 'expired', 'node'] as Cause[]).map((cause) => ({
    id: `fail-${cause}`,
    group: 'Meet your first agent',
    label: `Failed: ${{ offline: 'offline', cancelled: 'cancelled', expired: 'code expired', node: 'Node.js missing', disk: 'disk full', rejected: 'code rejected' }[cause]}`,
    engine: (cause === 'node' ? 'codex' : 'claude') as EngineKey,
    panel: { s: 'failed', cause } as Panel,
    screen: 'setup' as Screen,
  })),
  { id: 'starting', group: 'Preparing', label: 'Checking workspace access', engine: 'codex', panel: { s: 'signed-in' }, screen: 'preparing', step: 2 },
  { id: 'figures', group: 'Agent figure', label: 'Compare outfits', engine: 'claude', panel: { s: 'signed-in' }, screen: 'figures' },
  { id: 'chat', group: 'Opening chat', label: 'Setup complete, asks your name', engine: 'codex', screen: 'chat', chat: 'greeting' },
  { id: 'chat-about', group: 'Opening chat', label: 'Three ways to begin', engine: 'codex', screen: 'chat', chat: 'about' },
  { id: 'chat-plan', group: 'Opening chat', label: 'Plan with me: a plan of goals', engine: 'codex', screen: 'chat', chat: 'plan' },
  { id: 'chat-task', group: 'Opening chat', label: 'Got a task in mind?', engine: 'codex', screen: 'chat', chat: 'task' },
  { id: 'chat-brainstorm', group: 'Opening chat', label: 'Brainstorm first', engine: 'codex', screen: 'chat', chat: 'brainstorm' },
  { id: 'chat-proposal', group: 'Opening chat', label: 'Proposal, no repo needed', engine: 'codex', screen: 'chat', chat: 'proposal' },
  { id: 'chat-revise', group: 'Opening chat', label: 'Proposal: revise', engine: 'codex', screen: 'chat', chat: 'revise' },
  { id: 'chat-repo', group: 'Opening chat', label: 'Proposal asks for its repo', engine: 'codex', screen: 'chat', chat: 'repo' },
  { id: 'chat-repo-picked', group: 'Opening chat', label: 'Repo folder chosen', engine: 'codex', screen: 'chat', chat: 'repo-picked' },
  { id: 'chat-agent', group: 'Opening chat', label: 'Accepted, suggests an agent', engine: 'codex', screen: 'chat', chat: 'agent' },
  { id: 'chat-approval', group: 'Opening chat', label: 'Working, asks to run a command', engine: 'codex', screen: 'chat', chat: 'approval' },
  { id: 'chat-done', group: 'Opening chat', label: 'Done, pull request ready', engine: 'codex', screen: 'chat', chat: 'done' },
  { id: 'chat-returning', group: 'Opening chat', label: 'Returning: your work', engine: 'codex', screen: 'chat', chat: 'returning' },
];

interface OnboardingV3Props {
  dark: boolean;
  onToggleDark: () => void;
  onFinish: (result?: OpeningResult) => void;
}

const SELECT = `h-control-md w-full rounded-ds-sm border border-[var(--line-strong)] bg-[var(--surface)] px-3 text-body-sm text-[var(--ink)] disabled:opacity-40 focus:border-[var(--accent)] focus:outline-none focus:ring-4 focus:ring-[var(--accent-tint)]`;

export function OnboardingV3({ dark, onToggleDark, onFinish }: OnboardingV3Props) {
  const params = new URLSearchParams(window.location.search);
  const initial = STATES.find((s) => s.id === params.get('state'));
  const [screen, setScreen] = useState<Screen>(initial?.screen ?? 'setup');
  const [engineKey, setEngineKey] = useState<EngineKey>(initial?.engine ?? 'codex');
  const [panel, setPanel] = useState<Panel>(initial?.panel ?? { s: 'signed-in' });
  const [model, setModel] = useState(engineOf(initial?.engine ?? 'codex').models[0]);
  const [name, setName] = useState('Rhea');
  const agentName = name.trim() || 'Rhea';
  const [client, setClient] = useState<Client>(params.get('client') === 'web' ? 'web' : 'app');
  const [palette, setPalette] = useState<FigureOutfit>(FIGURE_OUTFITS.find((f) => f.id === params.get('fig'))?.id ?? 'planner');
  const [chatStart, setChatStart] = useState<ChatState>(initial?.chat ?? 'greeting');
  const [chatKey, setChatKey] = useState(0);
  const [step, setStep] = useState(initial?.step ?? 0);
  // Deep-linked states hold still for screenshots; anything the user does starts the mock timers.
  const [live, setLive] = useState(!initial);
  const prepStart = useRef(Date.now());
  const engine = engineOf(engineKey);
  const position = FIGURE_OUTFITS.findIndex((f) => f.id === palette);
  const turn = (by: number) => setPalette(FIGURE_OUTFITS[(position + by + FIGURE_OUTFITS.length) % FIGURE_OUTFITS.length].id);
  const ready = panel.s === 'signed-in';

  useEffect(() => {
    if (!live || screen !== 'setup') return;
    const timers: number[] = [];
    const after = (ms: number, fn: () => void) => timers.push(window.setTimeout(fn, ms));
    if (panel.s === 'preparing') {
      const elapsed = Date.now() - prepStart.current;
      if (!panel.slow) after(5000 - elapsed, () => setPanel({ s: 'preparing', slow: true }));
      after(engine.prepMs - elapsed, () => setPanel(engine.signedIn ? { s: 'signed-in' } : { s: 'signin', step: 'start' }));
    } else if (panel.s === 'signin' && panel.step === 'finishing') {
      after(1500, () => setPanel({ s: 'signed-in' }));
    } else if (panel.s === 'signin' && panel.step === 'waiting') {
      after(2500, () => setPanel({ s: 'signed-in' }));
    }
    return () => timers.forEach((t) => window.clearTimeout(t));
  }, [live, screen, engine, panel]);

  useEffect(() => {
    if (!live || screen !== 'preparing') return;
    const timer = window.setTimeout(() => (step === 3 ? (setChatStart('greeting'), setScreen('chat')) : setStep(step + 1)), [800, 1050, 1250, 650][step]);
    return () => window.clearTimeout(timer);
  }, [live, screen, step]);

  const choose = (key: EngineKey) => {
    setLive(true);
    setEngineKey(key);
    setModel(engineOf(key).models[0]);
    prepStart.current = Date.now();
    setPanel({ s: 'preparing', slow: false });
  };
  const act = (next: Panel) => {
    setLive(true);
    setPanel(next);
  };
  const start = () => {
    setLive(true);
    setStep(0);
    setScreen('preparing');
  };
  const jump = (id: string) => {
    const st = STATES.find((s) => s.id === id)!;
    setLive(false);
    setScreen(st.screen);
    setStep(st.step ?? 0);
    if (st.engine) {
      setEngineKey(st.engine);
      setModel(engineOf(st.engine).models[0]);
    }
    if (st.panel) setPanel(st.panel);
    if (st.chat) {
      setChatStart(st.chat);
      setChatKey((k) => k + 1);
    }
  };

  const menu = params.has('shot') ? null : (
    <StatesMenu current={initial?.id} dark={dark} client={client} palette={palette} onJump={jump} onToggleDark={onToggleDark} onClient={setClient} onPalette={setPalette} />
  );

  if (screen === 'chat') {
    return (
      <FigureOutfitContext.Provider value={palette}>
        <OrchestratorChat key={chatKey} start={chatStart} client={client} name={agentName} meta={`${engine.name} · ${model}`} onExit={onFinish} />
        {menu}
      </FigureOutfitContext.Provider>
    );
  }

  const frame = (children: ReactNode) => (
    <FigureOutfitContext.Provider value={palette}>
      <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 flex flex-col bg-[var(--canvas)] text-body text-[var(--ink)]">
        <header className="flex items-center gap-2 border-b border-[var(--line)] bg-[var(--surface)] px-6 py-3">
          <Blocks className="h-5 w-5 text-[var(--accent)]" />
          <span className="mr-auto text-heading">Legos Studio</span>
          <button type="button" aria-label="Switch theme" onClick={onToggleDark} className={`flex h-control-md w-control-md items-center justify-center rounded-ds-sm text-[var(--muted)] hover:bg-[var(--surface-3)] hover:text-[var(--ink)] ${FOCUS}`}>
            {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </button>
        </header>
        <main className="setup-field relative isolate flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-4 py-8">
          <div key={screen} className="animate-msg-rise m-auto flex w-full max-w-sm flex-col items-center gap-4 text-center">{children}</div>
        </main>
      </div>
      {menu}
    </FigureOutfitContext.Provider>
  );

  if (screen === 'figures') {
    return frame(
      <>
        <h1 tabIndex={-1} className="text-display outline-none">Agent characters</h1>
        <p className="text-body text-[var(--ink-2)]">Each agent gets one; you change it in the agent's settings.</p>
        <div className="grid w-full grid-cols-2 gap-3">
          {FIGURE_OUTFITS.map((f) => (
            <button key={f.id} type="button" aria-pressed={palette === f.id} onClick={() => setPalette(f.id)}
              className={`flex flex-col items-center gap-3 rounded-ds-md border p-4 transition-colors ${FOCUS} ${palette === f.id ? 'border-[var(--accent)] ring-1 ring-[var(--accent)]' : 'border-[var(--line)] hover:bg-[var(--surface-3)]'}`}>
              <span className="flex items-end gap-4"><AgentFigure outfit={f.id} size="md" /><AgentFigure outfit={f.id} size="sm" /></span>
              <span className="text-heading text-[var(--ink)]">{f.label}</span>
            </button>
          ))}
        </div>
      </>,
    );
  }

  if (screen === 'preparing') {
    const Icon = engine.icon;
    return frame(
      <>
        <span className="flex h-40 w-40 items-end justify-center overflow-hidden rounded-full border border-[var(--line)] bg-[var(--accent-tint)]"><AgentFigure className="h-36 w-36" /></span>
        <h1 tabIndex={-1} className="text-display outline-none">{agentName}</h1>
        <p className="flex items-center gap-2 text-body-sm text-[var(--muted)]"><Icon className="h-4 w-4 text-[var(--accent)]" />{engine.name} · {model}</p>
        <ul aria-live="polite" className="w-full space-y-3 rounded-ds-md border border-[var(--line)] bg-[var(--surface)] p-4 text-left shadow-[var(--shadow-frame)]">
          {STEPS(agentName, engine.name).map((label, i) => (
            <li key={label} className={`flex items-center gap-3 text-body-sm ${i < step ? 'text-[var(--ink)]' : i === step ? 'font-medium text-[var(--accent)]' : 'text-[var(--muted)]'}`}>
              {i < step ? <CheckCircle2 className="h-4 w-4 text-[var(--ok)]" /> : i === step ? <Loader2 className="h-4 w-4 animate-spin" /> : <Circle className="h-4 w-4" />}
              {label}
            </li>
          ))}
        </ul>
        <p role="status" className="text-label text-[var(--muted)]">{STATUS(model)[step]}</p>
        <button type="button" className={BTN.ghost} onClick={() => { setLive(true); setScreen('setup'); }}>Back to setup</button>
      </>,
    );
  }

  const hero = FIGURE_OUTFITS[position];
  const side = (by: number) => (
    <button type="button" aria-label={by < 0 ? 'Previous character' : 'Next character'} onClick={() => turn(by)}
      className={`flex items-center gap-2 rounded-ds-md text-[var(--muted)] ${by > 0 ? 'flex-row-reverse' : ''} ${FOCUS}`}>
      {by < 0 ? <ArrowLeft className="h-4 w-4" /> : <ArrowRight className="h-4 w-4" />}
      <AgentFigure outfit={FIGURE_OUTFITS[(position + by + FIGURE_OUTFITS.length) % FIGURE_OUTFITS.length].id} still className="h-20 w-20 opacity-50 transition-opacity hover:opacity-100" />
    </button>
  );

  return frame(
    <>
      <h1 tabIndex={-1} className="text-display outline-none">Meet your first agent</h1>
      <p className="text-body text-[var(--ink-2)]">I'll organize your tasks, coordinate your apps and keep track of what's next.</p>
      <div className="mt-4 flex items-center justify-center gap-2" onKeyDown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); turn(e.key === 'ArrowLeft' ? -1 : 1); } }}>
        {side(-1)}
        <AgentFigure key={palette} className="h-44 w-44" />
        {side(1)}
      </div>
      <p aria-live="polite" className="text-label text-[var(--muted)]">{hero.label} · {position + 1} of {FIGURE_OUTFITS.length}</p>
      <div className="mt-2 grid w-full gap-4 text-left">
        <label className="block">
          <span className="mb-1 block text-label text-[var(--ink-2)]">Agent name</span>
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && name.trim() && ready) start(); }}
            maxLength={24}
            placeholder="Give your agent a name"
            className="h-control-lg w-full rounded-ds-sm border border-[var(--line-strong)] bg-[var(--surface)] px-3 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none focus:ring-4 focus:ring-[var(--accent-tint)]"
          />
        </label>
        <div className="grid grid-cols-2 gap-2">
          <label className="block">
            <span className="mb-1 block text-label text-[var(--ink-2)]">Harness</span>
            <select aria-label="Harness" className={SELECT} value={engineKey} onChange={(e) => choose(e.target.value as EngineKey)}>
              {ENGINES.map((e) => <option key={e.key} value={e.key}>{e.name}</option>)}
            </select>
          </label>
          <label className="block">
            <span className="mb-1 block text-label text-[var(--ink-2)]">Model</span>
            <select aria-label="Model" className={SELECT} disabled={!ready} value={model} onChange={(e) => setModel(e.target.value)}>
              {ready ? engine.models.map((m) => <option key={m}>{m}</option>) : <option>{panel.s === 'preparing' ? 'Loading…' : 'Set up first'}</option>}
            </select>
          </label>
        </div>
        <EnginePanel engine={engine} panel={panel} onAct={act} onRetry={() => choose(engine.key)} />
        <button type="button" className={`${BTN.accent} h-control-lg w-full`} disabled={!ready || !name.trim()} onClick={start}>
          Start with {agentName} <ArrowRight className="h-4 w-4" />
        </button>
      </div>
      <p className="text-label text-[var(--muted)]">Preview only · Installation and sign-in are simulated.</p>
    </>,
  );
}

function Row({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-start gap-3">
      <span className="mt-1 shrink-0">{icon}</span>
      <div className="min-w-0 flex-1 space-y-3">{children}</div>
    </div>
  );
}

function EnginePanel({ engine, panel, onAct, onRetry }: { engine: Engine; panel: Panel; onAct: (p: Panel) => void; onRetry: () => void }) {
  const spin = <Loader2 className="h-4 w-4 animate-spin text-[var(--accent)]" />;
  let body: ReactNode;
  if (panel.s === 'preparing') {
    body = (
      <Row icon={spin}>
        <p className="text-body text-[var(--ink)]">
          Preparing {engine.name}…{panel.slow ? <span className="text-[var(--ink-2)]"> this takes a minute the first time.</span> : null}
        </p>
      </Row>
    );
  } else if (panel.s === 'signed-in') {
    return (
      <div aria-label={`${engine.name} setup`} role="region" className="flex items-center justify-between gap-2 text-body-sm">
        <span className="flex items-center gap-2 font-medium text-[var(--ok)]"><Check className="h-4 w-4" /> Signed in · Ready</span>
        {engine.login !== 'none' ? <button type="button" className={BTN.link} onClick={() => onAct({ s: 'switch' })}>Switch account</button> : null}
      </div>
    );
  } else if (panel.s === 'switch') {
    body = (
      <Row icon={<AlertTriangle className="h-4 w-4 text-[var(--warn)]" />}>
        <div>
          <p className="text-heading text-[var(--ink)]">Sign in with a different account?</p>
          <p className="text-body-sm text-[var(--ink-2)]">This also changes the account your terminal uses.</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <button type="button" className={BTN.quiet} onClick={() => onAct({ s: 'signin', step: 'start' })}>Sign in again</button>
          <button type="button" className={BTN.ghost} onClick={() => onAct({ s: 'signed-in' })}>Keep this account</button>
        </div>
      </Row>
    );
  } else if (panel.s === 'failed') {
    body = (
      <Row icon={<XCircle className="h-4 w-4 text-[var(--danger)]" />}>
        <p className="text-body text-[var(--ink)]">{CAUSE[panel.cause](engine.name)}</p>
        <button type="button" className={BTN.quiet} onClick={onRetry}>Try again</button>
      </Row>
    );
  } else {
    body = <SignIn engine={engine} step={panel.step} onAct={onAct} />;
  }
  return (
    <section aria-label={`${engine.name} setup`} aria-live="polite" className="rounded-ds-md border border-[var(--line)] bg-[var(--surface)] p-4">
      {body}
    </section>
  );
}

function SignIn({ engine, step, onAct }: { engine: Engine; step: 'start' | 'paste' | 'finishing' | 'waiting'; onAct: (p: Panel) => void }) {
  const [code, setCode] = useState('');
  const spin = <Loader2 className="h-4 w-4 animate-spin text-[var(--accent)]" />;
  const open = (next: 'paste' | 'waiting') => (
    <button type="button" className={BTN.accent} onClick={() => onAct({ s: 'signin', step: next })}>
      Open sign-in page <ExternalLink className="h-3.5 w-3.5" />
    </button>
  );
  if (step === 'finishing') return <Row icon={spin}><p className="text-body text-[var(--ink)]">Finishing…</p></Row>;

  if (engine.login === 'device') {
    return (
      <Row icon={<ExternalLink className="h-4 w-4 text-[var(--muted)]" />}>
        <p className="text-body text-[var(--ink)]">Enter this code on the sign-in page.</p>
        <p className="font-mono text-display tracking-widest text-[var(--ink)]" aria-label="Sign-in code W D J B - M J H T">WDJB-MJHT</p>
        {open('waiting')}
        <p className="flex items-center gap-2 text-body-sm text-[var(--muted)]"><Loader2 className="h-3.5 w-3.5 animate-spin" /> Waiting for you to finish in the browser…</p>
      </Row>
    );
  }
  if (engine.login === 'google') {
    return step === 'waiting' ? (
      <Row icon={spin}><p className="text-body text-[var(--ink)]">Waiting for the browser…</p></Row>
    ) : (
      <Row icon={<ExternalLink className="h-4 w-4 text-[var(--muted)]" />}>
        <p className="text-body text-[var(--ink)]">{engine.name} signs in with your Google account.</p>
        <button type="button" className={BTN.accent} onClick={() => onAct({ s: 'signin', step: 'waiting' })}>Sign in with Google</button>
      </Row>
    );
  }
  return (
    <Row icon={<ExternalLink className="h-4 w-4 text-[var(--muted)]" />}>
      <p className="text-body text-[var(--ink)]">Sign in to {engine.name} with your Claude account.</p>
      {step === 'start' ? (
        open('paste')
      ) : (
        <label className="block">
          <span className="mb-2 block text-label text-[var(--ink-2)]">Paste the code from the sign-in page</span>
          <input
            autoFocus
            value={code}
            onChange={(e) => setCode(e.target.value)}
            onPaste={() => window.setTimeout(() => onAct({ s: 'signin', step: 'finishing' }), 0)}
            onKeyDown={(e) => { if (e.key === 'Enter' && code.trim()) onAct({ s: 'signin', step: 'finishing' }); }}
            className={`h-control-md w-full rounded-ds-sm border border-[var(--line-strong)] bg-[var(--surface)] px-3 font-mono text-mono text-[var(--ink)] placeholder:text-[var(--muted)] focus:border-[var(--accent)] focus:outline-none focus:ring-4 focus:ring-[var(--accent-tint)]`}
            placeholder="Paste here"
          />
        </label>
      )}
    </Row>
  );
}

/** A menu opened from a button, in the composer-menu pattern: title, one-line note, check on the right. */
export function useMenu() {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    rootRef.current?.querySelector<HTMLElement>('[role^="menuitem"]')?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      const items = Array.from(rootRef.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? []);
      const i = items.indexOf(document.activeElement as HTMLElement);
      items[(i + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length]?.focus();
      e.preventDefault();
    };
    const onDown = (e: MouseEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onDown);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mousedown', onDown);
    };
  }, [open]);
  return { open, setOpen, rootRef };
}

export const MENU = 'absolute z-40 rounded-ds-md border border-[var(--line-strong)] bg-[var(--surface)] p-2 shadow-[var(--shadow-pop)]';
export const MENU_ITEM = `flex w-full items-center gap-3 rounded-ds-sm px-3 py-2 text-left text-body-sm text-[var(--ink)] transition-colors hover:bg-[var(--surface-3)] focus:bg-[var(--surface-3)] focus:outline-none`;


function StatesMenu({ current, dark, client, palette, onJump, onToggleDark, onClient, onPalette }: { current?: string; dark: boolean; client: Client; palette: FigureOutfit; onJump: (id: string) => void; onToggleDark: () => void; onClient: (c: Client) => void; onPalette: (p: FigureOutfit) => void }) {
  const { open, setOpen, rootRef } = useMenu();
  const [picked, setPicked] = useState(current);
  const groups = Array.from(new Set(STATES.map((s) => s.group)));
  const head = 'px-3 pb-1 pt-2 text-overline uppercase text-[var(--muted)]';
  return (
    <div ref={rootRef} className="fixed bottom-4 right-4 z-[60]">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`${BTN.quiet} shadow-[var(--shadow-pop)]`}
      >
        <FlaskConical className="h-3.5 w-3.5" /> Prototype states
      </button>
      {open ? (
        <div role="menu" aria-label="Prototype states" className={`${MENU} bottom-full right-0 mb-2 max-h-[80vh] w-72 overflow-y-auto`}>
          {groups.map((g) => (
            <div key={g}>
              <div className={head}>{g}</div>
              {STATES.filter((s) => s.group === g).map((s) => (
                <button key={s.id} type="button" role="menuitemradio" aria-checked={picked === s.id} onClick={() => { setPicked(s.id); onJump(s.id); setOpen(false); }} className={MENU_ITEM}>
                  <span className="flex-1">{s.label}</span>
                  {picked === s.id ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" /> : null}
                </button>
              ))}
            </div>
          ))}
          <div className="my-2 h-px bg-[var(--line)]" />
          <div className={head}>Character</div>
          {FIGURE_OUTFITS.map((f) => (
            <button key={f.id} type="button" role="menuitemradio" aria-checked={palette === f.id} onClick={() => onPalette(f.id)} className={MENU_ITEM}>
              <span className="flex-1">{f.label}</span>
              {palette === f.id ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" /> : null}
            </button>
          ))}
          <div className="my-2 h-px bg-[var(--line)]" />
          <div className={head}>Client</div>
          {(['app', 'web'] as Client[]).map((c) => (
            <button key={c} type="button" role="menuitemradio" aria-checked={client === c} onClick={() => onClient(c)} className={MENU_ITEM}>
              <span className="flex-1">{c === 'app' ? 'Desktop app (folder picker)' : 'Web (path field)'}</span>
              {client === c ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" /> : null}
            </button>
          ))}
          <div className="my-2 h-px bg-[var(--line)]" />
          <button type="button" role="menuitem" onClick={onToggleDark} className={MENU_ITEM}>
            {dark ? 'Light theme' : 'Dark theme'}
          </button>
        </div>
      ) : null}
    </div>
  );
}
