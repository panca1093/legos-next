import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { AlertTriangle, ArrowLeft, ArrowRight, Asterisk, Check, CheckCircle2, Circle, CodeXml, ExternalLink, KeyRound, Loader2, Orbit, Pi, Github, MoonStar, Sparkles, SquareTerminal, Server, XCircle } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { AgentCharacter, Button, Field } from 'virtual:legos-design-system';
import { ApiError, Client, errorText, isMacDesktop, type Page, type Pairing, type Schema } from '../lib/client';
import { isStarterEngine } from '../lib/conversations';
import { SetupFrame } from './SetupFrame';
import { StreamClient } from '../lib/stream';
import { characters, type CharacterId } from './AgentIcon';

type Props = {
  pairing: Pairing;
  dark: boolean;
  onToggleDark: () => void;
  onFinish: (pairing: Pairing, agentId?: string) => void | Promise<void>;
};

type Login = { state: string; kind?: Schema['EngineLoginKind']; url?: string | null; code?: string | null };
type AuthMethod = Schema['EngineLogin']['auth_method'];
type Panel =
  | { s: 'preparing'; slow: boolean }
  | { s: 'checking'; account?: string; authMethod?: AuthMethod }
  | { s: 'needs_login'; apiKeySupported?: boolean }
  | { s: 'api_key'; submitting: boolean; error?: string; returnTo?: Extract<Panel, { s: 'signed_in' }> }
  | { s: 'login'; login: Login; submitted: boolean }
  | { s: 'signed_in'; account?: string; authMethod?: AuthMethod; apiKeySupported?: boolean; verified?: boolean }
  | { s: 'switch'; account?: string; authMethod?: AuthMethod; apiKeySupported?: boolean }
  | { s: 'failed'; message: string };

const ENGINE_META: Record<string, { icon: LucideIcon; account: string }> = {
  claude: { icon: Asterisk, account: 'Claude subscription' },
  codex: { icon: CodeXml, account: 'ChatGPT subscription' },
  antigravity: { icon: Orbit, account: 'Google account' },
  gemini: { icon: Sparkles, account: 'Google account' },
  kimi: { icon: MoonStar, account: 'Kimi account' },
  copilot: { icon: Github, account: 'GitHub account' },
  opencode: { icon: SquareTerminal, account: 'ChatGPT subscription' },
  pi: { icon: Pi, account: 'Your API keys' },
};

const PREPARE_FAILURE: Record<string, (engine: string) => string> = {
  offline: () => "You're offline. Connect to the internet, then try again.",
  disk_full: () => 'Your disk is full. Free some space, then try again.',
  node_missing: (engine) => `Legos needs Node.js to set up ${engine}. Install it from nodejs.org, then try again.`,
  node_too_old: (engine) => `Legos needs a newer Node.js to set up ${engine}. Update it from nodejs.org, then try again.`,
};
const PI_SETUP = 'Set up a provider in Pi, then try again.';
const LOGIN_FAILURE: Record<string, string> = {
  code_rejected: 'The sign-in page did not accept that code.',
  timeout: 'The sign-in code expired.',
  cancelled: 'Sign-in was cancelled.',
};

const linkClass = 'rounded-ds-xs text-[length:var(--type-body-sm-size)] font-medium text-[var(--accent)] underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]';

function Row({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return <div className="flex items-start gap-3"><span className="mt-1 shrink-0">{icon}</span><div className="min-w-0 flex-1 space-y-3">{children}</div></div>;
}

type Slot = { panel: Panel; models?: Schema['ChatModels']; modelId: string };
const fresh: Slot = { panel: { s: 'needs_login' }, modelId: '' };

export type EngineSelection = { id: string; modelId: string; label: string };

export function EngineSetup({ api, onboarding = false, onReady }: {
  api: Client;
  onboarding?: boolean;
  onReady: (selection: EngineSelection | null) => void;
}) {
  const [engines, setEngines] = useState<Schema['Engine'][]>([]);
  const [engineId, setEngineId] = useState('');
  const [slots, setSlots] = useState<Record<string, Slot>>({});
  const [error, setError] = useState('');
  const [code, setCode] = useState('');
  const [apiKey, setApiKey] = useState('');
  const macDesktop = isMacDesktop();
  const engineRef = useRef('');
  const enginesRef = useRef<Schema['Engine'][]>([]);
  const slotsRef = useRef<Record<string, Slot>>({});
  const loadingModels = useRef(new Map<string, symbol>());
  const firstConnect = useRef(true);
  engineRef.current = engineId;
  enginesRef.current = engines;
  const engine = engines.find((e) => e.id === engineId);
  const { panel, models, modelId } = slots[engineId] ?? fresh;
  useEffect(() => {
    onReady(engine && panel.s === 'signed_in' && models ? {
      id: engineId, modelId,
      label: `${engine.name} · ${models.items?.find((m) => m.id === modelId)?.name || 'Default'}`,
    } : null);
  }, [engine, engineId, panel.s, models, modelId, onReady]);

  function patch(id: string, change: Partial<Slot> | ((cur: Slot) => Partial<Slot>)) {
    const cur = slotsRef.current[id] ?? fresh;
    slotsRef.current = { ...slotsRef.current, [id]: { ...cur, ...(typeof change === 'function' ? change(cur) : change) } };
    setSlots(slotsRef.current);
  }

  async function signedIn(id: string, account?: string, verified = true, authMethod?: AuthMethod, apiKeySupported?: boolean) {
    const previous = slotsRef.current[id]?.panel;
    const prevMethod = previous && (previous.s === 'signed_in' || previous.s === 'checking') ? previous.authMethod : undefined;
    const prevAccount = previous && (previous.s === 'signed_in' || previous.s === 'checking') ? previous.account : undefined;
    if ((previous?.s === 'signed_in' || previous?.s === 'checking') && (prevAccount !== account || prevMethod !== authMethod)) {
      loadingModels.current.delete(id);
      patch(id, { models: undefined, modelId: '' });
    }
    patch(id, { panel: { s: 'signed_in', account, authMethod, apiKeySupported, verified } });
    if (slotsRef.current[id]?.models || loadingModels.current.has(id)) return;
    const request = Symbol();
    loadingModels.current.set(id, request);
    try {
      const { data } = await api.request<{ models?: Schema['ChatModels'] }>(`/engines/${id}/test`, 'POST', {});
      if (loadingModels.current.get(id) !== request) return;
      patch(id, { models: data.models ?? { items: [] }, modelId: data.models?.current_model_id || '' });
    } catch (err) {
      if (loadingModels.current.get(id) !== request) return;
      patch(id, { panel: { s: 'failed', message: id === 'eng_pi' && err instanceof ApiError && err.problem.code === 'auth_required' ? PI_SETUP : `Engine test failed. ${errorText(err)}` }, models: undefined, modelId: '' });
    } finally {
      if (loadingModels.current.get(id) === request) loadingModels.current.delete(id);
    }
  }

  function needsLogin(id: string, apiKeySupported?: boolean) {
    loadingModels.current.delete(id);
    patch(id, { panel: id === 'eng_pi' ? { s: 'failed', message: PI_SETUP } : { s: 'needs_login', apiKeySupported }, models: undefined, modelId: '' });
  }

  function prepareFailed(id: string, cause?: string | null) {
    const label = enginesRef.current.find((e) => e.id === id)?.name || 'the engine';
    patch(id, { panel: { s: 'failed', message: (PREPARE_FAILURE[cause || ''] || (() => `Could not set up ${label}. Try again.`))(label) } });
  }

  // Events can be missed (reload, reconnect, url/code are never replayed), so the daemon's own view wins.
  async function resync(id: string, adopt = false) {
    const before = slotsRef.current[id]?.panel;
    const [eng, login] = await Promise.all([
      api.request<Schema['Engine']>(`/engines/${id}`).then((r) => r.data).catch(() => undefined),
      api.request<Schema['EngineLogin']>(`/engines/${id}/login${adopt ? '?active_only=true' : ''}`).then((r) => r.data).catch(() => undefined),
    ]);
    const current = slotsRef.current[id]?.panel;
    if (current !== before && !(current?.s === 'preparing' && before?.s === 'preparing')) return false;
    const active = login?.state === 'in_progress' ? login.active : undefined;
    if (!slotsRef.current[id] && !(adopt && active)) return false;
    if (active) {
      loadingModels.current.delete(id);
      if (!engineRef.current) { engineRef.current = id; setEngineId(id); }
      patch(id, (cur) => ({ models: undefined, modelId: '', panel: { s: 'login', login: { ...active }, submitted: active.state === 'finishing' || (cur.panel.s === 'login' && cur.panel.submitted) } }));
      return true;
    }
    const prepare = eng?.prepare;
    const keySupported = Boolean(macDesktop && login?.api_key_supported);
    if (prepare?.state === 'preparing') patch(id, (cur) => ({ panel: cur.panel.s === 'preparing' ? cur.panel : { s: 'preparing', slow: false } }));
    else if (prepare?.state === 'failed') prepareFailed(id, prepare.cause);
    else if (login?.state === 'signed_in') {
      if (before?.s !== 'switch' && before?.s !== 'api_key') await signedIn(id, login.account, true, login.auth_method, keySupported);
    } else if (before?.s === 'login' && before.login.state === 'starting') return false;
    else if (login?.state === 'signed_out' || prepare?.state === 'needs_login') needsLogin(id, keySupported);
    else if (prepare?.state === 'ready' && login?.state === 'unknown' && eng && !isStarterEngine(eng)) await signedIn(id, undefined, false);
    else if (!login || login.state === 'unknown') patch(id, { panel: { s: 'failed', message: 'Could not check sign-in. Try again.' } });
    return true;
  }

  function onEvent(frame: { type: string; data: unknown }) {
    const data = frame.data as { engine_id?: string; state?: string; cause?: string; auth_method?: AuthMethod } & Login & { account?: string };
    const id = data?.engine_id;
    if (!id || !slotsRef.current[id]) return;
    if (frame.type === 'engine.prepare') {
      if (data.state === 'ready' || data.state === 'needs_login') void resync(id);
      else if (data.state === 'failed') prepareFailed(id, data.cause);
    } else if (frame.type === 'engine.login') {
      if (data.state === 'signed_in') {
        void api.request<Schema['EngineLogin']>(`/engines/${id}/login?active_only=true`)
          .then((r) => Boolean(macDesktop && r.data.api_key_supported), () => false)
          .then((keySupported) => signedIn(id, data.account, true, data.auth_method, keySupported));
      }
      else if (data.state === 'starting') patch(id, { panel: { s: 'login', login: data, submitted: false } });
      else if (data.state === 'failed' || data.state === 'cancelled') patch(id, { panel: { s: 'failed', message: LOGIN_FAILURE[data.cause || data.state] || 'Sign-in did not finish.' } });
      else patch(id, (cur) => ({ panel: { s: 'login', login: { ...(cur.panel.s === 'login' ? cur.panel.login : {}), ...data }, submitted: data.state === 'finishing' || (cur.panel.s === 'login' && cur.panel.submitted) } }));
    }
  }

  useEffect(() => {
    let stream: StreamClient | undefined;
    let alive = true;
    api.request<Page<Schema['Engine']>>('/engines').then(({ data, seq }) => {
      if (!alive) return;
      const list = (data.items || []).filter((e) => e.status !== 'unsupported' && (!onboarding || isStarterEngine(e)));
      enginesRef.current = list;
      setEngines(list);
      if (onboarding && list.length) void select((list.find((e) => e.prepare?.state === 'ready') ?? list[0]).id!);
      const onState = (state: string) => {
        if (state !== 'connected' || !alive) return;
        const first = firstConnect.current;
        firstConnect.current = false;
        const ids = first ? list.map((e) => e.id!) : Object.keys(slotsRef.current);
        ids.forEach((id) => void resync(id, first));
      };
      stream = new StreamClient(api, ['node'], seq, onEvent, onState, async () => (await api.request<Page<Schema['Engine']>>('/engines')).seq);
      void stream.connect();
    }).catch((err) => { if (alive) setError(errorText(err)); });
    return () => { alive = false; setApiKey(''); stream?.close(); leaveLogins(); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, onboarding]);

  useEffect(() => {
    if (panel.s !== 'preparing' || panel.slow) return;
    const timer = window.setTimeout(() => patch(engineId, { panel: { s: 'preparing', slow: true } }), 5000);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [panel, engineId]);

  async function prepare(id: string) {
    patch(id, { panel: { s: 'preparing', slow: false }, models: undefined, modelId: '' });
    try {
      await api.request(`/engines/${id}/prepare`, 'POST');
    } catch (err) {
      patch(id, { panel: { s: 'failed', message: errorText(err) } });
    }
  }

  async function select(id: string) {
    engineRef.current = id;
    setEngineId(id);
    setError('');
    setCode('');
    setApiKey('');
    const cur = slotsRef.current[id];
    if (cur && cur.panel.s !== 'failed') {
      if (cur.panel.s === 'signed_in') patch(id, { panel: { s: 'checking', account: cur.panel.account, authMethod: cur.panel.authMethod } });
      await resync(id);
      return;
    }
    if (cur) {
      await prepare(id);
      return;
    }
    patch(id, { panel: { s: 'preparing', slow: false } });
    const login = await api.request<Schema['EngineLogin']>(`/engines/${id}/login?active_only=true`).then((r) => r.data).catch(() => undefined);
    if (login?.state === 'in_progress') await resync(id);
    else await prepare(id);
  }

  async function signIn(force = false, manual = false) {
    const id = engineId;
    setCode('');
    setApiKey('');
    loadingModels.current.delete(id);
    patch(id, { panel: { s: 'login', login: { state: 'starting' }, submitted: false }, ...(force ? { models: undefined, modelId: '' } : {}) });
    try {
      const useCode = manual || (engine && isStarterEngine(engine) && !['localhost', '127.0.0.1', '[::1]'].includes(new URL(api.origin).hostname));
      const res = await api.request<Schema['EngineLogin'] | { state: string; kind: Schema['EngineLoginKind'] }>(`/engines/${id}/login`, 'POST', useCode || force ? { force, manual: !!useCode } : undefined);
      if ('signed_in' in res.data && res.data.signed_in) void signedIn(id, res.data.account, true, res.data.auth_method, Boolean(macDesktop && res.data.api_key_supported));
      else if ('kind' in res.data) {
        const { kind } = res.data;
        patch(id, (cur) => (cur.panel.s === 'login' ? { panel: { ...cur.panel, login: { ...cur.panel.login, kind } } } : {}));
      }
    } catch (err) {
      patch(id, { panel: { s: 'failed', message: errorText(err) } });
    }
  }

  function openApiKey(returnTo?: Extract<Panel, { s: 'signed_in' }>) {
    setApiKey('');
    patch(engineId, { panel: { s: 'api_key', submitting: false, returnTo } });
  }

  function closeApiKey() {
    setApiKey('');
    const cur = slotsRef.current[engineId]?.panel;
    if (cur?.s === 'api_key' && cur.returnTo) {
      patch(engineId, { panel: cur.returnTo });
    } else {
      patch(engineId, { panel: { s: 'needs_login', apiKeySupported: true } });
    }
  }

  async function submitApiKey() {
    const id = engineId;
    const secret = apiKey.trim();
    if (!secret) return;
    setApiKey('');
    const cur = slotsRef.current[id]?.panel;
    const returnTo = cur?.s === 'api_key' ? cur.returnTo : undefined;
    patch(id, { panel: { s: 'api_key', submitting: true, returnTo } });
    try {
      const { data: res } = await api.request<Schema['EngineLogin']>(`/engines/${id}/login/api-key`, 'POST', { api_key: secret });
      loadingModels.current.delete(id);
      patch(id, { models: undefined, modelId: '' });
      await signedIn(id, res.account, true, res.auth_method || 'api_key', Boolean(macDesktop && res.api_key_supported));
    } catch (err) {
      patch(id, { panel: { s: 'api_key', submitting: false, error: errorText(err), returnTo } });
    }
  }

  async function removeApiKey() {
    const id = engineId;
    setApiKey('');
    loadingModels.current.delete(id);
    patch(id, { panel: { s: 'checking' }, models: undefined, modelId: '' });
    try {
      const { data: res } = await api.request<Schema['EngineLogin']>(`/engines/${id}/login/api-key`, 'DELETE');
      const keySupported = Boolean(macDesktop && res.api_key_supported);
      if (res.state === 'signed_in') {
        await signedIn(id, res.account, true, res.auth_method, keySupported);
      } else {
        needsLogin(id, keySupported);
      }
    } catch (err) {
      patch(id, { panel: { s: 'failed', message: errorText(err) } });
    }
  }

  function leaveLogins(only?: string) {
    for (const [id, slot] of Object.entries(slotsRef.current)) {
      if (slot.panel.s === 'login' && (!only || id === only)) void api.request(`/engines/${id}/login`, 'DELETE').catch(() => undefined);
    }
  }

  async function cancelSignIn() {
    await api.request(`/engines/${engineId}/login`, 'DELETE').catch(() => undefined);
    await resync(engineId);
  }

  async function submitCode(value: string) {
    if (!value.trim()) return;
    patch(engineId, (cur) => (cur.panel.s === 'login' ? { panel: { ...cur.panel, submitted: true } } : {}));
    try {
      await api.request(`/engines/${engineId}/login/code`, 'POST', { code: value.trim() });
    } catch (err) {
      patch(engineId, { panel: { s: 'failed', message: errorText(err) } });
    }
  }

  const spinner = <Loader2 className="h-4 w-4 animate-spin text-[var(--accent)]" />;
  const engineName = engine?.name || 'the engine';
  const signInLink = (label: string, url?: string | null) => (url
    ? <a data-ds-raw="external sign-in page link" href={url} target="_blank" rel="noreferrer" className={`${linkClass} inline-flex items-center gap-1`}>{label} <ExternalLink className="h-3.5 w-3.5" /></a>
    : <p className="flex items-center gap-2 text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]">{spinner} Getting the sign-in page…</p>);

  let body: ReactNode = null;
  if (panel.s === 'preparing') {
    body = <Row icon={spinner}><p className="text-body text-[var(--ink)]">Preparing {engineName}…{panel.slow && <span className="text-[var(--ink-secondary)]"> this takes a minute the first time.</span>}</p></Row>;
  } else if (panel.s === 'checking') {
    body = <Row icon={spinner}>Checking sign-in…</Row>;
  } else if (panel.s === 'needs_login') {
    body = <Row icon={<ExternalLink className="h-4 w-4 text-[var(--ink-muted)]" />}>
      <p className="text-body text-[var(--ink)]">Sign in to {engineName}{engine?.key === 'opencode' ? ' with ChatGPT' : ''} to continue.</p>
      <div className="flex flex-wrap gap-2">
        <Button variant="accent" onClick={() => void signIn()}>{panel.apiKeySupported ? 'Sign in with account' : 'Sign in'}</Button>
        {panel.apiKeySupported && <Button variant="quiet" onClick={() => openApiKey()}>Use API key</Button>}
      </div>
    </Row>;
  } else if (panel.s === 'api_key') {
    const keyLabel = engine?.key === 'claude' ? 'Anthropic API key'
      : engine?.key === 'opencode' ? 'OpenAI API key'
        : (engine?.key === 'antigravity' || engine?.key === 'gemini') ? 'Gemini API key'
          : 'API key';
    body = <Row icon={panel.submitting ? spinner : <KeyRound className="h-4 w-4 text-[var(--ink-muted)]" />}>
      <div className="space-y-1">
        <p className="text-heading text-[var(--ink)]">Connect {engineName} with an API key</p>
        <p className="text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]">API keys use pay-as-you-go billing from your provider and are stored in macOS Keychain for Studio agents using {engineName}.{engine?.key !== 'antigravity' && ` ${engineName} runs with the key in its environment, so commands it runs can read it.`}</p>
      </div>
      <label className="lx-field" htmlFor="f-api-key">
        <span className="lx-field-label">{keyLabel}</span>
        <span className="lx-input lx-input-mono">
          <input
            id="f-api-key"
            data-ds-raw="masked password input for API key"
            type="password"
            autoComplete="off"
            spellCheck={false}
            disabled={panel.submitting}
            value={apiKey}
            placeholder="Paste API key"
            aria-invalid={panel.error ? true : undefined}
            onChange={(e) => setApiKey(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && apiKey.trim() && !panel.submitting) void submitApiKey(); }}
          />
        </span>
      </label>
      {panel.error && <p role="alert" className="text-[length:var(--type-body-sm-size)] text-[var(--danger)]">{panel.error}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="accent" disabled={!apiKey.trim() || panel.submitting} trailing={panel.submitting ? 'spinner' : undefined} onClick={() => void submitApiKey()}>Connect</Button>
        <Button variant="ghost" disabled={panel.submitting} onClick={() => closeApiKey()}>Back</Button>
      </div>
      <button type="button" className={linkClass} disabled={panel.submitting} onClick={() => void signIn(Boolean(panel.returnTo))}>{panel.returnTo ? 'Sign in with account instead (removes the API key)' : 'Sign in with account instead'}</button>
    </Row>;
  } else if (panel.s === 'login') {
    const { login, submitted } = panel;
    body = <Row icon={submitted || login.state === 'finishing' ? spinner : <ExternalLink className="h-4 w-4 text-[var(--ink-muted)]" />}>
      {submitted || login.state === 'finishing' ? <p className="text-body text-[var(--ink)]">Finishing…</p>
        : login.kind === 'device_code' ? <>
          <p className="text-body text-[var(--ink)]">Enter this code on the sign-in page.</p>
          {login.code ? <p className="font-mono text-display tracking-widest text-[var(--ink)]" aria-label={`Sign-in code ${login.code.split('').join(' ')}`}>{login.code}</p> : null}
          {signInLink('Open sign-in page', login.url)}
          <p className="flex items-center gap-2 text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]">{spinner} Waiting for you to finish in the browser…</p>
        </>
          : login.kind === 'browser_code' ? <>
            <p className="text-body text-[var(--ink)]">Sign in to {engineName} with your account.</p>
            {signInLink('Open sign-in page', login.url)}
            <Field label="Paste the code from the sign-in page" mono value={code} placeholder="Paste here"
              onChange={(e) => { setCode(e.target.value); if (e.target.value.length > 20) void submitCode(e.target.value); }} />
            <Button variant="quiet" disabled={!code.trim()} onClick={() => void submitCode(code)}>Continue</Button>
          </>
            : <>
              <p className="text-body text-[var(--ink)]">{engineName} signs in with your {ENGINE_META[engine?.key || '']?.account.toLowerCase() || 'account'}.</p>
              {engine?.key !== 'claude' && login.url && signInLink('Open sign-in page', login.url)}
              <p className="flex items-center gap-2 text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]">{spinner} Waiting for the browser…</p>
              {login.kind === 'browser_only' && engine && isStarterEngine(engine) && (
                <button type="button" className={linkClass} onClick={() => void signIn(true, true)}>
                  {engine.key === 'codex' ? 'Use a device code instead' : 'Use a code instead'}
                </button>
              )}
            </>}
      <button type="button" className={linkClass} onClick={() => void cancelSignIn()}>Cancel</button>
    </Row>;
  } else if (panel.s === 'signed_in' && onboarding) {
    const who = panel.authMethod === 'api_key' ? 'Using your API key' : panel.verified === false ? '' : panel.account ? `Signed in as ${panel.account}` : 'Signed in';
    body = <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
      <span className="flex items-center gap-2 text-body-sm font-medium text-[var(--ok)]"><Check className="h-4 w-4" aria-hidden />{who ? `${who} · Ready` : 'Ready'}</span>
      {panel.verified !== false && <span className="flex flex-wrap gap-3">
        {panel.authMethod === 'api_key' ? <>
          {panel.apiKeySupported && <button type="button" className={linkClass} onClick={() => openApiKey(panel)}>Replace API key</button>}
          {panel.apiKeySupported && <button type="button" className={linkClass} onClick={() => void removeApiKey()}>Remove API key</button>}
          <button type="button" className={linkClass} onClick={() => void signIn(true)}>Sign in with account (removes the API key)</button>
        </> : <>
          <button type="button" className={linkClass} onClick={() => patch(engineId, { panel: { s: 'switch', account: panel.account, authMethod: panel.authMethod, apiKeySupported: panel.apiKeySupported } })}>Switch account</button>
          {panel.apiKeySupported && <button type="button" className={linkClass} onClick={() => openApiKey(panel)}>Use API key</button>}
        </>}
      </span>}
    </div>;
  } else if (panel.s === 'signed_in') {
    body = <>
      <Row icon={<CheckCircle2 className="h-4 w-4 text-[var(--ok)]" />}>
        <div>
          <p className="text-heading text-[var(--ink)]">{engineName} is {panel.verified === false ? 'ready' : 'signed in'}.</p>
          <p className="text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]">
            {panel.authMethod === 'api_key'
              ? 'Using your API key for Studio agents.'
              : panel.account ? `As ${panel.account}.` : 'Using your existing setup.'}
          </p>
        </div>
        {panel.verified !== false && (
          <div className="flex flex-wrap gap-3">
            {panel.authMethod === 'api_key' ? <>
              {panel.apiKeySupported && <button type="button" className={linkClass} onClick={() => openApiKey(panel)}>Replace API key</button>}
              {panel.apiKeySupported && <button type="button" className={linkClass} onClick={() => void removeApiKey()}>Remove API key</button>}
              <button type="button" className={linkClass} onClick={() => void signIn(true)}>Sign in with account (removes the API key)</button>
            </> : <>
              <button type="button" className={linkClass} onClick={() => patch(engineId, { panel: { s: 'switch', account: panel.account, authMethod: panel.authMethod, apiKeySupported: panel.apiKeySupported } })}>Use a different account</button>
              {panel.apiKeySupported && <button type="button" className={linkClass} onClick={() => openApiKey(panel)}>Use API key</button>}
            </>}
          </div>
        )}
      </Row>
    </>;
  } else if (panel.s === 'switch') {
    body = <Row icon={<AlertTriangle className="h-4 w-4 text-[var(--warn)]" />}>
      <div>
        <p className="text-heading text-[var(--ink)]">Sign in with a different account?</p>
        <p className="text-[length:var(--type-body-sm-size)] text-[var(--ink-secondary)]">This also changes the account your terminal uses.</p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant="quiet" onClick={() => void signIn(true)}>Sign in again</Button>
        <Button variant="ghost" onClick={() => patch(engineId, { panel: { s: 'signed_in', account: panel.account, authMethod: panel.authMethod, apiKeySupported: panel.apiKeySupported } })}>Keep this account</Button>
      </div>
    </Row>;
  } else {
    body = <Row icon={<XCircle className="h-4 w-4 text-[var(--danger)]" />}>
      <p className="text-body text-[var(--ink)]">{panel.message}</p>
      <Button variant="quiet" onClick={() => void select(engineId)}>Try again</Button>
    </Row>;
  }

  if (onboarding) {
    const choose = (id: string) => { leaveLogins(engineId); void select(id); };
    return (
      <div className="grid gap-4 text-left">
        <div className="grid grid-cols-2 gap-2">
          <label className="engine-picker-field">Harness
            <select aria-label="Harness" className="engine-picker-select" value={engineId} disabled={!engines.length} onChange={(e) => choose(e.target.value)}>
              {!engines.length && <option value="">Loading…</option>}
              {engines.map((e) => <option key={e.id} value={e.id}>{e.name}</option>)}
            </select>
          </label>
          <label className="engine-picker-field">Model
            <select aria-label="Model" className="engine-picker-select" disabled={panel.s !== 'signed_in' || !models?.items?.length} value={modelId} onChange={(e) => patch(engineId, { modelId: e.target.value })}>
              {panel.s !== 'signed_in' || !models ? <option value="">{panel.s === 'signed_in' || panel.s === 'preparing' || panel.s === 'checking' ? 'Loading…' : 'Set up first'}</option>
                : !models.items?.length ? <option value="">Default</option>
                  : models.items.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
            </select>
          </label>
        </div>
        {engine && <section aria-label={`${engine.name} setup`} aria-live="polite" className={panel.s === 'signed_in' ? '' : 'rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-4'}>{body}</section>}
        {error && <p role="alert" className="text-body text-[var(--danger)]">{error}</p>}
      </div>
    );
  }

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-heading">{engine ? `Set up ${engine.name}` : 'Choose an engine'}</h3>
        {engine && <button type="button" className={linkClass} onClick={() => { leaveLogins(engineId); engineRef.current = ''; setEngineId(''); setError(''); setApiKey(''); }}>Change engine</button>}
      </div>
      {engine ? (
        <section aria-label={`${engine.name} setup`} aria-live="polite" className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-hover)] p-4">{body}</section>
      ) : (
        <div role="group" aria-label="Engine choices" className="grid grid-cols-2 gap-2 sm:grid-cols-3">
          {engines.map((e) => {
            const Icon = ENGINE_META[e.key || '']?.icon || Server;
            return <button key={e.id} type="button" onClick={() => void select(e.id!)}
              className="flex aspect-square w-full min-w-0 flex-col items-center justify-center gap-2 rounded-ds-md border border-[var(--border-subtle)] p-1 text-center transition-colors hover:border-[var(--accent)] hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]">
              <Icon className="h-6 w-6 shrink-0 text-[var(--ink)]" />
              <span className="w-full">
                <span className="block break-words text-heading text-[var(--ink)]">{e.name}</span>
                <span className="mt-1 hidden text-label text-[var(--ink-muted)] sm:block">{ENGINE_META[e.key || '']?.account || 'Your sign-in'}</span>
              </span>
            </button>;
          })}
        </div>
      )}
      {error && <p role="alert" className="text-body text-[var(--danger)]">{error}</p>}
    </div>
  );
}

export function FirstAgent({ pairing, dark, onToggleDark, onFinish }: Props) {
  const api = useMemo(() => new Client(pairing.origin, pairing.token), [pairing.origin, pairing.token]);
  const [name, setName] = useState('Rhea');
  const [character, setCharacter] = useState<CharacterId>('planner');
  const [selection, setSelection] = useState<EngineSelection | null>(null);
  const [run, setRun] = useState<{ step: number; error?: string } | null>(null);
  const aborted = useRef(false);
  const position = Math.max(0, characters.findIndex((c) => c.id === character));
  const picked = characters[position];
  const displayName = name.trim() || 'Rhea';
  const ready = selection && name.trim();
  const engineName = selection?.label.split(' · ')[0] || 'your engine';
  const steps = [`Create ${displayName}'s profile`, `Start ${engineName}`, 'Check workspace access', 'Prepare first message'];
  const status = ['Setting up your orchestrator…', `Opening a session with ${selection?.label.split(' · ')[1] || 'the model'}…`, 'Checking which apps are connected…', 'Opening Home chat…'];
  const turn = (by: number) => setCharacter(characters[(position + by + characters.length) % characters.length].id);

  async function start() {
    if (!selection || !ready || run && !run.error) return;
    aborted.current = false;
    const at = (step: number) => { if (!aborted.current) setRun({ step }); };
    at(0);
    try {
      const { data: agent } = await api.request<Schema['Agent']>(`/engines/${selection.id}/agent`, 'POST', { name: name.trim(), character, model_id: selection.modelId || undefined });
      at(1);
      await api.request(`/agents/${agent.id}/chat/model`);
      at(2);
      await api.request(`/agents/${agent.id}/capabilities`).catch(() => undefined);
      at(3);
      await api.request('/home');
      if (aborted.current) return;
      await onFinish(pairing, agent.id);
    } catch (err) {
      if (!aborted.current) setRun((cur) => ({ step: cur?.step ?? 0, error: errorText(err) }));
    }
  }

  const side = (by: number) => {
    const next = characters[(position + by + characters.length) % characters.length];
    return <button type="button" aria-label={by < 0 ? 'Previous character' : 'Next character'} onClick={() => turn(by)}
      className={`flex items-center gap-2 rounded-ds-md text-[var(--ink-muted)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)] ${by > 0 ? 'flex-row-reverse' : ''}`}>
      {by < 0 ? <ArrowLeft className="h-4 w-4" aria-hidden /> : <ArrowRight className="h-4 w-4" aria-hidden />}
      <AgentCharacter src={next.src} still className="h-20 w-20 opacity-50 transition-opacity hover:opacity-100" />
    </button>;
  };

  return <SetupFrame dark={dark} onToggleDark={onToggleDark} pairing={pairing}>
    {run && <>
      <span className="flex h-40 w-40 items-end justify-center overflow-hidden rounded-full border border-[var(--line)] bg-[var(--accent-tint)]">
        <AgentCharacter key={character} src={picked.src} anim={picked.anim} className="h-36 w-36" alt={picked.label} />
      </span>
      <h1 className="break-words text-display">{displayName}</h1>
      <p className="text-body-sm text-[var(--ink-muted)]">{selection?.label}</p>
      <ul aria-label="Setup progress" className="w-full space-y-3 rounded-ds-md border border-[var(--line)] bg-[var(--surface)] p-4 text-left shadow-[var(--shadow-frame)]">
        {steps.map((label, i) => {
          const failed = run.error && i === run.step;
          return <li key={label} aria-current={i === run.step ? 'step' : undefined}
            className={`flex items-center gap-3 text-body-sm ${i < run.step ? 'text-[var(--ink)]' : i === run.step ? 'font-medium text-[var(--accent)]' : 'text-[var(--ink-muted)]'}`}>
            {i < run.step ? <CheckCircle2 className="h-4 w-4 text-[var(--ok)]" aria-hidden /> : failed ? <XCircle className="h-4 w-4 text-[var(--danger)]" aria-hidden /> : i === run.step ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Circle className="h-4 w-4" aria-hidden />}
            {label}
          </li>;
        })}
      </ul>
      {run.error ? <p role="alert" className="text-body text-[var(--danger)]">{run.error}</p> : <p role="status" className="text-label text-[var(--ink-muted)]">{status[run.step]}</p>}
      <div className="flex items-center gap-2">
        {run.error && <Button variant="accent" onClick={() => void start()}>Try again</Button>}
        <Button variant="ghost" onClick={() => { aborted.current = true; setRun(null); }}>Back to setup</Button>
      </div>
    </>}
    <div hidden={!!run} className="flex w-full flex-col items-center gap-4">
      <h1 className="text-display">Meet your first agent</h1>
      <p className="max-w-xs text-body text-[var(--ink-secondary)]">I'll organize your tasks, coordinate your apps and keep track of what's next.</p>
      <div role="group" aria-label="Character" className="mt-4 flex items-center justify-center gap-2" onKeyDown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); turn(e.key === 'ArrowLeft' ? -1 : 1); } }}>
        {side(-1)}
        <AgentCharacter key={character} src={picked.src} anim={picked.anim} className="h-44 w-44" alt={picked.label} />
        {side(1)}
      </div>
      <p aria-live="polite" className="text-label text-[var(--ink-muted)]">{picked.label} · {position + 1} of {characters.length}</p>
      <div className="mt-2 grid w-full gap-4 text-left">
        <Field label="Agent name" value={name} maxLength={40} placeholder="Give your agent a name" onChange={(e) => setName(e.target.value)} />
        <EngineSetup api={api} onboarding onReady={setSelection} />
        <Button size="lg" variant="accent" trailing="arrowRight" disabled={!ready} onClick={() => void start()}>Start with {displayName}</Button>
      </div>
      <p className="text-label text-[var(--ink-muted)]">Nothing runs until you send your first message.</p>
    </div>
  </SetupFrame>;
}
