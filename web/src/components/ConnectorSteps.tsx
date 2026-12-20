import vercel from '@lobehub/icons-static-svg/icons/vercel.svg';
import cloudflare from '@lobehub/icons-static-svg/icons/cloudflare-color.svg';
import figma from '@lobehub/icons-static-svg/icons/figma-color.svg';
import notion from '@lobehub/icons-static-svg/icons/notion.svg';
import github from '@lobehub/icons-static-svg/icons/github.svg';
import zapier from '@lobehub/icons-static-svg/icons/zapier-color.svg';
import google from '@lobehub/icons-static-svg/icons/google-color.svg';
import supabase from 'simple-icons/icons/supabase.svg';
import neon from 'simple-icons/icons/neon.svg';
import netlify from 'simple-icons/icons/netlify.svg';
import gitlab from 'simple-icons/icons/gitlab.svg';
import sentry from 'simple-icons/icons/sentry.svg';
import datadog from 'simple-icons/icons/datadog.svg';
import posthog from 'simple-icons/icons/posthog.svg';
import discord from 'simple-icons/icons/discord.svg';
import atlassian from 'simple-icons/icons/atlassian.svg';
import clickup from 'simple-icons/icons/clickup.svg';
import airtable from 'simple-icons/icons/airtable.svg';
import todoist from 'simple-icons/icons/todoist.svg';
import stripe from 'simple-icons/icons/stripe.svg';
import intercom from 'simple-icons/icons/intercom.svg';
import hubspot from 'simple-icons/icons/hubspot.svg';
import linear from 'simple-icons/icons/linear.svg';
import { GranolaDark, GranolaLight, Slack } from '@ridemountainpig/svgl-react';
import { useEffect, useState } from 'react';
import { ExternalLink } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { errorText, openAuthorization, setAgentAccess, setAgentTools, type Client, type Schema } from '../lib/client';

type Entry = Schema['ConnectorCatalogEntry'];
type Step = 'sign-in' | 'agents' | 'tools';
const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

/** Provider icon when the icon set has one, else the initial. */
const ICONS: Record<string, string> = {
  vercel, cloudflare, figma, notion, github, zapier, gmail: google, 'google calendar': google,
  supabase, neon, netlify, gitlab, sentry, datadog, posthog, discord, atlassian, clickup, airtable, todoist, stripe, intercom, hubspot, linear,
};

// simple-icons and the lobehub mono marks are black; dark mode inverts them.
const MONO = new Set([vercel, notion, github, supabase, neon, netlify, gitlab, sentry, datadog, posthog, discord, atlassian, clickup, airtable, todoist, stripe, intercom, hubspot, linear]);

export function AppTile({ name }: { name: string }) {
  const icon = ICONS[name.toLowerCase()];
  return (
    <span aria-hidden className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-md bg-[var(--surface-hover)] text-body font-semibold text-[var(--ink-secondary)]">
      {name.toLowerCase() === 'slack' ? <Slack className="h-5 w-5" />
        : name.toLowerCase() === 'granola' ? <><GranolaLight className="h-5 w-5 dark:hidden" /><GranolaDark className="hidden h-5 w-5 dark:block" /></>
        : icon ? <img src={icon} alt="" className={`h-5 w-5 ${MONO.has(icon) ? 'dark:invert' : ''}`} /> : name[0]}
    </span>
  );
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
  const [waiting, setWaiting] = useState(false);
  const [variable, setVariable] = useState(entry.url_variable?.default ?? '');
  const [key, setKey] = useState('');
  const [pasted, setPasted] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [server, setServer] = useState<Schema['McpServer']>();
  const [picked, setPicked] = useState<string[]>(agent ? [agent.id!] : []);
  const [tools, setTools] = useState<string[]>();
  const signingIn = entry.route === 'composio' ? false : waiting && serverId;

  useEffect(() => {
    if (!serverId) return;
    api.request<Schema['McpServer']>(`/mcp-servers/${serverId}`).then(({ data }) => {
      setServer(data);
      setTools((current) => current ?? data.tools);
      if (!agent) setPicked(Object.entries(data.scope?.agents ?? {}).filter(([, v]) => v === 'include').map(([id]) => id));
    }).catch((reason) => setError(errorText(reason)));
  }, [api, serverId, agent, step]);

  useEffect(() => {
    if (!signingIn) return;
    const timer = window.setInterval(() => {
      api.request<Schema['McpServer']>(`/mcp-servers/${serverId}`).then(({ data }) => {
        if (data.sign_in === 'signed_in') { setWaiting(false); setStep('agents'); onChanged(); }
      }).catch(() => undefined);
    }, 2000);
    return () => window.clearInterval(timer);
  }, [api, signingIn, serverId, onChanged]);

  async function ensureServer(authorization?: string) {
    if (serverId) return serverId;
    const { data } = await api.request<Schema['McpServer']>('/mcp-servers', 'POST', {
      name: entry.name,
      transport: 'http',
      endpoint: entry.url ?? '',
      description: entry.line,
      catalog_id: entry.route === 'custom' ? undefined : entry.id,
      url_variable: entry.url_variable ? variable.trim() : undefined,
      allow_agent: agent?.id,
      ...(authorization ? { authorization } : {}),
    });
    setServerId(data.id);
    onChanged();
    return data.id!;
  }

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError('');
    try { await action(); } catch (reason) { setError(errorText(reason)); } finally { setBusy(false); }
  }

  const startSignIn = () => run(async () => {
    if (entry.route === 'composio') {
      const { data } = await api.request<{ url: string }>(`/composio/apps/${entry.id.replace(/^composio:/, '')}/connect`, 'POST');
      openAuthorization(data.url);
      setWaiting(true);
      return;
    }
    const id = await ensureServer();
    const { data } = await api.request<Schema['McpSignInStart']>(`/mcp-servers/${id}/sign-in`, 'POST');
    openAuthorization(data.authorization_url);
    setWaiting(true);
  });

  const finishPasted = () => run(async () => {
    await api.request(`/mcp-servers/${serverId}/sign-in/finish`, 'POST', { callback_url: pasted.trim() });
    setPasted('');
    setWaiting(false);
    setStep('agents');
    onChanged();
  });

  const saveKey = () => run(async () => {
    await ensureServer(key.trim());
    setKey('');
    setStep('agents');
  });

  const finish = () => run(async () => {
    const id = await ensureServer();
    let current = (await api.request<Schema['McpServer']>(`/mcp-servers/${id}`)).data;
    const now = Object.entries(current.scope?.agents ?? {}).filter(([, v]) => v === 'include').map(([a]) => a);
    for (const a of agents.map((x) => x.id!)) {
      if (picked.includes(a) !== now.includes(a)) current = (await setAgentAccess(api, current, a, picked.includes(a))).data;
    }
    if (tools && current.tools?.length && tools.length < current.tools.length) {
      for (const a of picked) current = (await setAgentTools(api, current, a, tools)).data;
    }
    onChanged();
    onDone();
  });

  const listed = agent ? [agent] : agents;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-3">
        <AppTile name={entry.name} />
        <div>
          <h3 className="text-heading font-semibold text-[var(--ink)]">{entry.name}</h3>
          <p className="text-label text-[var(--ink-muted)]">{entry.line}</p>
        </div>
      </div>

      {step === 'sign-in' ? (
        <div className="space-y-3">
          {entry.url_variable ? (
            <Field label={entry.url_variable.label} value={variable} placeholder={entry.url_variable.placeholder} mono
              onChange={(event) => setVariable(event.currentTarget.value)} />
          ) : null}
          {entry.sign_in === 'oauth' ? (
            <>
              <p className="text-body text-[var(--ink)]">Sign in to {entry.name} once for Studio. Your browser opens {entry.name}'s page and returns here. Agents never see the token.</p>
              {waiting ? (
                <div role="status" className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-hover)] p-3 text-label text-[var(--ink-secondary)]">
                  <p>Waiting for {entry.name} in your browser… On a remote machine, paste the address you land on.</p>
                  {entry.route === 'composio' ? (
                    <Button variant="quiet" size="sm" onClick={() => { setWaiting(false); setStep('agents'); onChanged(); }}>I have signed in</Button>
                  ) : (
                    <div className="flex items-end gap-2">
                      <div className="min-w-0 flex-1"><Field label="Callback address" value={pasted} mono placeholder="http://127.0.0.1:…/oauth/callback?code=…" onChange={(event) => setPasted(event.currentTarget.value)} /></div>
                      <Button variant="quiet" size="sm" disabled={!pasted.trim() || busy} onClick={() => void finishPasted()}>Finish sign-in</Button>
                    </div>
                  )}
                </div>
              ) : null}
              <Button variant="accent" disabled={busy || (!!entry.url_variable && !variable.trim())} onClick={() => void startSignIn()}>
                <ExternalLink className="h-4 w-4" aria-hidden /> {entry.state === 'sign_in_again' ? 'Sign in again' : `Sign in with ${entry.name}`}
              </Button>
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
            <label key={a.id} className="flex cursor-pointer items-center justify-between gap-3 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2">
              <span className="text-body text-[var(--ink)]">{a.name}</span>
              <input data-ds-raw="checkbox" type="checkbox" checked={picked.includes(a.id!)} onChange={() => setPicked(toggle(picked, a.id!))} className="h-4 w-4 accent-[var(--accent-bright)]" />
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
                <button data-ds-raw="toggle chip" key={t} type="button" aria-pressed={tools?.includes(t)} onClick={() => setTools(toggle(tools ?? [], t))}
                  className={`rounded-ds-md border px-2 py-1 text-mono-sm ${tools?.includes(t) ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)]'}`}>
                  {t}
                </button>
              ))}
            </div>
          ) : <p className="text-label text-[var(--ink-muted)]">Studio lists the tools after the first successful connection.</p>}
        </fieldset>
      ) : null}

      {error ? <p role="alert" className="text-label text-[var(--danger)]">{error}</p> : null}

      <div className="flex items-center justify-between gap-2">
        <Button variant="ghost" onClick={onBack}>Back to apps</Button>
        {step === 'agents' ? (
          <div className="flex gap-2">
            {picked.length ? <Button variant="quiet" onClick={() => setStep('tools')}>Choose tools</Button> : null}
            <Button variant="accent" icon="check" disabled={busy} onClick={() => void finish()}>{agent ? `Allow ${agent.name}` : picked.length ? 'Done' : 'Skip for now'}</Button>
          </div>
        ) : null}
        {step === 'tools' ? <Button variant="accent" onClick={() => setStep('agents')}>Done</Button> : null}
      </div>
    </div>
  );
}
