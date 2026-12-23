import { useEffect, useRef, useState } from 'react';
import { Check, Search } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { CONNECTOR_CATEGORIES, errorText, type Client, type Schema } from '../lib/client';
import { AppTile, ConnectorSteps } from './ConnectorSteps';

type Entry = Schema['ConnectorCatalogEntry'];
type Filter = 'all' | 'composio' | 'custom' | Schema['ConnectorCategory'];

const STATE_LABEL = { connected: 'Connected', needs_sign_in: 'Sign in', sign_in_again: 'Sign in again' } as const;

/** The one Add apps dialog, opened from Settings and from the agent drawer. `agent` is set from the drawer, which only adds the allow-this-agent step. */
export function ConnectorCatalog({ api, agents, agent, onChanged, onClose, onManage }: {
  api: Client;
  agents: Schema['Agent'][];
  agent?: Schema['Agent'];
  onChanged: () => void;
  onClose: () => void;
  onManage?: (serverId: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  const [entries, setEntries] = useState<Entry[]>();
  const [composio, setComposio] = useState<{ has_key: boolean; items: Entry[] }>();
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<Filter>('all');
  const [more, setMore] = useState(false);
  const [byUrl, setByUrl] = useState(false);
  const [url, setUrl] = useState('');
  const [urlOAuth, setUrlOAuth] = useState(true);
  const urlField = useRef<HTMLDivElement>(null);
  const [composioKey, setComposioKey] = useState('');
  const [picked, setPicked] = useState<Entry>();
  const [refresh, setRefresh] = useState(0);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => { dialog.current?.showModal(); }, []);

  const composioQuery = filter === 'composio' ? query : null;
  useEffect(() => {
    let stale = false;
    const request = composioQuery === null
      ? api.request<{ items: Entry[] }>(`/connectors/catalog${agent?.id ? `?agent_id=${encodeURIComponent(agent.id)}` : ''}`)
      : api.request<{ has_key: boolean; items: Entry[] }>(`/composio/apps?query=${encodeURIComponent(composioQuery)}`);
    setLoading(true);
    setLoadError('');
    request.then(({ data }) => {
      if (stale) return;
      if ('has_key' in data && typeof data.has_key === 'boolean') setComposio({ has_key: data.has_key, items: data.items });
      else setEntries(data.items);
    }).catch((reason) => { if (!stale) setLoadError(errorText(reason)); })
      .finally(() => { if (!stale) setLoading(false); });
    return () => { stale = true; };
  }, [api, agent?.id, composioQuery, refresh]);

  const reload = () => setRefresh((value) => value + 1);
  const refreshed = () => { onChanged(); reload(); };

  const pool = filter === 'composio' ? composio?.items : filter === 'custom' ? entries?.filter((a) => a.route === 'custom')
    : filter === 'all' ? entries : entries?.filter((a) => a.category === filter);
  const rows = pool?.filter((a) => `${a.name} ${a.line ?? ''}`.toLowerCase().includes(query.toLowerCase())) ?? [];
  const stateOf = (a: Entry) => {
    if (a.state === 'needs_sign_in' || a.state === 'sign_in_again') return STATE_LABEL[a.state];
    if (agent && a.allowed) return 'Allowed';
    return a.state === 'add' ? null : STATE_LABEL[a.state];
  };

  let endpoint: URL | undefined;
  try {
    const parsed = new URL(url.trim());
    if (/^https?:$/.test(parsed.protocol) && !parsed.username && !parsed.password && !parsed.hash) endpoint = parsed;
  } catch { /* Wait for a complete URL. */ }

  function addByUrl() {
    if (!endpoint) return;
    returnFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setPicked({ id: 'custom-url', name: endpoint.host, url: endpoint.href, category: 'coding', sign_in: urlOAuth ? 'oauth' : 'none', route: 'custom', state: 'add' });
  }

  function select(entry: Entry) {
    if (entry.id === 'custom') {
      setByUrl(true);
      window.requestAnimationFrame(() => urlField.current?.querySelector('input')?.focus());
    } else if (!agent && onManage && entry.server_id && entry.state === 'connected') {
      onManage(entry.server_id);
    } else {
      returnFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      setPicked(entry);
    }
  }

  async function saveComposioKey() {
    setBusy(true);
    setError('');
    try {
      await api.request('/composio/key', 'PUT', { key: composioKey.trim() });
      setComposioKey('');
      reload();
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
        <ConnectorSteps api={api} entry={picked} agents={agents} agent={agent} onBack={() => {
          setPicked(undefined);
          window.requestAnimationFrame(() => returnFocus.current?.focus());
          reload();
        }} onChanged={refreshed} onDone={() => dialog.current?.close()} />
      ) : null}
      <div hidden={!!picked} className="space-y-4">
        <div className="flex items-center justify-between gap-3">
          <h2 className="text-heading font-semibold">{agent ? `Add apps to ${agent.name}` : 'Add apps'}</h2>
          <Button variant="quiet" icon="plus" onClick={() => setByUrl((v) => !v)}>Add by URL</Button>
        </div>
        {byUrl ? (
          <div className="space-y-2">
            <div className="flex flex-wrap items-end gap-2">
              <div ref={urlField} className="min-w-0 flex-1"><Field label="Server URL" value={url} mono placeholder="https://mcp.example.com/mcp" onChange={(event) => setUrl(event.currentTarget.value)} /></div>
              <Button variant="accent" disabled={!endpoint} onClick={addByUrl}>Continue</Button>
            </div>
            <label className="settings-toggle-row flex items-center gap-2 text-body-sm text-[var(--ink-secondary)]">
              <input data-ds-raw="checkbox" type="checkbox" checked={urlOAuth} onChange={(event) => setUrlOAuth(event.currentTarget.checked)} className="settings-checkbox shrink-0" />
              Use OAuth sign-in
            </label>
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
        {loading ? <p role="status" className="text-body-sm text-[var(--ink-muted)]">Loading apps…</p>
          : loadError ? <div className="flex flex-wrap items-center gap-2"><p role="alert" className="text-body-sm text-[var(--danger)]">{loadError}</p><Button variant="quiet" onClick={reload}>Retry</Button></div>
          : rows.length ? <p className="text-label text-[var(--ink-muted)]">Apps {rows.length}</p>
          : <p className="text-body-sm text-[var(--ink-muted)]">No apps match your search.</p>}
        <ul className="grid max-h-[50vh] grid-cols-1 gap-2 overflow-y-auto sm:grid-cols-2">
          {rows.map((a) => {
            const s = stateOf(a);
            return (
              <li key={a.id} className="flex items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
                <AppTile name={a.name} />
                <div className="min-w-0 flex-1">
                  <div className="break-words text-body font-medium text-[var(--ink)]">{a.name}{a.route === 'composio' ? <span className="ml-2 text-label font-normal text-[var(--ink-muted)]">Composio</span> : null}</div>
                  <div className="break-words text-body-sm text-[var(--ink-muted)]">{a.line}</div>
                </div>
                {s === 'Allowed' ? (
                  <span className="flex items-center gap-1 text-label text-[var(--ok)]"><Check className="h-4 w-4" aria-hidden /> Allowed</span>
                ) : (
                  <Button variant="quiet" size="sm" onClick={() => select(a)}>
                    {a.id === 'custom' ? 'Set up' : s === 'Connected' ? (agent ? 'Allow' : 'Manage') : s ?? 'Add'}
                  </Button>
                )}
              </li>
            );
          })}
        </ul>
        <div className="flex justify-end"><Button variant="ghost" onClick={() => dialog.current?.close()}>Close</Button></div>
      </div>
    </dialog>
  );
}
