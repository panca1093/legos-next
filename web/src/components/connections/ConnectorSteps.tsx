import vercel from '@lobehub/icons-static-svg/icons/vercel.svg';
import cloudflare from '@lobehub/icons-static-svg/icons/cloudflare-color.svg';
import figma from '@lobehub/icons-static-svg/icons/figma-color.svg';
import notion from '@lobehub/icons-static-svg/icons/notion.svg';
import github from '@lobehub/icons-static-svg/icons/github.svg';
import zapier from '@lobehub/icons-static-svg/icons/zapier-color.svg';
import google from '@lobehub/icons-static-svg/icons/google-color.svg';
import intercom from 'simple-icons/icons/intercom.svg';
import { siAirtable, siBitbucket, siConfluence, siDatadog, siHubspot, siJira, siNetlify, siNewrelic, siPosthog, siSentry, type SimpleIcon } from 'simple-icons';
import {
  Atlassian, ClickUp, Discord, GitLab, GranolaDark, GranolaLight, Grafana, Linear, Neon, Netlify, Playwright, PostgreSQL, PostHog, Slack,
  Stripe, Supabase, Todoist,
} from '@ridemountainpig/svgl-react';
import { useEffect, useEffectEvent, useRef, useState, type ComponentType, type CSSProperties } from 'react';
import { ExternalLink } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { ApiError, errorText, openAuthorization, patchMcpServer, type Client, type Schema } from '../../lib/client';

type Entry = Schema['ConnectorCatalogEntry'];
type Step = 'sign-in' | 'agents' | 'tools';
const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

const ICONS: Record<string, string> = {
  vercel, cloudflare, figma, notion, github, zapier, gmail: google, 'google calendar': google, intercom,
};

// Brands whose own mark is black; dark mode inverts them.
const MONO = new Set([vercel, notion, github, intercom]);

type Mark = ComponentType<{ className?: string }>;
const brand = (icon: SimpleIcon, hex = icon.hex): Mark => ({ className = '' }) =>
  <svg viewBox="0 0 24 24" className={`brand-mark ${className}`} style={{ '--brand': `#${hex}` } as CSSProperties}><path d={icon.path} /></svg>;

// Marks with a part too dark for the dark theme.
const themed = (Light: Mark, Dark: Mark): Mark => () => <><Light className="h-5 w-5 dark:hidden" /><Dark className="hidden h-5 w-5 dark:block" /></>;
const plain = (icon: SimpleIcon): Mark => ({ className }) => <svg viewBox="0 0 24 24" fill="currentColor" className={className}><path d={icon.path} /></svg>;

const MARKS: Record<string, Mark> = {
  slack: Slack, postgres: PostgreSQL, grafana: Grafana, playwright: Playwright, supabase: Supabase, neon: Neon, netlify: themed(Netlify, plain(siNetlify)), gitlab: GitLab,
  sentry: brand(siSentry), datadog: brand(siDatadog), posthog: themed(PostHog, plain(siPosthog)), granola: themed(GranolaLight, GranolaDark), discord: Discord, atlassian: Atlassian, clickup: ClickUp, todoist: Todoist, stripe: Stripe, linear: Linear,
  airtable: brand(siAirtable), hubspot: brand(siHubspot), newrelic: brand(siNewrelic), jira: brand(siJira), bitbucket: brand(siBitbucket),
  // The icon set has a navy that looks black here; the product shares the blue of Jira.
  confluence: brand(siConfluence, siJira.hex),
};

/** Provider icon in its own colours when an icon set has one, else the initial. */
export function AppTile({ name }: { name: string }) {
  const whole = name.toLowerCase();
  const key = [whole, ...whole.split(/[^a-z0-9]+/).reverse()].find((word) => ICONS[word] || MARKS[word]) ?? '';
  const icon = ICONS[key];
  const Mark = MARKS[key];
  return (
    <span aria-hidden className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-md bg-[var(--surface-hover)] text-body font-semibold text-[var(--ink-secondary)]">
      {Mark ? <Mark className="h-5 w-5" />
        : icon ? <img src={icon} alt="" className={`h-5 w-5 ${MONO.has(icon) ? 'dark:invert' : ''}`} /> : name[0]}
    </span>
  );
}

export function McpOAuthSignIn({ api, name, label, ensureServer, busy, setBusy, disabled, onStart, onSignedIn }: {
  api: Client;
  name: string;
  label: string;
  ensureServer: () => Promise<string>;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  disabled?: boolean;
  onStart: () => void;
  onSignedIn: (server: Schema['McpServer']) => void;
}) {
  const [pending, setPending] = useState<{ id: string; expires?: number }>();
  const [retry, setRetry] = useState(false);
  const [callback, setCallback] = useState('');
  const [error, setError] = useState('');
  const notifySignedIn = useEffectEvent(onSignedIn);

  useEffect(() => {
    if (!pending || busy) return;
    let timer: number;
    let active = true;
    const poll = async () => {
      if (pending.expires && Date.now() >= pending.expires) {
        setPending(undefined);
        setRetry(true);
        setCallback('');
        setError('Sign-in expired. Start sign-in again.');
        return;
      }
      try {
        const { data } = await api.request<Schema['McpServer']>(`/mcp-servers/${pending.id}`);
        if (!active) return;
        if (data.sign_in === 'signed_in') {
          setPending(undefined);
          setCallback('');
          setError('');
          notifySignedIn(data);
          return;
        }
        if (data.sign_in === 'needs_sign_in' || data.sign_in === 'sign_in_again') setRetry(true);
      } catch (reason) {
        if (active) setError(errorText(reason));
      }
      if (active) timer = window.setTimeout(() => void poll(), 2000);
    };
    timer = window.setTimeout(() => void poll(), 2000);
    return () => { active = false; window.clearTimeout(timer); };
  }, [api, pending, busy]);

  async function start() {
    setBusy(true);
    setError('');
    setCallback('');
    onStart();
    try {
      const id = await ensureServer();
      const { data } = await api.request<Schema['McpSignInStart']>(`/mcp-servers/${id}/sign-in`, 'POST');
      openAuthorization(data.authorization_url);
      setRetry(false);
      setPending({ id, expires: data.expires_at ? Date.parse(data.expires_at) : undefined });
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  async function finish() {
    if (!pending) return;
    const address = callback.trim();
    setCallback('');
    setBusy(true);
    setError('');
    try {
      const { data } = await api.request<Schema['McpServer']>(`/mcp-servers/${pending.id}/sign-in/finish`, 'POST', { callback_url: address });
      setPending(undefined);
      onSignedIn(data);
    } catch (reason) {
      setRetry(true);
      setError(errorText(reason));
    } finally {
      setBusy(false);
    }
  }

  return <div className="space-y-3">
    {pending && (
      <div role="status" className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-hover)] p-3 text-label text-[var(--ink-secondary)]">
        <p>Waiting for {name} in your browser… On a remote machine, paste the address you land on.</p>
        <div className="flex items-end gap-2">
          <label className="min-w-0 flex-1 space-y-1">
            <span className="text-label font-medium text-[var(--ink-secondary)]">Callback address</span>
            <input data-ds-raw="secret" type="password" autoComplete="off" value={callback} onChange={(event) => setCallback(event.currentTarget.value)}
              disabled={busy} className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-mono" />
          </label>
          <Button variant="quiet" size="sm" disabled={!callback.trim() || busy} onClick={() => void finish()}>Finish sign-in</Button>
        </div>
      </div>
    )}
    {error && <p role="alert" className="break-words text-label text-[var(--danger)]">{error}</p>}
    <Button variant="accent" disabled={busy || (Boolean(pending) && !retry) || disabled} onClick={() => void start()}>
      <ExternalLink className="h-4 w-4" aria-hidden /> {retry ? 'Sign in again' : label}
    </Button>
  </div>;
}

/** The one steps component for Settings and the agent drawer. `agent` is set from the drawer: that agent is preselected and the step reads "Allow this agent". */
export function ConnectorSteps({ api, entry, agents, agent, onBack, onChanged, onDone }: {
  api: Client;
  entry: Entry;
  agents: Schema['Agent'][];
  agent?: Schema['Agent'];
  onBack: () => void;
  onChanged: () => void;
  onDone: () => void;
}) {
  const [serverId, setServerId] = useState(entry.server_id ?? undefined);
  const needsSignIn = entry.sign_in !== 'none' && entry.state !== 'connected';
  const [step, setStep] = useState<Step>(needsSignIn ? 'sign-in' : 'agents');
  const [waitingForComposio, setWaitingForComposio] = useState(false);
  const [variable, setVariable] = useState(entry.url_variable?.default ?? '');
  const [key, setKey] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [server, setServer] = useState<Schema['McpServer']>();
  const [serverRetry, setServerRetry] = useState(0);
  const [picked, setPicked] = useState<string[]>(agent?.id ? [agent.id] : []);
  const [tools, setTools] = useState<string[]>();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, [step]);

  useEffect(() => {
    if (!serverId) return;
    let stale = false;
    api.request<Schema['McpServer']>(`/mcp-servers/${serverId}`).then(({ data }) => {
      if (!stale) setServer(data);
    }).catch((reason) => { if (!stale) setError(errorText(reason)); });
    return () => { stale = true; };
  }, [api, serverId, serverRetry]);

  async function ensureServer() {
    if (serverId) return serverId;
    const payload: Schema['McpServerInput'] = entry.route === 'custom'
      ? { name: entry.name, transport: 'http', endpoint: entry.url, scope: { harnesses: [], agents: {} } }
      : { catalog_id: entry.id, url_variable: entry.url_variable ? variable.trim() : undefined };
    const { data } = await api.request<Schema['McpServer']>('/mcp-servers', 'POST', payload);
    if (!data.id) throw new Error('Studio did not return a connection ID.');
    setServerId(data.id);
    setServer(data);
    onChanged();
    return data.id;
  }

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError('');
    try { await action(); } catch (reason) { setError(errorText(reason)); } finally { setBusy(false); }
  }

  const connectComposio = () => run(async () => {
    const { data } = await api.request<{ url: string }>(`/composio/apps/${encodeURIComponent(entry.id.replace(/^composio:/, ''))}/connect`, 'POST');
    openAuthorization(data.url);
    setWaitingForComposio(true);
  });

  const saveKey = () => run(async () => {
    const id = await ensureServer();
    const { data } = await patchMcpServer(api, id, { authorization: key.trim() });
    setServer(data);
    onChanged();
    setKey('');
    setStep('agents');
  });

  const finish = () => run(async () => {
    const id = await ensureServer();
    const { data, etag } = await api.request<Schema['McpServer']>(`/mcp-servers/${id}`);
    const scope = data.scope ?? { harnesses: 'all', agents: {} };
    const overrides = { ...scope.agents };
    const policy = { ...data.tools_allowed };
    const patch: Schema['McpServerInput'] = {};
    for (const agentId of picked) {
      if (overrides[agentId] !== 'include') {
        overrides[agentId] = 'include';
        patch.scope = { ...scope, agents: overrides };
      }
      if (tools !== undefined) {
        policy[agentId] = tools.length === data.tools?.length && data.tools.every((tool) => tools.includes(tool)) ? 'all' : tools;
        patch.tools_allowed = policy;
      }
    }
    if (Object.keys(patch).length) {
      try {
        await api.request(`/mcp-servers/${id}`, 'PATCH', patch, etag ? { 'If-Match': etag } : undefined);
      } catch (reason) {
        if (reason instanceof ApiError && [409, 412].includes(reason.status)) {
          setServerRetry((value) => value + 1);
          throw new Error('This connection changed. Review the current access before retrying.');
        }
        throw reason;
      }
    }
    onChanged();
    onDone();
  });

  const listed = (agent ? [agent] : agents).filter((item) => item.id && !item.archived);
  const accessPreview = agent?.id
    ? alreadyGranted(agent.id) ? `${agent.name} already has access`
      : picked.includes(agent.id) ? `${agent.name} is selected. Confirm the grant after setup.` : 'No new agent grant selected.'
    : entry.server_id ? 'Existing grants stay in place.' : 'No agents are granted access by default';
  function alreadyGranted(id: string) {
    return server ? server.scope?.agents[id] === 'include' : agent?.id === id && entry.allowed;
  }
  const currentTools = agent?.id ? server?.tools_allowed?.[agent.id] : undefined;
  const toolChoices = tools ?? (Array.isArray(currentTools) ? currentTools : server?.tools ?? []);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-3">
        <AppTile name={entry.name} />
        <div>
          <h3 ref={heading} tabIndex={-1} className="text-heading font-semibold text-[var(--ink)]">{entry.name}</h3>
          <p className="break-words text-body-sm text-[var(--ink-muted)]">{entry.line}</p>
        </div>
      </div>

      <div className="rounded-ds-md border border-[var(--border-subtle)] p-3 text-body-sm text-[var(--ink-secondary)]">
        <p className="font-medium">{entry.server_id ? 'Studio access' : 'Initial access'}</p>
        <p>{accessPreview}</p>
        {entry.route === 'custom' ? <p className="break-all text-mono-sm">{entry.url}</p> : null}
        {entry.route === 'composio' ? <p>Grants apply to the shared Composio connection. Studio cannot verify sign-in for each app.</p> : null}
      </div>

      {step === 'sign-in' ? (
        <div className="space-y-3">
          {entry.url_variable && !serverId ? (
            <Field label={entry.url_variable.label} value={variable} placeholder={entry.url_variable.placeholder} mono
              onChange={(event) => setVariable(event.currentTarget.value)} />
          ) : null}
          {entry.sign_in === 'oauth' ? (
            <>
              <p className="text-body text-[var(--ink)]">Sign in to {entry.name} once for Studio. Your browser opens {entry.name}'s page and returns here. Agents never see the token.</p>
              {entry.route === 'composio' ? <>
                {waitingForComposio && (
                  <div role="status" className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-hover)] p-3 text-label text-[var(--ink-secondary)]">
                    <p>Waiting for {entry.name} in your browser… Return after completing sign-in.</p>
                    <Button variant="quiet" size="sm" onClick={() => { setWaitingForComposio(false); setStep('agents'); onChanged(); }}>I have signed in</Button>
                  </div>
                )}
                <Button variant="accent" disabled={busy || waitingForComposio} onClick={() => void connectComposio()}>
                  <ExternalLink className="h-4 w-4" aria-hidden /> {entry.state === 'sign_in_again' ? 'Sign in again' : `Sign in with ${entry.name}`}
                </Button>
              </> : (
                <McpOAuthSignIn api={api} name={entry.name} label={entry.state === 'sign_in_again' ? 'Sign in again' : `Sign in with ${entry.name}`}
                  ensureServer={ensureServer} busy={busy} setBusy={setBusy} disabled={Boolean(entry.url_variable && !serverId && !variable.trim())}
                  onStart={() => setError('')} onSignedIn={(current) => { setServer(current); setStep('agents'); onChanged(); }} />
              )}
            </>
          ) : (
            <>
              <label className="block space-y-1">
                <span className="text-label font-medium text-[var(--ink-secondary)]">{entry.name} API key</span>
                <input data-ds-raw="secret" type="password" value={key} onChange={(event) => setKey(event.target.value)} placeholder="Paste a key"
                  className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-body text-[var(--ink)]" />
              </label>
              <p className="text-label text-[var(--ink-muted)]">Stored sealed in Studio; never handed to an agent.</p>
              <Button variant="accent" disabled={!key.trim() || busy} onClick={() => void saveKey()}>Save key</Button>
            </>
          )}
        </div>
      ) : null}

      {step === 'agents' ? (
        <fieldset className="space-y-2">
          <legend className="pb-1 text-body text-[var(--ink)]">
            {agent ? <>Allow {agent.name} to use {entry.name}</> : <>Which agents can use {entry.name}? <span className="text-[var(--ink-muted)]">Optional</span></>}
          </legend>
          {listed.map((a) => (
            <label key={a.id} className="settings-toggle-row flex cursor-pointer items-center justify-between gap-3 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2">
              <span className="text-body text-[var(--ink)]">{a.name}</span>
              <input data-ds-raw="checkbox" type="checkbox" checked={alreadyGranted(a.id!) || picked.includes(a.id!)} disabled={alreadyGranted(a.id!) || busy} onChange={() => setPicked(toggle(picked, a.id!))} className="settings-checkbox shrink-0" />
            </label>
          ))}
        </fieldset>
      ) : null}

      {step === 'tools' ? (
        <fieldset className="space-y-2">
          <legend className="pb-1 text-body text-[var(--ink)]">Tools {agent?.name ?? 'agents'} may call</legend>
          {server?.tools?.length ? (
            <div className="flex flex-wrap gap-2">
              {server.tools.map((t) => (
                <button data-ds-raw="toggle chip" key={t} type="button" aria-pressed={toolChoices.includes(t)} onClick={() => setTools(toggle(toolChoices, t))}
                  className={`rounded-ds-md border px-2 py-1 text-mono-sm ${toolChoices.includes(t) ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)]'}`}>
                  {t}
                </button>
              ))}
            </div>
          ) : <p className="text-label text-[var(--ink-muted)]">Studio lists the tools after the first successful connection.</p>}
        </fieldset>
      ) : null}

      {error ? <p role="alert" className="text-label text-[var(--danger)]">{error}</p> : null}
      {step === 'agents' && serverId && !server ? error
        ? <Button variant="quiet" onClick={() => { setError(''); setServerRetry((value) => value + 1); }}>Retry loading access</Button>
        : <p role="status" className="text-label text-[var(--ink-muted)]">Loading access…</p>
        : null}

      <div className="flex items-center justify-between gap-2">
        <Button variant="ghost" disabled={busy} onClick={onBack}>Back to apps</Button>
        {step === 'agents' ? (
          <div className="flex gap-2">
            {picked.length && server?.tools?.length ? <Button variant="quiet" disabled={busy} onClick={() => setStep('tools')}>Choose tools</Button> : null}
            <Button variant="accent" icon="check" disabled={busy || (serverId && !server)} onClick={() => void finish()}>{agent ? picked.length && !alreadyGranted(agent.id!) ? `Allow ${agent.name}` : 'Done' : picked.length ? 'Done' : 'Skip for now'}</Button>
          </div>
        ) : null}
        {step === 'tools' ? <Button variant="accent" onClick={() => setStep('agents')}>Done</Button> : null}
      </div>
    </div>
  );
}
