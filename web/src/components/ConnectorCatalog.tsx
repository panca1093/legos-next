import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, Search } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { CONNECTOR_CATEGORIES, errorText, type Client, type Schema } from '../lib/client';
import { AppTile, ConnectorSteps } from './ConnectorSteps';

type Entry = Schema['ConnectorCatalogEntry'];
type Filter = 'all' | 'composio' | 'custom' | Schema['ConnectorCategory'];

const STATE_LABEL = { connected: 'Connected', needs_sign_in: 'Sign in', sign_in_again: 'Sign in again' } as const;

/** The one Add apps dialog, opened from Settings and from the agent drawer. `agent` is set from the drawer, which only adds the allow-this-agent step. */
export function ConnectorCatalog({ api, agents, agent, onChanged, onClose }: {
  api: Client;
  agents: Schema['Agent'][];
  agent?: Schema['Agent'];
  onChanged: () => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [entries, setEntries] = useState<Entry[]>([]);
  const [composio, setComposio] = useState<{ has_key: boolean; items: Entry[] }>();
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<Filter>('all');
  const [more, setMore] = useState(false);
  const [byUrl, setByUrl] = useState(false);
  const [url, setUrl] = useState('');
  const [composioKey, setComposioKey] = useState('');
  const [picked, setPicked] = useState<Entry>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => { dialog.current?.showModal(); }, []);

  const load = useCallback(async () => {
    try {
      const { data } = await api.request<{ items: Entry[] }>(`/connectors/catalog${agent ? `?agent_id=${agent.id}` : ''}`);
      setEntries(data.items);
      if (filter === 'composio') setComposio((await api.request<{ has_key: boolean; items: Entry[] }>(`/composio/apps?query=${encodeURIComponent(query)}`)).data);
      setError('');
    } catch (reason) { setError(errorText(reason)); }
  }, [api, agent, filter, query]);
  useEffect(() => { void load(); }, [load]);

  const refreshed = () => { onChanged(); void load(); };

  const pool = filter === 'composio' ? composio?.items ?? [] : filter === 'custom' ? entries.filter((a) => a.route === 'custom')
    : filter === 'all' ? entries : entries.filter((a) => a.category === filter);
  const rows = pool.filter((a) => `${a.name} ${a.line ?? ''}`.toLowerCase().includes(query.toLowerCase()));
  const stateOf = (a: Entry) => agent && a.allowed ? 'Allowed' : a.state === 'add' ? null : STATE_LABEL[a.state];

  async function addByUrl() {
    setBusy(true);
    setError('');
    try {
      const host = url.replace(/^https?:\/\//, '').split('/')[0];
      const { data } = await api.request<Schema['McpServer']>('/mcp-servers', 'POST', { name: host, transport: 'http', endpoint: url.trim(), allow_agent: agent?.id });
      refreshed();
      setPicked({ id: `custom-${data.id}`, name: host, line: url, category: 'coding', sign_in: 'oauth', route: 'custom', server_id: data.id, state: 'add' });
    } catch (reason) { setError(errorText(reason)); } finally { setBusy(false); }
  }

  async function saveComposioKey() {
    setBusy(true);
    try {
      await api.request('/composio/key', 'PUT', { key: composioKey.trim() });
      setComposioKey('');
      await load();
    } catch (reason) { setError(errorText(reason)); } finally { setBusy(false); }
  }

  const chip = (id: Filter, label: string) => (
    <button data-ds-raw="filter chip" key={id} type="button" aria-pressed={filter === id} onClick={() => setFilter(id)}
      className={`rounded-ds-pill border px-3 py-1 text-label ${filter === id ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
      {label}
    </button>
  );

  return (
    <dialog
      ref={dialog}
      aria-label={agent ? `Add apps to ${agent.name}` : 'Add apps'}
      onClose={onClose}
      className="m-auto w-full max-w-3xl rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5 text-[var(--ink)] shadow-[var(--shadow-pop)] backdrop:bg-[var(--canvas)]/60"
    >
      {picked ? (
        <ConnectorSteps api={api} entry={picked} agents={agents} agent={agent} onBack={() => { setPicked(undefined); void load(); }} onChanged={refreshed} onDone={() => dialog.current?.close()} />
      ) : (
        <div className="space-y-4">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-heading font-semibold">{agent ? `Add apps to ${agent.name}` : 'Add apps'}</h2>
            <Button variant="quiet" icon="plus" onClick={() => setByUrl((v) => !v)}>Add by URL</Button>
          </div>
          {byUrl ? (
            <div className="flex items-end gap-2">
              <div className="min-w-0 flex-1"><Field label="Server URL" value={url} mono placeholder="https://mcp.example.com/mcp" onChange={(event) => setUrl(event.currentTarget.value)} /></div>
              <Button variant="accent" disabled={busy || !/^https?:\/\/\S+$/.test(url)} onClick={() => void addByUrl()}>Continue</Button>
            </div>
          ) : null}
          <div className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] focus-within:border-[var(--accent)] bg-[var(--surface)] px-3 py-2">
            <Search className="h-4 w-4 shrink-0 text-[var(--ink-muted)]" aria-hidden />
            <input data-ds-raw="search with leading icon" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search apps" aria-label="Search apps"
              className="min-w-0 flex-1 border-0 bg-transparent !p-0 text-body outline-none" />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {chip('all', 'All')}
            {CONNECTOR_CATEGORIES.slice(0, 3).map((c) => chip(c.id, c.label))}
            <span className="relative">
              <button data-ds-raw="menu trigger" type="button" aria-expanded={more} onClick={() => setMore((v) => !v)} className="rounded-ds-pill border border-[var(--border-subtle)] px-3 py-1 text-label text-[var(--ink-muted)]">More ▾</button>
              {more ? (
                <div className="absolute left-0 top-full z-10 mt-1 flex flex-col rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1 shadow-[var(--shadow-pop)]">
                  {CONNECTOR_CATEGORIES.slice(3).map((c) => (
                    <button data-ds-raw="menu item" key={c.id} type="button" onClick={() => { setFilter(c.id); setMore(false); }} className="rounded-ds-sm px-3 py-1 text-left text-label text-[var(--ink)] hover:bg-[var(--surface-hover)]">{c.label}</button>
                  ))}
                </div>
              ) : null}
            </span>
            {chip('composio', 'Composio')}
            {chip('custom', 'Custom')}
          </div>
          {filter === 'composio' && composio && !composio.has_key ? (
            <div className="flex items-end gap-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
              <label className="min-w-0 flex-1 space-y-1">
                <span className="text-label font-medium text-[var(--ink-secondary)]">Composio key for the full list</span>
                <input data-ds-raw="secret" type="password" value={composioKey} onChange={(event) => setComposioKey(event.target.value)} placeholder="Paste your Composio key"
                  className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-body" />
              </label>
              <Button variant="quiet" disabled={busy || !composioKey.trim()} onClick={() => void saveComposioKey()}>Save key</Button>
            </div>
          ) : null}
          {error ? <p role="alert" className="text-label text-[var(--danger)]">{error}</p> : null}
          <p className="text-label text-[var(--ink-muted)]">Apps {rows.length}</p>
          <ul className="grid max-h-[50vh] grid-cols-1 gap-2 overflow-y-auto sm:grid-cols-2">
            {rows.map((a) => {
              const s = stateOf(a);
              return (
                <li key={a.id} className="flex items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
                  <AppTile name={a.name} />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-body font-medium text-[var(--ink)]">{a.name}{a.route === 'composio' ? <span className="ml-2 text-label font-normal text-[var(--ink-muted)]">Composio</span> : null}</div>
                    <div className="truncate text-label text-[var(--ink-muted)]">{a.line}</div>
                  </div>
                  {s === 'Allowed' ? (
                    <span className="flex items-center gap-1 text-label text-[var(--ok)]"><Check className="h-4 w-4" aria-hidden /> Allowed</span>
                  ) : (
                    <Button variant="quiet" size="sm" onClick={() => setPicked(a)}>
                      {s === 'Connected' ? (agent ? 'Allow' : 'Manage') : s ?? 'Add'}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
          <div className="flex justify-end"><Button variant="ghost" onClick={() => dialog.current?.close()}>Close</Button></div>
        </div>
      )}
    </dialog>
  );
}
