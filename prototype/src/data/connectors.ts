export type ConnectorCategory = 'coding' | 'chat' | 'monitoring' | 'docs' | 'mail' | 'sales' | 'design';
export type SignIn = 'oauth' | 'key' | 'none';

export interface CatalogApp {
  id: string;
  name: string;
  line: string;
  category: ConnectorCategory;
  signIn: SignIn;
  tools: string[];
  composio?: boolean;
}

export const CONNECTOR_CATEGORIES: { id: ConnectorCategory; label: string }[] = [
  { id: 'coding', label: 'Coding' },
  { id: 'chat', label: 'Chat' },
  { id: 'monitoring', label: 'Monitoring' },
  { id: 'docs', label: 'Docs' },
  { id: 'mail', label: 'Mail' },
  { id: 'sales', label: 'Sales' },
  { id: 'design', label: 'Design' },
];

const app = (id: string, name: string, line: string, category: ConnectorCategory, signIn: SignIn, tools: string[]): CatalogApp => ({ id, name, line, category, signIn, tools });

export const CATALOG: CatalogApp[] = [
  app('vercel', 'Vercel', 'Check deployments and read their logs', 'coding', 'oauth', ['list_deployments', 'get_logs', 'get_project']),
  app('cloudflare', 'Cloudflare', 'Manage Workers, DNS and the rest of an account', 'coding', 'oauth', ['list_workers', 'dns_records', 'get_zone']),
  app('supabase', 'Supabase', 'Query databases and manage projects', 'coding', 'oauth', ['run_sql', 'list_projects', 'list_tables']),
  app('neon', 'Neon', 'Run SQL and manage Postgres branches', 'coding', 'oauth', ['run_sql', 'create_branch']),
  app('netlify', 'Netlify', 'Deploy sites and check their builds', 'coding', 'oauth', ['deploy', 'list_builds']),
  app('gitlab', 'GitLab', 'Read and update issues and merge requests', 'coding', 'oauth', ['list_issues', 'get_merge_request', 'comment']),
  app('context7', 'Context7', 'Current docs and examples for code libraries', 'coding', 'none', ['resolve_library', 'get_docs']),
  app('sentry', 'Sentry', 'Look into errors and the events behind them', 'monitoring', 'oauth', ['search_issues', 'get_event']),
  app('datadog', 'Datadog', 'Search logs, metrics and monitors', 'monitoring', 'oauth', ['search_logs', 'query_metrics', 'list_monitors']),
  app('posthog', 'PostHog', 'Query product analytics and feature flags', 'monitoring', 'oauth', ['run_query', 'list_flags']),
  app('slack', 'Slack', 'Read channels and post messages', 'chat', 'oauth', ['read_channel', 'send_message', 'search']),
  app('discord', 'Discord', 'Read and post in your servers', 'chat', 'key', ['read_channel', 'send_message']),
  app('atlassian', 'Atlassian', 'Jira issues and Confluence pages', 'docs', 'oauth', ['search_issues', 'get_page', 'create_issue']),
  app('notion', 'Notion', 'Search, read and edit pages', 'docs', 'oauth', ['search', 'get_page', 'update_page']),
  app('clickup', 'ClickUp', 'Manage tasks, lists and docs', 'docs', 'oauth', ['list_tasks', 'create_task']),
  app('airtable', 'Airtable', 'Query and edit bases, tables and records', 'docs', 'oauth', ['list_records', 'update_record']),
  app('todoist', 'Todoist', 'Add, sort and complete tasks', 'docs', 'oauth', ['add_task', 'complete_task']),
  app('zapier', 'Zapier', 'Run actions in the apps you set up in Zapier', 'docs', 'oauth', ['run_action']),
  app('granola', 'Granola', 'Search meeting notes and transcripts', 'mail', 'oauth', ['search_notes', 'get_transcript']),
  app('stripe', 'Stripe', 'Look up payments, customers and subscriptions', 'sales', 'key', ['list_payments', 'get_customer']),
  app('intercom', 'Intercom', 'Search conversations, contacts and articles', 'sales', 'oauth', ['search_conversations', 'get_contact']),
  app('figma', 'Figma', 'Read frames, components and design tokens', 'design', 'oauth', ['get_file', 'get_node']),
];

export const COMPOSIO_APPS: CatalogApp[] = [
  { id: 'cmp-gmail', name: 'Gmail', line: 'Read, draft and send mail', category: 'mail', signIn: 'oauth', tools: ['search_threads', 'create_draft'], composio: true },
  { id: 'cmp-gcal', name: 'Google Calendar', line: 'Find and create events', category: 'docs', signIn: 'oauth', tools: ['list_events', 'create_event'], composio: true },
  { id: 'cmp-hubspot', name: 'HubSpot', line: 'Contacts, deals and companies', category: 'sales', signIn: 'oauth', tools: ['search_contacts', 'update_deal'], composio: true },
  { id: 'cmp-linear', name: 'Linear', line: 'Issues, cycles and projects', category: 'coding', signIn: 'oauth', tools: ['list_issues', 'create_issue'], composio: true },
];

/** Studio-wide sign-in state (D59); ids of apps Studio is signed in to. */
export const INITIAL_CONNECTED = ['sentry', 'notion'];
export const EXPIRED = ['atlassian'];
export const INITIAL_ALLOWED: Record<string, string[]> = { sentry: ['rhea'], notion: [] };

import { useSyncExternalStore } from 'react';

interface ConnectorState { connected: string[]; expired: string[]; allowed: Record<string, string[]>; custom: CatalogApp[] }
let state: ConnectorState = { connected: INITIAL_CONNECTED, expired: EXPIRED, allowed: INITIAL_ALLOWED, custom: [] };
const listeners = new Set<() => void>();
const set = (next: ConnectorState) => { state = next; listeners.forEach((l) => l()); };

/** One store so Settings and the agent drawer show the same Studio-wide state (D60, D63). */
export function useConnectors() {
  const s = useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => state);
  return {
    ...s,
    signIn: (id: string) => set({ ...state, connected: [...new Set([...state.connected, id])], expired: state.expired.filter((x) => x !== id) }),
    allow: (id: string, agentIds: string[]) => set({ ...state, allowed: { ...state.allowed, [id]: [...new Set([...(state.allowed[id] ?? []), ...agentIds])] } }),
    revoke: (id: string, agentId: string) => set({ ...state, allowed: { ...state.allowed, [id]: (state.allowed[id] ?? []).filter((a) => a !== agentId) } }),
    addCustom: (a: CatalogApp) => set({ ...state, custom: [...state.custom, a] }),
  };
}

export const allApps = (custom: CatalogApp[]) => [...CATALOG, ...custom, ...COMPOSIO_APPS];
