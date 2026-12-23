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
import bitbucket from 'simple-icons/icons/bitbucket.svg';
import confluence from 'simple-icons/icons/confluence.svg';
import jira from 'simple-icons/icons/jira.svg';
import newrelic from 'simple-icons/icons/newrelic.svg';
import { GranolaDark, GranolaLight, Grafana, Playwright, PostgreSQL, Slack } from '@ridemountainpig/svgl-react';
import { useEffect, useRef, useState } from 'react';
import { Check, Plus, Search } from 'lucide-react';
import { CATALOG, CONNECTOR_CATEGORIES, COMPOSIO_APPS, allApps, useConnectors, type CatalogApp } from '../data/connectors';
import type { AgentProfile } from '../types/studio';
import { ConnectorSteps } from './ConnectorSteps';
import { BTN, FOCUS } from './OnboardingV3';

/** Provider icon when the icon set has one, else the initial. */
const ICONS: Record<string, string> = {
  'github mcp': github, 'linear issues': linear,
  vercel, cloudflare, figma, notion, github, zapier, gmail: google, 'google calendar': google,
  supabase, neon, netlify, gitlab, sentry, datadog, posthog, discord, atlassian, clickup, airtable, todoist, stripe, intercom, hubspot, linear, bitbucket, confluence, jira, newrelic,
};

// simple-icons and the lobehub mono marks are black; dark mode inverts them.
const MONO = new Set([vercel, notion, github, supabase, neon, netlify, gitlab, sentry, datadog, posthog, discord, atlassian, clickup, airtable, todoist, stripe, intercom, hubspot, linear, bitbucket, confluence, jira, newrelic]);

export function AppTile({ name }: { name: string }) {
  const icon = ICONS[name.toLowerCase()] ?? name.toLowerCase().split(/[^a-z0-9]+/).reverse().map((word) => ICONS[word]).find(Boolean);
  return (
    <span aria-hidden className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-md bg-[var(--surface-hover)] text-body font-semibold text-[var(--ink-secondary)]">
      {name.toLowerCase() === 'slack' ? <Slack className="h-5 w-5" />
        : name.toLowerCase() === 'postgres read-only' ? <PostgreSQL className="h-5 w-5" />
        : name.toLowerCase() === 'grafana telemetry' ? <Grafana className="h-5 w-5" />
        : name.toLowerCase() === 'playwright browser' ? <Playwright className="h-5 w-5" />
        : name.toLowerCase() === 'granola' ? <><GranolaLight className="h-5 w-5 dark:hidden" /><GranolaDark className="hidden h-5 w-5 dark:block" /></>
        : icon ? <img src={icon} alt="" className={`h-5 w-5 ${MONO.has(icon) ? 'dark:invert' : ''}`} /> : name[0]}
    </span>
  );
}

type Filter = 'all' | 'composio' | 'custom' | (typeof CONNECTOR_CATEGORIES)[number]['id'];

/**
 * The one Add apps dialog (G12 D59, D62), opened from Settings › Connectors and from the agent drawer.
 * `agent` is set from the drawer, which only adds the allow-this-agent step.
 */
export function ConnectorCatalog({ agents, agent, onClose, inline, onSaved }: {
  agents: AgentProfile[];
  agent?: AgentProfile;
  onClose: () => void;
  inline?: boolean;
  onSaved?: (app: CatalogApp, agents: string[], tools: string[]) => void;
}) {
  const store = useConnectors();
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<Filter>('all');
  const [more, setMore] = useState(false);
  const [byUrl, setByUrl] = useState(false);
  const [url, setUrl] = useState('');
  const [picked, setPicked] = useState<CatalogApp>();

  useEffect(() => { if (!inline) dialog.current?.showModal(); }, [inline]);
  const close = () => inline ? onClose() : dialog.current?.close();

  const pool = filter === 'composio' ? COMPOSIO_APPS : filter === 'custom' ? store.custom : filter === 'all' ? allApps(store.custom) : CATALOG.filter((a) => a.category === filter);
  const rows = pool.filter((a) => `${a.name} ${a.line}`.toLowerCase().includes(query.toLowerCase()));
  const stateOf = (a: CatalogApp) => {
    if (agent && store.allowed[a.id]?.includes(agent.id)) return 'Allowed';
    if (store.expired.includes(a.id)) return 'Sign in again';
    if (store.connected.includes(a.id)) return 'Connected';
    return null;
  };
  const chip = (id: Filter, label: string) => (
    <button key={id} type="button" aria-pressed={filter === id} onClick={() => setFilter(id)}
      className={`rounded-ds-pill border px-3 py-1 text-label ${FOCUS} ${filter === id ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
      {label}
    </button>
  );
  const primary = CONNECTOR_CATEGORIES.slice(0, 3);

  const addByUrl = () => {
    const host = url.replace(/^https?:\/\//, '').split('/')[0];
    const app: CatalogApp = { id: `custom-${host}`, name: host, line: url, category: 'coding', signIn: 'oauth', tools: ['tool_1', 'tool_2'] };
    store.addCustom(app);
    setPicked(app);
  };

  const Container = inline ? 'section' : 'dialog';
  return (
    <Container
      ref={inline ? undefined : dialog}
      aria-label={agent ? `Add apps to ${agent.name}` : 'Add apps'}
      onClose={onClose}
      className={inline ? 'rounded-ds-md border border-[var(--border-subtle)] p-4' : "m-auto w-full max-w-3xl rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5 text-[var(--ink)] shadow-[var(--shadow-pop)] backdrop:bg-[var(--canvas)]/60"}
    >
      {picked ? (
        <ConnectorSteps app={picked} agents={agents} agent={agent} onBack={() => setPicked(undefined)} onDone={(agents, tools) => { if (onSaved) onSaved(picked, agents, tools); else close(); }} />
      ) : (
        <div className="space-y-4">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-heading font-semibold">{agent ? `Add apps to ${agent.name}` : 'Add apps'}</h2>
            <button type="button" className={BTN.quiet} onClick={() => setByUrl((v) => !v)}><Plus className="h-4 w-4" aria-hidden /> Add by URL</button>
          </div>
          {byUrl ? (
            <div className="flex items-center gap-2">
              <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://mcp.example.com/mcp" aria-label="Server URL"
                className={`min-w-0 flex-1 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-mono ${FOCUS}`} />
              <button type="button" className={BTN.accent} disabled={!/^https?:\/\/\S+$/.test(url)} onClick={addByUrl}>Continue</button>
            </div>
          ) : null}
          <label className="relative block">
            <Search className="pointer-events-none absolute left-3 top-3 h-4 w-4 text-[var(--ink-muted)]" aria-hidden />
            <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search apps" aria-label="Search apps"
              className={`w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] py-2 pl-8 pr-3 text-body ${FOCUS}`} />
          </label>
          <div className="flex flex-wrap items-center gap-2">
            {chip('all', 'All')}
            {primary.map((c) => chip(c.id, c.label))}
            <span className="relative">
              <button type="button" aria-expanded={more} onClick={() => setMore((v) => !v)} className={`rounded-ds-pill border border-[var(--border-subtle)] px-3 py-1 text-label text-[var(--ink-muted)] ${FOCUS}`}>More ▾</button>
              {more ? (
                <div className="absolute left-0 top-full z-10 mt-1 flex flex-col rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1 shadow-[var(--shadow-pop)]">
                  {CONNECTOR_CATEGORIES.slice(3).map((c) => (
                    <button key={c.id} type="button" onClick={() => { setFilter(c.id); setMore(false); }} className="rounded-ds-sm px-3 py-1 text-left text-label text-[var(--ink)] hover:bg-[var(--surface-hover)]">{c.label}</button>
                  ))}
                </div>
              ) : null}
            </span>
            {chip('composio', 'Composio')}
            {chip('custom', 'Custom')}
          </div>
          <p className="text-label text-[var(--ink-muted)]">Apps {rows.length}</p>
          <ul className="grid max-h-[50vh] grid-cols-1 gap-2 overflow-y-auto lg:grid-cols-2">
            {rows.map((a) => {
              const s = stateOf(a);
              return (
                <li key={a.id} className="flex items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
                  <AppTile name={a.name} />
                  <div className="min-w-0 flex-1">
                    <div className="break-words text-body font-medium text-[var(--ink)]">{a.name}{a.composio ? <span className="ml-2 text-label font-normal text-[var(--ink-muted)]">Composio</span> : null}</div>
                    <div className="break-words text-body-sm text-[var(--ink-muted)]">{a.line}</div>
                  </div>
                  {s === 'Allowed' ? (
                    <span className="flex items-center gap-1 text-label text-[var(--ok)]"><Check className="h-4 w-4" aria-hidden /> Allowed</span>
                  ) : (
                    <button type="button" className={BTN.quiet} aria-label={`${s === 'Connected' ? (agent ? 'Allow' : 'Manage') : s ?? 'Add'} ${a.name}`} onClick={() => setPicked(a)}>
                      {s === 'Connected' ? (agent ? 'Allow' : 'Connected') : s ?? 'Add'}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
          <div className="flex justify-end"><button type="button" className={BTN.ghost} onClick={close}>Close</button></div>
        </div>
      )}
    </Container>
  );
}
