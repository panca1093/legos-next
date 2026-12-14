import { useEffect, useRef, useState, type ReactNode } from 'react';
import { AgentMark, Button, Field, Icon, IconButton, Meter, Segmented, Status } from 'virtual:legos-design-system';
import { ApiError, errorText, type Client, type Page, type Schema } from '../lib/client';
import { agentDisplayName } from '../lib/conversations';
import type { operations } from '../lib/schema';
import type { Tree } from './WorkspaceSidebar';
import { usd, workspaceBudget, type BudgetTarget } from './BudgetEditor';

type Summary = operations['getMetricsSummary']['responses'][200]['content']['application/json'];
type ThroughputSnapshot = operations['getThroughput']['responses'][200]['content']['application/json'];
type Throughput = NonNullable<ThroughputSnapshot['items']>;
type AgentMetrics = NonNullable<operations['getAgentMetrics']['responses'][200]['content']['application/json']['items']>;
type Run = Schema['Run'];
type Activity = Schema['ActivityRow'];
type Detail = { label: string; search?: string; source?: 'activity'; run?: Run; activity?: Activity };
export type HistoryTarget = Detail;

const CAP_PRESETS = [250, 500, 800, 1200];
const ranges = [{ value: '7d', label: '7 days' }, { value: '24h', label: '24 hours' }, { value: '1h', label: '1 hour' }] as const;
type Range = typeof ranges[number]['value'];
const chartOptions = [{ value: 'issues_done', label: 'Jobs' }, { value: 'tokens', label: 'Tokens' }];
const activityFilters = ['All', 'Needs approval', 'In progress', 'Completed'];
type Sort = 'name' | 'issues' | 'errors';
const rangeHours: Record<Range, number> = { '7d': 168, '24h': 24, '1h': 1 };
const from = (range: Range) => new Date(Date.now() - rangeHours[range] * 3600000).toISOString();
const date = (value?: string) => value ? new Date(value).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' }) : '—';
const bucketLabel = (value: string | undefined, range: Range) => {
  if (!value) return '—';
  const offset = value.match(/[+-]\d{2}:\d{2}$/)?.[0] || 'UTC';
  return new Date(value).toLocaleString(undefined, range === '7d' ? { weekday: 'short', timeZone: offset }
    : { hour: 'numeric', timeZone: offset });
};
const number = (value?: number | null) => value == null ? '—' : value.toLocaleString();
const runCode = (run: Run) => run.id.slice(-8);
const actionName = (action?: string) => action ? action.replace(/[._]/g, ' ') : 'Workspace activity';

function runStatus(run: Run) {
  if (run.state === 'failed') return 'Failed';
  if (run.state === 'cancelled') return 'Cancelled';
  if (run.state === 'awaiting_permission') return 'Needs approval';
  if (run.state === 'running' || run.state === 'starting' || run.state === 'cancelling') return 'In progress';
  if (run.state === 'queued') return 'Queued';
  return 'Completed';
}

function statusTone(status: string) {
  if (status === 'Completed' || status === 'Healthy') return 'done';
  if (status === 'Needs approval' || status === 'Degraded') return 'needs';
  if (status === 'In progress') return 'working';
  if (status === 'Failed' || status === 'Cancelled') return 'failed';
  return 'queued';
}

function agentRole(role?: string) {
  if (/lead|plan/i.test(role || '')) return 'planner';
  if (/review/i.test(role || '')) return 'reviewer';
  if (/writ/i.test(role || '')) return 'writer';
  if (/research/i.test(role || '')) return 'researcher';
  return 'builder';
}

function initial(name?: string, fallback = 'A') {
  return (name || fallback).trim().charAt(0).toUpperCase() || fallback;
}

function badgeTone(key: string) {
  let hash = 0;
  for (let i = 0; i < key.length; i++) hash = (hash * 31 + key.charCodeAt(i)) >>> 0;
  return hash % 3;
}

function count(value: number, unit: string) {
  return `${number(value)} ${unit}${value === 1 ? '' : 's'}`;
}

function useHomeData(api: Client, refresh: number, range: Range) {
  const [data, setData] = useState<{
    settings: Schema['WorkspaceSettings']; etag: string | null; spaces: Schema['Space'][];
    summary: Summary; metrics: AgentMetrics; throughput: Throughput; throughputFrom?: string; runs: Run[]; activity: Activity[];
    packets?: Schema['Packet'][]; servers?: Schema['McpServer'][]; skills?: Schema['SkillVersion'][];
  }>();
  const [error, setError] = useState('');
  const loaded = useRef(false);
  useEffect(() => {
    let live = true;
    function get<T>(path: string) { return api.request<T>(path); }
    function optional<T>(path: string) {
      return get<Page<T>>(path).then(({ data }) => data.items || []).catch((error: unknown) => {
        if (error instanceof ApiError && [404, 405, 501].includes(error.status)) return undefined;
        throw error;
      });
    }
    const load = () => {
      Promise.all([
        get<Schema['WorkspaceSettings']>('/workspace/settings'), get<Page<Schema['Space']>>('/spaces'),
        get<Summary>(`/metrics/summary?range=${range}`),
        get<{ items?: AgentMetrics }>(`/metrics/agents?range=${range}`),
        get<ThroughputSnapshot>(`/metrics/throughput?range=${range}&bucket=${range === '7d' ? 'day' : 'hour'}`),
        get<Page<Run>>('/runs'), get<Page<Activity>>('/activity?latest=true'),
        optional<Schema['Packet']>('/packets'), optional<Schema['McpServer']>('/mcp-servers'), optional<Schema['SkillVersion']>('/skills'),
      ]).then(([settings, spaces, summary, metrics, throughput, runs, activity, packets, servers, skills]) => {
        if (!live) return;
        loaded.current = true;
        setError('');
        setData({ settings: settings.data, etag: settings.etag, spaces: spaces.data.items || [], summary: summary.data,
          metrics: metrics.data.items || [], throughput: throughput.data.items || [], throughputFrom: throughput.data.from, runs: runs.data.items || [],
          activity: activity.data.items || [], packets, servers, skills });
      }).catch((error) => { if (live) setError(errorText(error)); });
    };
    if (!loaded.current) {
      load();
      return () => { live = false; };
    }
    const timer = window.setTimeout(load, 200);
    return () => { live = false; window.clearTimeout(timer); };
  }, [api, refresh, range]);
  return { data, error };
}

function Tile({ label, value, detail, icon, tone, onClick }: {
  label: string; value: string; detail: string; icon: ReactNode; tone?: 'accent' | 'warn'; onClick?: () => void;
}) {
  const content = <><div className="home-tile-label"><span>{label}</span>{icon}</div>
    <strong>{value}</strong><small>{detail}</small></>;
  const classes = `home-card home-tile${tone ? ` home-tile-${tone}` : ''}`;
  return onClick ? <button className={classes} type="button" onClick={onClick}>{content}</button> : <div className={classes}>{content}</div>;
}

export function HomeDashboard({ api, refresh, agents, allAgents, engines, trees, needs, pendingSessions, onNeeds, onAddSpace, onNewSession, onOpenSpace, onBudget, onHistory, onReload }: {
  api: Client; refresh: number; agents: Schema['Agent'][]; allAgents: Schema['Agent'][]; engines: Schema['Engine'][]; trees: Tree[];
  needs: number; pendingSessions: ReadonlySet<string>;
  onNeeds: () => void; onAddSpace: (spaceId?: string) => void; onOpenSpace: (spaceId: string) => void; onNewSession: (spaceId?: string) => void;
  onBudget: (target: BudgetTarget) => void; onHistory: (target: HistoryTarget) => void; onReload: () => void;
}) {
  const [range, setRange] = useState<Range>('7d');
  const { data, error } = useHomeData(api, refresh, range);
  const [saveError, setSaveError] = useState('');
  const [saving, setSaving] = useState(false);
  const [adjust, setAdjust] = useState(false);
  const [chart, setChart] = useState<'issues_done' | 'tokens'>('issues_done');
  const [chartIndex, setChartIndex] = useState<number>();
  const [dock, setDock] = useState<'mcp' | 'skills'>('mcp');
  const [search, setSearch] = useState('');
  const [activityFilter, setActivityFilter] = useState('All');
  const [sort, setSort] = useState<{ key: Sort; ascending: boolean }>({ key: 'issues', ascending: false });
  const setSortKey = (key: Sort) => setSort((current) => ({ key, ascending: current.key === key ? !current.ascending : key === 'name' }));
  const [spaceFilter, setSpaceFilter] = useState<string>();
  const [draftCap, setDraftCap] = useState<number>();
  const cap = data?.settings.monthly_spend_limit_usd;
  useEffect(() => { setDraftCap(cap == null ? undefined : Number(cap)); }, [cap]);
  async function setCap(cap: number) {
    if (!data?.etag || saving) return;
    setSaving(true);
    setSaveError('');
    try {
      await api.request('/workspace/settings', 'PATCH', { monthly_spend_limit_usd: cap }, { 'If-Match': data.etag });
      onReload();
    } catch (error) { setSaveError(errorText(error)); }
    finally { setSaving(false); }
  }
  const activeAgents = agents.filter((agent) => agent.status && agent.status !== 'idle');
  const month = data?.settings.spend?.month;
  const tokenCap = data?.settings.token_budget;
  const usedTokens = month?.unpriced_tokens ?? 0;
  const remaining = tokenCap == null ? null : Math.max(0, tokenCap - usedTokens);
  const bucket = chartIndex === undefined ? undefined : data?.throughput[chartIndex];
  const max = Math.max(1, ...(data?.throughput.map((item) => item[chart] ?? 0) || []));
  const usdUsed = cap == null ? undefined : Number(cap) === 0 ? 100 : Math.round((month?.cost || 0) / Number(cap) * 100);
  const stepCap = (delta: number) => void setCap(Math.max(0, Number(cap ?? 0) + delta));
  const selectedSpace = data?.spaces.find((space) => space.id === spaceFilter);
  const periodSearch = new URLSearchParams({ from: data?.summary.from || from(range) });
  const monthlySearch = (spaceId?: string) => new URLSearchParams({
    ...(spaceId && { space_id: spaceId }),
    ...(month?.starts_at && { from: month.starts_at }),
    ...(month?.resets_at && { until: month.resets_at }),
  }).toString();
  const workspaceRepos = trees.reduce((count, tree) => count + (tree.repos?.length || 0), 0);
  const agentFor = (id?: string) => allAgents.find((agent) => agent.id === id);
  const engineFor = (agent?: Schema['Agent']) => engines.find((engine) => engine.id === agent?.engine_id)?.name;
  const metricHistory = (label: string, extra: Record<string, string> = {}) => onHistory({
    label, search: new URLSearchParams({ ...Object.fromEntries(periodSearch), ...extra }).toString(),
  });
  const activityRows = (data?.activity || []).map((activity) => ({
    id: activity.id, code: '', title: actionName(activity.action),
    agent: agentFor(activity.actor?.startsWith('agent:') ? activity.actor.slice(6) : undefined),
    owner: activity.actor?.startsWith('agent:') ? agentDisplayName(agentFor(activity.actor.slice(6)), engines) || 'Agent' : activity.actor || 'Daemon',
    space: activity.space_id, at: activity.at, status: 'Change', cost: null, tokens: null,
    detail: { label: actionName(activity.action), activity } as Detail,
  }));
  const runRows = (data?.runs || []).map((run) => ({
    id: run.id, code: runCode(run), title: run.issue_id ? 'Issue turn' : 'Chat turn',
    owner: agentDisplayName(agentFor(run.agent_id), engines) || 'Agent', agent: agentFor(run.agent_id), space: run.space_id,
    at: run.created_at, status: run.session_id && pendingSessions.has(run.session_id) && runStatus(run) === 'In progress'
      ? 'Needs approval' : runStatus(run), cost: run.cost, tokens: run.usage?.total_tokens,
    detail: { label: `Run ${runCode(run)}`, run } as Detail,
  }));
  const matches = [...runRows, ...activityRows].sort((a, b) => (b.at || '').localeCompare(a.at || '')).filter((row) =>
    (!spaceFilter || row.space === spaceFilter)
    && (activityFilter === 'All' || row.status === activityFilter)
    && `${row.code} ${row.title} ${row.owner} ${data?.spaces.find((item) => item.id === row.space)?.name || ''}`.toLowerCase().includes(search.trim().toLowerCase()));

  const metrics = data?.metrics.slice().sort((a, b) => {
    const order = sort.key === 'name' ? (a.name || '').localeCompare(b.name || '') : (a[sort.key] || 0) - (b[sort.key] || 0);
    return sort.ascending ? order : -order;
  }) || [];
  const connected = data?.servers?.filter((item) => item.status === 'connected').length;
  const activeSkills = data?.skills?.filter((item) => item.enabled).length;

  return <section className="home-dashboard" aria-label="Home dashboard">
    <div className="home-content">
      <header className="home-header">
        <div className="home-header-title">
          <h1>Home</h1>
          <p className="home-subtitle">Universal control plane for distributed workflows — build alongside autonomous agents.</p>
        </div>
        <div className="home-actions">
          <Button size="md" icon="plus" onClick={() => onAddSpace()}>Add space</Button>
          <Button size="md" variant="primary" icon="plus" className="home-new-session" onClick={() => onNewSession()}>New session</Button>
        </div>
      </header>
      {(error || saveError) && <p role="alert" className="form-error">{error || saveError}</p>}
      {!data && !error && <p role="status">Loading workspace activity</p>}
      {data && <>
        <div className="home-grid home-top">
          <section className="home-card home-cap" aria-label="Monthly capacity">
            <div className="home-muted">Monthly capacity</div>
            <div className="home-capacity"><strong>{remaining == null ? number(usedTokens) : number(remaining)}</strong>
              <span>{remaining == null ? 'unpriced tokens used' : 'tokens left'}</span></div>
            <div className="home-spend">
              {cap != null && <Meter className="home-main-meter" label="Workspace USD budget"
                value={Number(cap) === 0 ? 1 : month?.cost ?? 0} max={Number(cap) || 1} />}
              <div className="home-section-heading">
                <button type="button" className="home-spend-value home-numbers" onClick={() => onHistory({
                  label: 'Monthly workspace spend',
                  search: monthlySearch(),
                })}><strong>{usd(month?.cost)}</strong> <span>{cap == null ? 'USD · no cap' : `/ ${usd(cap)} · ${usdUsed}%`}</span></button>
                <Button variant="ghost" size="sm" icon="settings" className={adjust ? 'home-link home-link-active' : 'home-link'}
                  aria-expanded={adjust} onClick={() => setAdjust(!adjust)}>
                  {adjust ? 'Done' : 'Adjust cap'}</Button>
              </div>
            </div>
            {adjust && <div className="home-cap-editor">
              <div className="home-section-heading">
                <div className="home-actions home-cap-presets">
                  {CAP_PRESETS.map((item) => <Button key={item} variant={item === Number(cap) ? 'quiet' : 'ghost'} size="sm"
                    disabled={saving} onClick={() => void setCap(item)}>${number(item)}</Button>)}
                </div>
                <div className="home-actions home-cap-step">
                  <Button variant="quiet" size="sm" disabled={saving || !cap} onClick={() => stepCap(-50)}>
                    <span aria-hidden>−</span><span className="sr-only">Decrease monthly cap by 50 dollars</span>
                  </Button>
                  <Button variant="quiet" size="sm" disabled={saving} onClick={() => stepCap(50)}>
                    <Icon name="plus" size={13} /><span className="sr-only">Increase monthly cap by 50 dollars</span>
                  </Button>
                </div>
              </div>
              {cap != null && Number(cap) >= 0 && Number(cap) <= 1500 && <input className="home-cap-slider" type="range" min="0" max="1500" step="50"
                aria-label="Monthly spend hard-stop limit" value={draftCap ?? Number(cap)} disabled={saving}
                onChange={(event) => setDraftCap(Number(event.currentTarget.value))}
                onPointerUp={(event) => { const next = Number(event.currentTarget.value); if (next !== Number(cap)) void setCap(next); }}
                onBlur={(event) => { const next = Number(event.currentTarget.value); if (next !== Number(cap)) void setCap(next); }}
                onKeyDown={(event) => { if (event.key === 'Enter') { const next = Number(event.currentTarget.value); if (next !== Number(cap)) void setCap(next); } }} />}
              <div className="home-section-heading">
                <span className="home-muted">Hard stop pauses new turns at 100%</span>
                <Button variant="ghost" size="sm" trailing="arrowRight" className="home-link" onClick={() => onBudget(workspaceBudget)}>Guardrails</Button>
              </div>
            </div>}
          </section>
          <div className="home-tiles">
            <Tile label="Goals met" value={number(data.summary.goals_done)} detail={count(data.summary.runs ?? 0, 'run')} icon={<Icon name="arrowUp" size={14} />}
              tone="accent" onClick={() => onHistory({ label: 'Goals met', source: 'activity',
                search: new URLSearchParams({ from: data.summary.from || from(range), action: 'goal.accepted' }).toString() })} />
            <Tile label="Needs approval" value={number(needs)} detail={needs ? 'Open needs you' : 'Zero blockers'} icon={<Icon name="alert" size={14} />}
              tone={needs > 0 ? 'warn' : undefined} onClick={onNeeds} />
            <Tile label="A2A handoffs" value={number(data.packets?.length)} detail={data.packets ? 'Recorded handoffs' : 'Unavailable on this node'}
              icon={<Icon name="agents" size={14} />} />
            <Tile label="Active agents" value={number(activeAgents.length)} detail={count(workspaceRepos, 'repo')}
              onClick={() => document.getElementById('agent-performance')?.focus()} icon={<span className="home-agent-icons">
                {agents.slice(0, 4).map((agent) => <AgentMark key={agent.id} size="sm" iconOnly name={agent.name || 'Agent'}
                  role={agentRole(agent.role)} active={activeAgents.includes(agent)} />)}
              </span>} />
          </div>
        </div>

        <div className="home-grid home-details">
          <div className="home-stack">
            <section className="home-card">
              <div className="home-section-heading">
                <div className="home-chart-heading"><h2>Agent throughput</h2><span className={bucket ? 'home-numbers home-chart-selected' : 'home-muted'}>
                  {bucket ? `${bucketLabel(bucket.at, range)} · ${count(bucket.issues_done ?? 0, 'job')} · ${count(bucket.tokens ?? 0, 'token')} · ${usd(bucket.cost)}`
                    : 'Select a time bucket to inspect'}
                </span></div>
                <Segmented label="Chart metric" options={chartOptions} value={chart} onChange={(value) => setChart(value as typeof chart)} />
              </div>
              <div className="home-chart" aria-label="Throughput buckets">
                <div className="home-chart-axis home-numbers home-muted" aria-hidden="true">
                  {Array.from(new Set([max, Math.round(max * 2 / 3), Math.round(max / 3), 0])).map((value) => <span key={value}>{number(value)}</span>)}
                </div>
                <div className="home-chart-bars">
                  {data.throughput.map((item, i) => <button className="home-bar" key={item.at} type="button"
                    title={date(item.at)} aria-label={`${date(item.at)}, ${count(item[chart] ?? 0, chart === 'issues_done' ? 'job' : 'token')}`}
                    data-muted={chartIndex !== undefined && chartIndex !== i}
                    onFocus={() => setChartIndex(i)} onBlur={() => setChartIndex(undefined)}
                    onMouseEnter={() => setChartIndex(i)} onMouseLeave={() => setChartIndex(undefined)}
                    onClick={() => {
                      const until = data.throughput[i + 1]?.at;
                      onHistory({ label: `${chart === 'issues_done' ? 'Jobs' : 'Runs'} on ${date(item.at)}`,
                        source: chart === 'issues_done' ? 'activity' : undefined, search: new URLSearchParams({
                          ...(chart === 'issues_done' && { action: 'issue.state_changed', to: 'done' }),
                          ...(item.at && { from: new Date(Math.max(new Date(item.at).getTime(), new Date(data.throughputFrom || from(range)).getTime())).toISOString() }),
                          ...(until && { until }),
                        }).toString() });
                    }}>
                    <span style={{ height: `${(item[chart] ?? 0) / max * 100}%` }} />
                  </button>)}
                </div>
                <div className="home-chart-labels home-muted" aria-hidden="true">
                  {data.throughput.map((item, i) => <span key={item.at} data-active={i === chartIndex}>
                    {data.throughput.length < 13 || i % 4 === 0 ? bucketLabel(item.at, range) : ''}
                  </span>)}
                </div>
              </div>
            </section>
            <section className="home-card home-table-card" id="agent-performance" tabIndex={-1}>
              <header className="home-section-heading home-table-heading">
                <h2>Performance by agent</h2>
                <Segmented label="Performance time range" options={[...ranges]} value={range}
                  onChange={(value) => { setChartIndex(undefined); setRange(value as Range); }} />
              </header>
              <div className="home-table-scroll">
                <table className="home-table home-agent-table">
                  <thead><tr>
                    <th scope="col" aria-sort={sort.key === 'name' ? sort.ascending ? 'ascending' : 'descending' : 'none'}>
                      <Button size="sm" variant="ghost" trailing="chevronDown" onClick={() => setSortKey('name')}>Agent</Button>
                    </th>
                    <th scope="col">Engine</th>
                    <th scope="col" className="home-align-end" aria-sort={sort.key === 'issues' ? sort.ascending ? 'ascending' : 'descending' : 'none'}>
                      <Button size="sm" variant="ghost" trailing="chevronDown" onClick={() => setSortKey('issues')}>Jobs</Button>
                    </th>
                    <th scope="col" className="home-align-end">Success</th>
                    <th scope="col" className="home-align-end">Turn p95</th>
                    <th scope="col" className="home-align-end">Waited on you</th>
                    <th scope="col" className="home-align-end" aria-sort={sort.key === 'errors' ? sort.ascending ? 'ascending' : 'descending' : 'none'}>
                      <Button size="sm" variant="ghost" trailing="chevronDown" onClick={() => setSortKey('errors')}>Errors</Button>
                    </th>
                    <th scope="col">Health</th>
                  </tr></thead>
                  <tbody>{metrics.length === 0 && <tr><td colSpan={8} className="home-empty">No agent runs.</td></tr>}
                    {metrics.map((item) => {
                      const agent = agentFor(item.agent_id);
                      const health = item.health === 'ok' ? 'Healthy' : item.health === 'degraded' ? 'Degraded' : 'Idle';
                      return <tr key={item.agent_id}>
                        <td><div className="home-agent-cell">
                          <button type="button" className="home-plain home-agent-name" onClick={() => metricHistory(`${item.name} runs`, { agent_id: item.agent_id || '' })}>
                            <span className="home-badge" data-tone={badgeTone(item.agent_id || item.name || '')} aria-hidden>{initial(item.name, 'A')}</span>
                            <span>{item.name || 'Agent'}</span>
                          </button>
                          {item.agent_id && <IconButton icon="settings" label={`Edit ${item.name} budget`}
                            onClick={() => onBudget({ scope: 'agent', scope_id: item.agent_id!, name: item.name || 'Agent' })} />}
                        </div></td>
                        <td>{engineFor(agent) || '—'}</td>
                        <td className="home-numbers home-align-end">{number(item.issues)}</td>
                        <td className="home-numbers home-align-end">{item.success == null ? '—' : `${Math.round(item.success * 100)}%`}</td>
                        <td className="home-numbers home-align-end">{item.turn_p95_ms == null ? '—' : `${number(item.turn_p95_ms)} ms`}</td>
                        <td className="home-numbers home-align-end">{item.waited_ms == null ? '—' : `${number(item.waited_ms)} ms`}</td>
                        <td className="home-numbers home-align-end">{number(item.errors)}</td>
                        <td><Status state={statusTone(health)}>{health}</Status></td>
                      </tr>;
                    })}</tbody>
                </table>
              </div>
            </section>
          </div>

          <div className="home-stack">
            <section className="home-card">
              <div className="home-section-heading home-space-heading">
                <h2>Spaces <span className="home-muted">· {data.spaces.length}</span></h2>
                <div className="home-actions">
                  {spaceFilter && <Button size="sm" variant="ghost" onClick={() => setSpaceFilter(undefined)}>Clear filter</Button>}
                  <Button size="sm" variant="ghost" icon="plus" className="home-link" onClick={() => onAddSpace(selectedSpace?.id || data.spaces[0]?.id)}>
                    {data.spaces.length ? 'Connect repo' : 'Add space'}
                  </Button>
                </div>
              </div>
              {!data.spaces.length && <p className="home-empty">No spaces yet.</p>}
              {data.spaces.map((space) => {
                const id = space.id;
                if (!id) return null;
                const tree = trees.find((item) => item.space?.id === id);
                const repos = tree?.repos || [];
                const chats = (tree?.loose_sessions?.length || 0) + repos.reduce((sum, repo) =>
                  sum + (repo.worktrees || []).reduce((count, worktree) => count + (worktree.sessions?.length || 0), 0), 0);
                const active = activeAgents.some((agent) => agent.space_ids?.includes(id));
                const limit = space.budget_monthly_usd;
                return <div className="home-space" key={id} data-filtered={spaceFilter === id}>
                  <button type="button" className="home-space-name home-plain" aria-pressed={spaceFilter === id}
                    title={spaceFilter === id ? `Clear ${space.name} filter` : `Filter activity by ${space.name}`}
                    onClick={() => setSpaceFilter(spaceFilter === id ? undefined : id)}>
                    <span className="home-space-mark home-badge" data-tone={badgeTone(id)} data-emblem={space.color} aria-hidden>{initial(space.name, 'S')}</span>
                    <span className="home-space-detail">
                      <span><strong>{space.name}</strong> <small data-active={active}>{active ? 'Active' : 'Idle'}</small></span>
                      <small className="home-muted">{count(repos.length, 'repo')} · {count(chats, 'chat')}</small>
                    </span>
                  </button>
                  <div className="home-space-spend">
                    <button type="button" className="home-plain home-numbers" title={`View ${space.name} monthly runs`}
                      onClick={() => onHistory({ label: `${space.name} monthly runs`, search: monthlySearch(id) })}>
                      {usd(space.spend?.month?.cost)}<span className="home-muted">{limit == null ? ' · no cap' : `/${usd(limit)}`}</span>
                    </button>
                    {limit != null && <Meter className="home-mini-meter" label={`${space.name} USD budget`}
                      value={Number(limit) === 0 ? 1 : space.spend?.month?.cost ?? 0} max={Number(limit) || 1} />}
                  </div>
                  <div className="home-actions home-space-actions">
                    <IconButton icon="settings" label={`Edit ${space.name} budget`}
                      onClick={() => onBudget({ scope: 'space', scope_id: id, name: space.name || 'Space' })} />
                    <IconButton icon="plus" label={`New session in ${space.name}`} onClick={() => onNewSession(id)} />
                    <IconButton icon="arrowUp" label={`Open ${space.name} in workbench`} onClick={() => onOpenSpace(id)} />
                  </div>
                </div>;
              })}
            </section>
            <section className="home-card" aria-label="MCP and skills">
              <div className="home-section-heading">
                <Segmented label="Workspace tools" value={dock} onChange={(value) => setDock(value as typeof dock)} options={[
                  { value: 'mcp', label: data.servers ? `MCP ${connected}/${data.servers.length}` : 'MCP', icon: 'plug' },
                  { value: 'skills', label: data.skills ? `Skills ${activeSkills}/${data.skills.length}` : 'Skills', icon: 'sparkle' },
                ]} />
              </div>
              {dock === 'mcp' ? data.servers?.length ? data.servers.map((server) =>
                <div className="home-tool" key={server.id}><div><strong>{server.name}</strong> <small className="home-muted">{server.status}</small>
                  <div className="home-muted">{server.tools?.slice(0, 3).join(' · ')}</div></div></div>)
                : <p className="home-empty">{data.servers ? 'No MCP servers.' : 'MCP status unavailable on this node.'}</p>
                : data.skills?.length ? data.skills.map((skill) => <div className="home-tool" key={skill.slug}>
                  <strong>{skill.name || skill.slug}</strong><Status state={skill.enabled ? 'done' : 'queued'}>{skill.enabled ? 'Enabled' : 'Paused'}</Status></div>)
                  : <p className="home-empty">{data.skills ? 'No skills.' : 'Skills unavailable on this node.'}</p>}
            </section>
          </div>
        </div>

        <section className="home-card home-table-card home-recent">
          <header className="home-section-heading home-table-heading">
            <div className="home-actions"><h2>Recent agent activities</h2>
              {selectedSpace && <IconButton icon="x" label={`Clear ${selectedSpace.name} filter`} onClick={() => setSpaceFilter(undefined)} />}</div>
            <div className="home-actions">
              <Field label="Search activities" className="home-search" icon="search" value={search}
                onChange={(event: React.ChangeEvent<HTMLInputElement>) => setSearch(event.target.value)} placeholder="Search runs, spaces…" />
              <Segmented label="Filter activities" value={activityFilter} options={activityFilters} onChange={setActivityFilter} />
            </div>
          </header>
          <div className="home-table-scroll">
            <table className="home-table">
              <thead><tr><th scope="col">Run ID</th><th scope="col">Activity</th><th scope="col">Owner</th>
                <th scope="col" className="home-align-end">Cost</th><th scope="col">Status</th><th scope="col" className="home-align-end">Time</th></tr></thead>
              <tbody>
                {matches.length === 0 && <tr><td className="home-empty" colSpan={6}>No matching agent activities.</td></tr>}
                {matches.map((row) => <tr key={row.id}>
                  <td className="home-numbers home-muted">{row.code || '—'}</td>
                  <td><button type="button" className="home-plain" onClick={() => onHistory(row.detail)}>{row.title}</button>
                    {row.space && <div className="home-activity-space home-muted"><Icon name="folder" size={13} />
                      {data.spaces.find((space) => space.id === row.space)?.name}</div>}</td>
                  <td>{row.agent ? <span className="home-agent-name">
                    <span className="home-badge" data-tone={badgeTone(row.agent.id || row.owner)} aria-hidden>{initial(row.owner, 'A')}</span>
                    <span>{row.owner}</span>
                  </span> : row.owner}</td>
                  <td className="home-numbers home-align-end">{usd(row.cost)} {row.tokens != null && <span className="home-muted">({number(row.tokens)})</span>}</td>
                  <td>{row.status === 'Change' ? row.status : <Status state={statusTone(row.status)}>{row.status}</Status>}</td>
                  <td className="home-numbers home-muted home-align-end">{date(row.at)}</td>
                </tr>)}
              </tbody>
            </table>
          </div>
        </section>
      </>}
    </div>
  </section>;
}

export function HistoryPanel({ api, target, refresh }: { api: Client; target: HistoryTarget; refresh: number }) {
  const [runs, setRuns] = useState<Run[]>([]);
  const [activity, setActivity] = useState<Activity[]>([]);
  const [error, setError] = useState('');
  useEffect(() => {
    let active = true;
    if (target.run || target.activity) return;
    const search = new URLSearchParams(target.search);
    search.set('limit', '200');
    const load = target.source === 'activity'
      ? api.request<Page<Activity>>(`/activity?${search}&latest=true`).then(({ data }) => { if (active) setActivity(data.items?.slice().reverse() || []); })
      : api.request<Page<Run>>(`/runs?${search}`).then(({ data }) => { if (active) setRuns(data.items || []); });
    load.then(() => { if (active) setError(''); }).catch((error) => { if (active) setError(errorText(error)); });
    return () => { active = false; };
  }, [api, refresh, target]);
  if (target.activity) return <article className="home-history-row">
    <strong>{actionName(target.activity.action)}</strong>
    <small>{target.activity.actor} · {date(target.activity.at)}</small>
  </article>;
  if (target.source === 'activity') return <div aria-label="Activity history">
    {error && <p role="alert">{error}</p>}
    {!activity.length && !error && <p>No activity in this range.</p>}
    {activity.map((item) => <article className="home-history-row" key={item.id}>
      <strong>{actionName(item.action)}</strong><small>{item.actor} · {date(item.at)}</small>
    </article>)}
  </div>;
  return <div aria-label="Recorded runs">
    {error && <p role="alert">{error}</p>}
    {!target.run && runs.length === 200 && <p>Showing the 200 most recent runs.</p>}
    {!target.run && runs.length === 0 && !error && <p>No runs in this range.</p>}
    {(target.run ? [target.run] : runs).map((run) => <article className="home-history-row" key={run.id}>
      <div className="home-actions"><strong className="home-numbers">{runCode(run)}</strong>
        <Status state={statusTone(runStatus(run))}>{runStatus(run)}</Status></div>
      <small>{date(run.created_at)} · {usd(run.cost)} · {number(run.usage?.total_tokens)} tokens</small>
      <small>{run.engine} {run.stop_reason && `· ${run.stop_reason}`}</small>
    </article>)}
  </div>;
}

export function SessionHistoryPanel({ sessions, agents, engines, activeSession, activeSpaceId, onOpen }: {
  sessions: Schema['SessionSummary'][];
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  activeSession?: Schema['SessionSummary'];
  activeSpaceId?: string;
  onOpen: (session: Schema['SessionSummary']) => void;
}) {
  const [scope, setScope] = useState<'worktree' | 'space' | 'all'>('space');
  const [query, setQuery] = useState('');
  const q = query.trim().toLowerCase();
  const closed = sessions.filter((session) => session.in_history);
  const scoped = closed.filter((session) => {
    if (scope === 'worktree') {
      return Boolean(activeSession?.worktree_id && session.worktree_id === activeSession.worktree_id);
    }
    if (scope === 'space') {
      return !activeSpaceId || session.space_id === activeSpaceId;
    }
    return true;
  }).filter((session) => !q || (session.title || '').toLowerCase().includes(q) || (session.snippet || '').toLowerCase().includes(q))
    .sort((a, b) => (b.last_message_at || b.updated_at || '').localeCompare(a.last_message_at || a.updated_at || ''));

  return <div className="space-y-3" aria-label="Session history">
    <Segmented label="History scope" value={scope} onChange={(value) => setScope(value as typeof scope)} options={[
      { value: 'worktree', label: 'Worktree' },
      { value: 'space', label: 'Space' },
      { value: 'all', label: 'All' },
    ]} />
    <Field label="Search past sessions" icon="search" value={query} placeholder="Search past sessions…"
      onChange={(event: React.ChangeEvent<HTMLInputElement>) => setQuery(event.target.value)} />
    <p className="text-label text-[var(--muted)]">{scoped.length} {scoped.length === 1 ? 'session' : 'sessions'}</p>
    {scoped.length === 0 ? <p className="text-body-sm text-[var(--muted)]">No closed sessions in this scope.</p> : (
      <div className="space-y-2">
        {scoped.map((session) => {
          const agent = agents.find((item) => item.id === session.lead_agent_id);
          const agentName = agentDisplayName(agent, engines) || 'Agent';
          const engine = engines.find((item) => item.id === agent?.engine_id)?.name;
          return <button key={session.id} type="button" className="home-history-row w-full text-left"
            onClick={() => onOpen(session)}>
            <strong className="block truncate">{session.title || 'Session'}</strong>
            <small className="block truncate">{session.snippet || 'Session started.'}</small>
            <small className="block">{agentName}{engine ? ` · ${engine}` : ''} · {session.messages ?? 0} msgs · {date(session.last_message_at || session.updated_at)}</small>
          </button>;
        })}
      </div>
    )}
  </div>;
}
