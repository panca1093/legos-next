import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Asterisk,
  Check,
  CheckCircle2,
  ChevronDown,
  CodeXml,
  ExternalLink,
  FlaskConical,
  Github,
  Loader2,
  MoonStar,
  MousePointer2,
  Orbit,
  Pi,
  Sparkles,
  XCircle,
  Zap,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { AgentFigure, FIGURE_OUTFITS, FigureOutfitContext } from './AgentFigure';
import type { FigureOutfit } from './AgentFigure';
import { OnboardingFrame } from './Onboarding';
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
type EngineKey = 'claude' | 'codex' | 'antigravity' | 'pi' | 'gemini' | 'kimi' | 'copilot' | 'cursor' | 'grok';
interface Engine {
  key: EngineKey;
  name: string;
  icon: LucideIcon;
  login: Login;
  /** What the user signs in with, shown under the name. */
  account?: string;
  coming?: boolean;
  /** Mock: how long preparing takes, and whether a login already exists. */
  prepMs: number;
  signedIn?: boolean;
  models: { id: string; note: string }[];
}

const ENGINES: Engine[] = [
  { key: 'claude', name: 'Claude Code', icon: Asterisk, login: 'paste', account: 'Claude subscription', prepMs: 2000, models: [{ id: 'Opus', note: 'Most capable, slower' }, { id: 'Sonnet', note: 'Fast and capable' }, { id: 'Haiku', note: 'Fastest, for small tasks' }] },
  { key: 'codex', name: 'Codex', icon: CodeXml, login: 'device', account: 'ChatGPT subscription', prepMs: 1500, models: [{ id: 'gpt-5-codex', note: 'Tuned for code' }, { id: 'gpt-5', note: 'General reasoning' }, { id: 'gpt-5-codex-mini', note: 'Cheaper, faster' }] },
  { key: 'antigravity', name: 'Antigravity', icon: Orbit, login: 'google', account: 'Google account', prepMs: 6500, models: [{ id: 'Gemini 3 Pro', note: 'Most capable' }, { id: 'Gemini 3 Flash', note: 'Faster' }] },
  { key: 'pi', name: 'Pi', icon: Pi, login: 'none', account: 'Your API keys', prepMs: 1200, signedIn: true, models: [{ id: 'claude-sonnet', note: 'Through your Anthropic key' }, { id: 'gpt-5', note: 'Through your OpenAI key' }] },
  { key: 'gemini', name: 'Gemini CLI', icon: Sparkles, login: 'none', coming: true, prepMs: 0, models: [] },
  { key: 'kimi', name: 'Kimi Code', icon: MoonStar, login: 'none', coming: true, prepMs: 0, models: [] },
  { key: 'copilot', name: 'GitHub Copilot', icon: Github, login: 'none', coming: true, prepMs: 0, models: [] },
  { key: 'cursor', name: 'Cursor', icon: MousePointer2, login: 'none', coming: true, prepMs: 0, models: [] },
  { key: 'grok', name: 'Grok', icon: Zap, login: 'device', coming: true, prepMs: 0, models: [] },
];
const engineOf = (k: EngineKey) => ENGINES.find((e) => e.key === k)!;
// The subscriptions most people already have; every other harness sits behind "See all harnesses".
const FEATURED: EngineKey[] = ['claude', 'codex'];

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

type Screen = 'name' | 'agent' | 'ready' | 'chat' | 'figures';

/** Every state the prototype can show, reachable from the States menu and from ?onboarding=v0.3&state=<id>. */
const STATES: { id: string; group: string; label: string; engine?: EngineKey; panel?: Panel; screen: Screen; chat?: ChatState }[] = [
  { id: 'name', group: 'Create your first agent', label: 'Name your agent', screen: 'name' },
  { id: 'pick', group: 'Connect a model', label: 'Nothing chosen', screen: 'agent' },
  { id: 'pick-all', group: 'Connect a model', label: 'All harnesses open', engine: 'pi', panel: { s: 'signed-in' }, screen: 'agent' },
  { id: 'prep', group: 'Connect a model', label: 'Preparing', engine: 'claude', panel: { s: 'preparing', slow: false }, screen: 'agent' },
  { id: 'prep-slow', group: 'Connect a model', label: 'Preparing, after 5 s', engine: 'antigravity', panel: { s: 'preparing', slow: true }, screen: 'agent' },
  { id: 'claude-signin', group: 'Connect a model', label: 'Claude: open sign-in page', engine: 'claude', panel: { s: 'signin', step: 'start' }, screen: 'agent' },
  { id: 'claude-paste', group: 'Connect a model', label: 'Claude: paste the code', engine: 'claude', panel: { s: 'signin', step: 'paste' }, screen: 'agent' },
  { id: 'claude-finishing', group: 'Connect a model', label: 'Claude: finishing', engine: 'claude', panel: { s: 'signin', step: 'finishing' }, screen: 'agent' },
  { id: 'codex-code', group: 'Connect a model', label: 'Codex: device code', engine: 'codex', panel: { s: 'signin', step: 'start' }, screen: 'agent' },
  { id: 'agy-google', group: 'Connect a model', label: 'Antigravity: Google', engine: 'antigravity', panel: { s: 'signin', step: 'start' }, screen: 'agent' },
  { id: 'signed-in', group: 'Connect a model', label: 'Signed in', engine: 'claude', panel: { s: 'signed-in' }, screen: 'agent' },
  { id: 'switch', group: 'Connect a model', label: 'Use a different account', engine: 'claude', panel: { s: 'switch' }, screen: 'agent' },
  ...(['offline', 'cancelled', 'expired', 'node'] as Cause[]).map((cause) => ({
    id: `fail-${cause}`,
    group: 'Connect a model',
    label: `Failed: ${{ offline: 'offline', cancelled: 'cancelled', expired: 'code expired', node: 'Node.js missing', disk: 'disk full', rejected: 'code rejected' }[cause]}`,
    engine: (cause === 'node' ? 'codex' : 'claude') as EngineKey,
    panel: { s: 'failed', cause } as Panel,
    screen: 'agent' as Screen,
  })),
  { id: 'ready', group: 'Ready', label: 'Named agent is ready', engine: 'claude', panel: { s: 'signed-in' }, screen: 'ready' },
  { id: 'figures', group: 'Agent figure', label: 'Compare outfits', engine: 'claude', panel: { s: 'signed-in' }, screen: 'figures' },
  { id: 'chat', group: 'Opening chat', label: 'Introduction, asks your name', engine: 'claude', screen: 'chat', chat: 'greeting' },
  { id: 'chat-about', group: 'Opening chat', label: 'Three ways to begin', engine: 'claude', screen: 'chat', chat: 'about' },
  { id: 'chat-plan', group: 'Opening chat', label: 'Plan with me: a plan of goals', engine: 'claude', screen: 'chat', chat: 'plan' },
  { id: 'chat-task', group: 'Opening chat', label: 'Got a task in mind?', engine: 'claude', screen: 'chat', chat: 'task' },
  { id: 'chat-brainstorm', group: 'Opening chat', label: 'Brainstorm first', engine: 'claude', screen: 'chat', chat: 'brainstorm' },
  { id: 'chat-proposal', group: 'Opening chat', label: 'Proposal, no repo needed', engine: 'claude', screen: 'chat', chat: 'proposal' },
  { id: 'chat-revise', group: 'Opening chat', label: 'Proposal: revise', engine: 'claude', screen: 'chat', chat: 'revise' },
  { id: 'chat-repo', group: 'Opening chat', label: 'Proposal asks for its repo', engine: 'claude', screen: 'chat', chat: 'repo' },
  { id: 'chat-repo-picked', group: 'Opening chat', label: 'Repo folder chosen', engine: 'claude', screen: 'chat', chat: 'repo-picked' },
  { id: 'chat-agent', group: 'Opening chat', label: 'Accepted, suggests an agent', engine: 'claude', screen: 'chat', chat: 'agent' },
  { id: 'chat-approval', group: 'Opening chat', label: 'Working, asks to run a command', engine: 'claude', screen: 'chat', chat: 'approval' },
  { id: 'chat-done', group: 'Opening chat', label: 'Done, pull request ready', engine: 'claude', screen: 'chat', chat: 'done' },
  { id: 'chat-returning', group: 'Opening chat', label: 'Returning: your work', engine: 'claude', screen: 'chat', chat: 'returning' },
];

interface OnboardingV3Props {
  dark: boolean;
  onToggleDark: () => void;
  onFinish: (result?: OpeningResult) => void;
}

export function OnboardingV3({ dark, onToggleDark, onFinish }: OnboardingV3Props) {
  const params = new URLSearchParams(window.location.search);
  const initial = STATES.find((s) => s.id === params.get('state'));
  const [screen, setScreen] = useState<Screen>(initial?.screen ?? 'name');
  const [engineKey, setEngineKey] = useState<EngineKey | null>(initial?.engine ?? null);
  const [panel, setPanel] = useState<Panel>(initial?.panel ?? { s: 'signed-in' });
  const [model, setModel] = useState('Default');
  const [name, setName] = useState('Rhea');
  const agentName = name.trim() || 'Rhea';
  const [client, setClient] = useState<Client>(params.get('client') === 'web' ? 'web' : 'app');
  const [palette, setPalette] = useState<FigureOutfit>(FIGURE_OUTFITS.find((f) => f.id === params.get('fig'))?.id ?? 'planner');
  const [chatStart, setChatStart] = useState<ChatState>(initial?.chat ?? 'greeting');
  const [chatKey, setChatKey] = useState(0);
  // Deep-linked states hold still for screenshots; anything the user does starts the mock timers.
  const [live, setLive] = useState(!initial);
  const prepStart = useRef(Date.now());
  const headingRef = useRef<HTMLHeadingElement>(null);
  const engine = engineKey ? engineOf(engineKey) : null;
  const [allHarnesses, setAllHarnesses] = useState(!!engineKey && !FEATURED.includes(engineKey));

  useEffect(() => {
    headingRef.current?.focus();
  }, [screen]);

  useEffect(() => {
    if (!live || !engine) return;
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
  }, [live, engine, panel]);

  const prepare = (key: EngineKey) => {
    setLive(true);
    setEngineKey(key);
    setModel('Default');
    prepStart.current = Date.now();
    setPanel({ s: 'preparing', slow: false });
  };
  const act = (next: Panel) => {
    setLive(true);
    setPanel(next);
  };
  const jump = (id: string) => {
    const st = STATES.find((s) => s.id === id)!;
    setLive(false);
    setScreen(st.screen);
    setEngineKey(st.engine ?? null);
    setAllHarnesses(!!st.engine && !FEATURED.includes(st.engine));
    if (st.panel) setPanel(st.panel);
    setModel('Default');
    if (st.chat) {
      setChatStart(st.chat);
      setChatKey((k) => k + 1);
    }
  };

  const menu = params.has('shot') ? null : (
    <StatesMenu current={initial?.id} dark={dark} client={client} palette={palette} onJump={jump} onToggleDark={onToggleDark} onClient={setClient} onPalette={setPalette} />
  );

  if (screen === 'chat' && engine) {
    return (
      <FigureOutfitContext.Provider value={palette}>
        <OrchestratorChat key={chatKey} start={chatStart} client={client} name={agentName} meta={`${engine.name} · ${model}`} onExit={onFinish} />
        {menu}
      </FigureOutfitContext.Provider>
    );
  }

  const at = { name: 2, agent: 3, ready: 4 }[screen as 'name' | 'agent' | 'ready'] ?? 4;
  const steps = ['Welcome', 'Connect', 'First agent', 'Model', 'Ready'].map((label, i) => ({
    label,
    state: (i < at ? 'done' : i === at ? 'current' : 'todo') as 'done' | 'current' | 'todo',
    onClick: i >= 2 && i < at ? () => setScreen(i === 2 ? 'name' : 'agent') : undefined,
  }));
  const shown = allHarnesses ? ENGINES : ENGINES.filter((e) => FEATURED.includes(e.key));

  return (
    <FigureOutfitContext.Provider value={palette}>
      <OnboardingFrame steps={steps} note="Everything stays on your daemon. Sign-ins stay with each engine, so your terminal uses the same ones." onSkip={() => onFinish()}>
        <div key={screen} className="animate-msg-rise flex w-full max-w-2xl flex-col gap-5 px-8 pb-10 pt-16">
          {screen === 'name' ? (
            <>
              <AgentFigure size="lg" className="self-start" />
              <p className="text-overline uppercase text-[var(--accent)]">Step 2 of 3</p>
              <h1 ref={headingRef} tabIndex={-1} className="text-display outline-none">Create your first agent</h1>
              <p className="text-body text-[var(--ink-2)]">Your orchestrator: it plans the work with you and runs it. You can build more agents later.</p>
              <label className="block max-w-sm">
                <span className="mb-2 block text-label text-[var(--ink-2)]">Agent name</span>
                <input
                  autoFocus
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Enter' && name.trim()) setScreen('agent'); }}
                  maxLength={24}
                  placeholder="e.g. Chief of staff"
                  className="h-control-lg w-full rounded-ds-sm border border-[var(--line-strong)] bg-[var(--surface)] px-3 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none focus:ring-4 focus:ring-[var(--accent-tint)]"
                />
              </label>
              <div className="flex items-center pt-2">
                <span className="flex-1" />
                <button type="button" className={BTN.primary} disabled={!name.trim()} onClick={() => setScreen('agent')}>
                  Next <ArrowRight className="h-4 w-4" />
                </button>
              </div>
            </>
          ) : screen === 'agent' ? (
            <>
              <div className="flex items-center gap-3">
                <AgentFigure size="md" />
                <span className="text-heading text-[var(--ink)]">{agentName}</span>
              </div>
              <p className="text-overline uppercase text-[var(--accent)]">Step 3 of 3</p>
              <h1 ref={headingRef} tabIndex={-1} className="text-display outline-none">Connect a model</h1>
              <p className="text-body text-[var(--ink-2)]">{agentName} thinks through a harness you already use. Studio sets it up and signs you in.</p>
              <div role="group" aria-label="Harnesses" className={`grid gap-2 ${allHarnesses ? 'grid-cols-2 sm:grid-cols-3' : 'grid-cols-2'}`}>
                {shown.map((e) => (
                  <EngineTile key={e.key} engine={e} on={engineKey === e.key} onClick={() => prepare(e.key)} />
                ))}
              </div>
              {allHarnesses ? null : (
                <button type="button" className={`${BTN.link} self-start`} aria-expanded={false} onClick={() => setAllHarnesses(true)}>
                  See all harnesses ({ENGINES.length - FEATURED.length} more)
                </button>
              )}
              {engine ? (
                <EnginePanel
                  engine={engine}
                  panel={panel}
                  model={model}
                  onModel={setModel}
                  onAct={act}
                  onRetry={() => prepare(engine.key)}
                />
              ) : null}
              <div className="flex items-center gap-2 pt-2">
                <button type="button" className={BTN.ghost} onClick={() => setScreen('name')}>
                  <ArrowLeft className="h-4 w-4" /> Back
                </button>
                <span className="flex-1" />
                <button type="button" className={BTN.primary} disabled={panel.s !== 'signed-in' || !engine} onClick={() => setScreen('ready')}>
                  Connect <ArrowRight className="h-4 w-4" />
                </button>
              </div>
            </>
          ) : screen === 'figures' ? (
            <>
              <p className="text-overline uppercase text-[var(--accent)]">Prototype</p>
              <h1 ref={headingRef} tabIndex={-1} className="text-display outline-none">Agent characters</h1>
              <p className="text-body text-[var(--ink-2)]">Each agent gets one; you change it in the agent's settings.</p>
              <div className="grid grid-cols-2 gap-3">
                {FIGURE_OUTFITS.map((f) => (
                  <button
                    key={f.id}
                    type="button"
                    aria-pressed={palette === f.id}
                    onClick={() => setPalette(f.id)}
                    className={`flex flex-col items-center gap-3 rounded-ds-md border p-4 transition-colors ${FOCUS} ${
                      palette === f.id ? 'border-[var(--accent)] ring-1 ring-[var(--accent)]' : 'border-[var(--line)] hover:bg-[var(--surface-3)]'
                    }`}
                  >
                    <span className="flex items-end gap-4">
                      <AgentFigure outfit={f.id} size="md" />
                      <AgentFigure outfit={f.id} size="sm" />
                    </span>
                    <span className="text-heading text-[var(--ink)]">{f.label}</span>
                  </button>
                ))}
              </div>
            </>
          ) : (
            <>
              <AgentFigure size="lg" className="self-start" />
              <p className="text-overline uppercase text-[var(--accent)]">Ready</p>
              <h1 ref={headingRef} tabIndex={-1} className="text-display outline-none">{agentName} is ready.</h1>
              <p className="text-body text-[var(--ink-2)]">Your orchestrator. It plans the work with you and runs it.</p>
              <p className="font-mono text-mono-sm text-[var(--muted)]">{engine?.name} · {model}</p>
              <div className="flex items-center gap-2 pt-2">
                <button type="button" className={BTN.ghost} onClick={() => setScreen('agent')}>
                  <ArrowLeft className="h-4 w-4" /> Back
                </button>
                <button type="button" className={BTN.primary} onClick={() => { setChatStart('greeting'); setScreen('chat'); }}>
                  Start chatting <ArrowRight className="h-4 w-4" />
                </button>
              </div>
            </>
          )}
        </div>
      </OnboardingFrame>
      {menu}
    </FigureOutfitContext.Provider>
  );
}

function EngineTile({ engine, on, onClick }: { engine: Engine; on: boolean; onClick: () => void }) {
  const Icon = engine.icon;
  return (
    <button
      type="button"
      aria-pressed={on}
      disabled={engine.coming}
      onClick={onClick}
      className={`flex items-center gap-3 rounded-ds-md border p-3 text-left transition-colors disabled:cursor-default ${FOCUS} ${
        on ? 'border-[var(--accent)] ring-1 ring-[var(--accent)]' : 'border-[var(--line)] enabled:hover:bg-[var(--surface-3)]'
      }`}
    >
      <span className={`flex h-control-md w-control-md shrink-0 items-center justify-center rounded-ds-sm bg-[var(--surface-2)] ${engine.coming ? 'text-[var(--muted)]' : 'text-[var(--ink)]'}`}>
        <Icon className="h-4 w-4" />
      </span>
      <span className="min-w-0">
        <span className={`block truncate text-heading ${engine.coming ? 'text-[var(--muted)]' : 'text-[var(--ink)]'}`}>{engine.name}</span>
        <span className="block text-label text-[var(--muted)]">{engine.coming ? 'Coming' : engine.account}</span>
      </span>
    </button>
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

function EnginePanel({ engine, panel, model, onModel, onAct, onRetry }: { engine: Engine; panel: Panel; model: string; onModel: (m: string) => void; onAct: (p: Panel) => void; onRetry: () => void }) {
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
    body = (
      <>
        <Row icon={<CheckCircle2 className="h-4 w-4 text-[var(--ok)]" />}>
          <div>
            <p className="text-heading text-[var(--ink)]">{engine.name} is signed in.</p>
            <p className="text-body-sm text-[var(--muted)]">{engine.login === 'none' ? 'Using your existing setup.' : 'As you@example.com.'} Click Connect.</p>
          </div>
          {engine.login !== 'none' ? (
            <button type="button" className={BTN.link} onClick={() => onAct({ s: 'switch' })}>Use a different account</button>
          ) : null}
        </Row>
        <div className="mt-4 flex flex-wrap items-end gap-4 border-t border-[var(--line)] pt-4">
          <div>
            <div className="mb-2 text-label text-[var(--ink-2)]">Model</div>
            <ModelMenu engine={engine} value={model} onChange={onModel} />
          </div>
        </div>
      </>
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
    <section aria-label={`${engine.name} setup`} aria-live="polite" className="rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] p-4">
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

function ModelMenu({ engine, value, onChange }: { engine: Engine; value: string; onChange: (m: string) => void }) {
  const { open, setOpen, rootRef } = useMenu();
  const options = [{ id: 'Default', note: `What ${engine.name} picks for you` }, ...engine.models];
  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Model: ${value}`}
        onClick={() => setOpen((v) => !v)}
        className={`inline-flex h-control-md items-center gap-2 rounded-ds-sm border border-[var(--line-strong)] bg-[var(--surface)] px-3 text-body-sm text-[var(--ink)] hover:bg-[var(--surface-3)] ${FOCUS}`}
      >
        {value}
        <ChevronDown className="h-3.5 w-3.5 text-[var(--muted)]" />
      </button>
      {open ? (
        <div role="menu" aria-label="Model" className={`${MENU} left-0 top-full mt-1 w-72`}>
          {options.map((o) => (
            <button key={o.id} type="button" role="menuitemradio" aria-checked={value === o.id} onClick={() => { onChange(o.id); setOpen(false); }} className={MENU_ITEM}>
              <span className="min-w-0 flex-1">
                <span className="block font-medium">{o.id}</span>
                <span className="block text-label font-normal text-[var(--muted)]">{o.note}</span>
              </span>
              {value === o.id ? <Check className="h-3.5 w-3.5 text-[var(--accent)]" /> : null}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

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
