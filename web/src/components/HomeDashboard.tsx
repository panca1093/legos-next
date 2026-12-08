import { useEffect, useState, type ReactNode } from 'react';
import { AlertCircle, ArrowUpRight, FolderGit2, Minus, Network, Plug, Plus, Search, SlidersHorizontal, Sparkles, X } from 'lucide-react';
import { ApiError, errorText, type Client, type Page, type Schema } from '../lib/client';
import type { operations } from '../lib/schema';
import { AgentIcon } from './AgentIcon';
import { SpendMeter, usd, workspaceBudget, type BudgetTarget } from './BudgetEditor';

type Summary = operations['getMetricsSummary']['responses'][200]['content']['application/json'];
type ThroughputSnapshot = operations['getThroughput']['responses'][200]['content']['application/json'];
type Throughput = NonNullable<ThroughputSnapshot['items']>;
type AgentMetrics = NonNullable<operations['getAgentMetrics']['responses'][200]['content']['application/json']['items']>;
type Run = Schema['Run'];
type Activity = Schema['ActivityRow'];
type Detail = { label: string; search?: string; source?: 'activity'; run?: Run; activity?: Activity };
export type HistoryTarget = Detail;

const CAP_PRESETS = [250, 500, 800, 1200];
const ranges = [['7d', '7 days'], ['24h', '24 hours'], ['1h', '1 hour']] as const;
type Range = typeof ranges[number][0];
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
  if (run.state === 'running') return 'In progress';
  if (run.state === 'queued') return 'Queued';
  return 'Completed';
}

function useHomeData(api: Client, refresh: number, range: Range) {
  const [data, setData] = useState<{
    settings: Schema['WorkspaceSettings']; etag: string | null; spaces: Schema['Space'][];
    summary: Summary; metrics: AgentMetrics; throughput: Throughput; throughputFrom?: string; runs: Run[]; activity: Activity[];
    packets?: Schema['Packet'][]; servers?: Schema['McpServer'][]; skills?: Schema['SkillVersion'][];
  }>();
  const [error, setError] = useState('');
  useEffect(() => {
    let live = true;
    function get<T>(path: string) { return api.request<T>(path); }
    function optional<T>(path: string) {
      return get<Page<T>>(path).then(({ data }) => data.items || []).catch((error: unknown) => {
        if (error instanceof ApiError && [404, 405, 501].includes(error.status)) return undefined;
        throw error;
      });
    }
    Promise.all([
      get<Schema['WorkspaceSettings']>('/workspace/settings'), get<Page<Schema['Space']>>('/spaces'),
      get<Summary>(`/metrics/summary?range=${range}`),
      get<{ items?: AgentMetrics }>(`/metrics/agents?range=${range}`),
      get<ThroughputSnapshot>(`/metrics/throughput?range=${range}&bucket=${range === '7d' ? 'day' : 'hour'}`),
      get<Page<Run>>('/runs'), get<Page<Activity>>('/activity?latest=true'),
      optional<Schema['Packet']>('/packets'), optional<Schema['McpServer']>('/mcp-servers'), optional<Schema['SkillVersion']>('/skills'),
    ]).then(([settings, spaces, summary, metrics, throughput, runs, activity, packets, servers, skills]) => {
      if (!live) return;
      setError('');
      setData({ settings: settings.data, etag: settings.etag, spaces: spaces.data.items || [], summary: summary.data,
        metrics: metrics.data.items || [], throughput: throughput.data.items || [], throughputFrom: throughput.data.from, runs: runs.data.items || [],
        activity: activity.data.items || [], packets, servers, skills });
    }).catch((error) => { if (live) setError(errorText(error)); });
    return () => { live = false; };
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

export function HomeDashboard({ api, refresh, agents, needs, onNeeds, onAddSpace, onNewSession, onBudget, onHistory, onReload }: {
  api: Client; refresh: number; agents: Schema['Agent'][]; needs: number;
  onNeeds: () => void; onAddSpace: () => void; onNewSession: (spaceId?: string) => void;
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
  const [activityFilter, setActivityFilter] = useState<'All' | 'In progress' | 'Completed' | 'Changes'>('All');
  const [spaceFilter, setSpaceFilter] = useState<string>();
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
  const cap = data?.settings.monthly_spend_limit_usd;
  const tokenCap = data?.settings.token_budget;
  const usedTokens = month?.unpriced_tokens ?? 0;
  const remaining = tokenCap == null ? null : Math.max(0, tokenCap - usedTokens);
  const bucket = chartIndex === undefined ? undefined : data?.throughput[chartIndex];
  const max = Math.max(1, ...(data?.throughput.map((item) => item[chart] ?? 0) || []));
  const usdUsed = cap == null ? undefined : Number(cap) === 0 ? 100 : Math.round((month?.cost || 0) / Number(cap) * 100);
  const stepCap = (delta: number) => void setCap(Math.max(0, Number(cap ?? 0) + delta));
  const selectedSpace = data?.spaces.find((space) => space.id === spaceFilter);
  const periodSearch = new URLSearchParams({ from: data?.summary.from || from(range) });
  const spaceSearch = (space?: string) => new URLSearchParams(space ? { space_id: space } : {});
  const metricHistory = (label: string, extra: Record<string, string> = {}) => onHistory({
    label, search: new URLSearchParams({ ...Object.fromEntries(periodSearch), ...extra }).toString(),
  });
  const activityRows = (data?.activity || []).map((activity) => ({
    id: activity.id, code: '', title: actionName(activity.action), owner: activity.actor || 'Daemon',
    space: activity.space_id, at: activity.at, status: 'Change', cost: null, tokens: null,
    detail: { label: actionName(activity.action), activity } as Detail,
  }));
  const runRows = (data?.runs || []).map((run) => ({
    id: run.id, code: runCode(run), title: run.issue_id ? 'Issue turn' : run.chat_kind === 'goals_chat' ? 'Goals chat' : 'Chat turn',
    owner: agents.find((agent) => agent.id === run.agent_id)?.name || 'Agent', space: run.space_id,
    at: run.created_at, status: runStatus(run), cost: run.cost, tokens: run.usage?.total_tokens,
    detail: { label: `Run ${runCode(run)}`, run } as Detail,
  }));
  const matches = [...runRows, ...activityRows].sort((a, b) => (b.at || '').localeCompare(a.at || '')).filter((row) =>
    (!spaceFilter || row.space === spaceFilter)
    && (activityFilter === 'All' || row.status === activityFilter || (activityFilter === 'Changes' && row.status === 'Change'))
    && `${row.code} ${row.title} ${row.owner} ${data?.spaces.find((item) => item.id === row.space)?.name || ''}`.toLowerCase().includes(search.trim().toLowerCase()));

  return <section className="home-dashboard" aria-label="Home dashboard">
    <div className="home-content">
      <header className="home-header">
        <h1>Home</h1>
        <div className="home-actions">
          <button type="button" className="secondary-button" onClick={onAddSpace}><Plus size={14} aria-hidden /> Add space</button>
          <button type="button" className="primary-button" onClick={() => onNewSession()}><Plus size={14} aria-hidden /> New session</button>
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
              {cap != null && <SpendMeter label="Workspace USD budget" spent={month?.cost ?? 0} limit={Number(cap)} />}
              <div className="home-section-heading">
                <button type="button" className="home-link home-numbers" onClick={() => {
                  const start = month?.starts_at;
                  onHistory({ label: 'Monthly workspace spend', search: new URLSearchParams(start ? { from: start } : {}).toString() });
                }}><strong>{usd(month?.cost)}</strong> <span>{cap == null ? 'USD · no cap' : `/ ${usd(cap)} · ${usdUsed}%`}</span></button>
                <button type="button" className="home-link" onClick={() => setAdjust(!adjust)} aria-expanded={adjust}>
                  <SlidersHorizontal size={14} aria-hidden /> {adjust ? 'Done' : 'Adjust cap'}</button>
              </div>
            </div>
            {adjust && <div className="home-cap-editor">
              <div className="home-section-heading">
                <div className="home-actions">
                  {CAP_PRESETS.map((item) => <button key={item} type="button" className="secondary-button" disabled={saving}
                    aria-pressed={item === Number(cap)} onClick={() => void setCap(item)}>${number(item)}</button>)}
                </div>
                <div className="home-actions">
                  <button className="icon-button" type="button" disabled={saving || !cap} aria-label="Decrease monthly cap by 50 dollars" onClick={() => stepCap(-50)}><Minus size={14} aria-hidden /></button>
                  <button className="icon-button" type="button" disabled={saving} aria-label="Increase monthly cap by 50 dollars" onClick={() => stepCap(50)}><Plus size={14} aria-hidden /></button>
                </div>
              </div>
              {cap != null && Number(cap) >= 0 && Number(cap) <= 1500 && <input className="home-cap-slider" type="range" min="0" max="1500" step="50"
                aria-label="Monthly spend hard-stop limit" defaultValue={Number(cap)} key={String(cap)} disabled={saving}
                onPointerUp={(event) => { if (Number(event.currentTarget.value) !== Number(cap)) void setCap(Number(event.currentTarget.value)); }}
                onKeyUp={(event) => { if (Number(event.currentTarget.value) !== Number(cap)) void setCap(Number(event.currentTarget.value)); }} />}
              <div className="home-section-heading">
                <small className="home-muted">New turns pause at 100%</small>
                <button type="button" className="home-link" onClick={() => onBudget(workspaceBudget)}>Guardrails <ArrowUpRight size={14} aria-hidden /></button>
              </div>
            </div>}
          </section>
          <div className="home-tiles">
            <Tile label="Goals met" value={number(data.summary.goals_done)} detail={`${number(data.summary.runs)} runs in range`} icon={<ArrowUpRight size={14} aria-hidden />}
              tone="accent" onClick={() => onHistory({ label: 'Goals met', source: 'activity',
                search: new URLSearchParams({ from: data.summary.from || from(range), action: 'goal.accepted' }).toString() })} />
            <Tile label="Needs approval" value={number(needs)} detail={needs ? 'Open needs you' : 'Zero blockers'} icon={<AlertCircle size={14} aria-hidden />}
              tone={needs > 0 ? 'warn' : undefined} onClick={onNeeds} />
            <Tile label="A2A handoffs" value={number(data.packets?.length)} detail={data.packets ? 'Recorded handoffs' : 'Unavailable on this node'}
              icon={<Network size={14} aria-hidden />} />
            <Tile label="Active agents" value={number(activeAgents.length)} detail={`${number(agents.length)} agents`}
              onClick={() => document.getElementById('agent-performance')?.focus()} icon={<span className="home-agent-icons">{agents.slice(0, 4).map((agent) =>
                <AgentIcon key={agent.id} size="xs" agent={agent} />)}</span>} />
          </div>
        </div>

        <div className="home-grid home-details">
          <div className="home-stack">
            <section className="home-card">
              <div className="home-section-heading">
                <div className="home-chart-heading"><h2>Agent throughput</h2><p className="home-muted">{bucket ? `${date(bucket.at)} · ${number(bucket.issues_done)} jobs · ${number(bucket.tokens)} tokens · ${usd(bucket.cost)}` : 'Select a time bucket to see its runs'}</p></div>
                <div className="home-segmented" role="group" aria-label="Throughput measure">
                  <button type="button" aria-pressed={chart === 'issues_done'} onClick={() => setChart('issues_done')}>Jobs</button>
                  <button type="button" aria-pressed={chart === 'tokens'} onClick={() => setChart('tokens')}>Tokens</button>
                </div>
              </div>
              <div className="home-chart" aria-label="Throughput buckets">
                <div className="home-chart-axis home-numbers home-muted" aria-hidden="true">
                  <span>{number(max)}</span><span>{max > 1 ? number(Math.round(max / 2)) : ''}</span><span>0</span>
                </div>
                <div className="home-chart-plot">
                  <div className="home-chart-bars">
                    {data.throughput.map((item, i) => <button className="home-bar" key={item.at} type="button"
                      title={date(item.at)} aria-label={`${date(item.at)}, ${number(item[chart])} ${chart === 'issues_done' ? 'jobs' : 'tokens'}`}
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
                    {data.throughput.map((item, i) => <span key={item.at}>{data.throughput.length < 13 || i % 4 === 0 ? bucketLabel(item.at, range) : ''}</span>)}
                  </div>
                </div>
              </div>
            </section>
            <section className="home-card" id="agent-performance" tabIndex={-1}>
              <div className="home-section-heading">
                <h2>Performance by agent</h2>
                <div className="home-segmented" role="group" aria-label="Performance time range">{ranges.map(([key, label]) =>
                  <button key={key} type="button" aria-pressed={range === key} onClick={() => { setChartIndex(undefined); setRange(key); }}>{label}</button>)}</div>
              </div>
              <div className="home-performance">
                {([['First token p95', data.summary.ttft_p95_ms], ['Permission wait p95', data.summary.waited_p95_ms], ['Fanout p95', data.summary.fanout_p95_ms]] as const).map(([label, value]) =>
                  <button key={label} type="button" className="home-stat" onClick={() => metricHistory(label)}><span>{label}</span><strong>{value == null ? '—' : `${number(value)} ms`}</strong></button>)}
              </div>
              <div className="home-table-scroll">
                <table className="home-table">
                  <thead><tr><th scope="col">Agent</th><th scope="col">Runs</th><th scope="col">Success</th><th scope="col">Turn p95</th><th scope="col">Waited on you</th><th scope="col">Errors</th><th scope="col">Health</th><th scope="col">Monthly budget</th></tr></thead>
                  <tbody>{data.metrics.length === 0 && <tr><td colSpan={8} className="home-muted">No agent runs.</td></tr>}
                    {data.metrics.map((agent) => <tr key={agent.agent_id}>
                      <td><button type="button" className="home-link" onClick={() => metricHistory(`${agent.name} runs`, { agent_id: agent.agent_id || '' })}>{agent.name}</button></td>
                      <td>{number(agent.runs)}</td><td>{agent.success == null ? '—' : `${Math.round(agent.success * 100)}%`}</td>
                      <td>{agent.turn_p95_ms == null ? '—' : `${number(agent.turn_p95_ms)} ms`}</td>
                      <td>{agent.waited_ms == null ? '—' : `${number(agent.waited_ms)} ms`}</td><td>{number(agent.errors)}</td>
                      <td className="home-health" data-status={agent.health}>{agent.health === 'ok' ? 'Healthy' : agent.health === 'degraded' ? 'Degraded' : 'Idle'}</td>
                      <td>{agent.agent_id && <button type="button" className="home-link" aria-label={`Edit ${agent.name} budget`}
                        onClick={() => onBudget({ scope: 'agent', scope_id: agent.agent_id!, name: agent.name || 'Agent' })}>
                        {usd(agents.find((item) => item.id === agent.agent_id)?.budget_monthly_usd)} <SlidersHorizontal size={13} aria-hidden />
                      </button>}</td>
                    </tr>)}</tbody>
                </table>
              </div>
            </section>
          </div>

          <div className="home-stack">
            <section className="home-card">
              <div className="home-section-heading"><h2>Spaces</h2>
                <button type="button" className="home-link" onClick={onAddSpace}><Plus size={14} aria-hidden /> Add space</button></div>
              {!data.spaces.length && <p className="home-empty">No spaces yet.</p>}
              {data.spaces.flatMap((space) => space.id ? [space as typeof space & { id: string }] : []).map((space) => {
                const spend = space.spend?.month?.cost;
                const limit = space.budget_monthly_usd;
                return <div className="home-space" key={space.id}>
                  <span className="home-space-mark"><FolderGit2 size={14} aria-hidden /></span>
                  <div className="home-space-name">
                    <button type="button" className="home-link" onClick={() => setSpaceFilter(space.id)}>{space.name}</button>
                    <small className="home-muted">{`${number(agents.filter((agent) => agent.space_ids?.includes(space.id)).length)} agents`}</small>
                  </div>
                  <div className="home-space-spend">
                    <button type="button" className="home-link home-numbers" onClick={() => onHistory({ label: `${space.name} runs`, search: spaceSearch(space.id).toString() })}>
                      {usd(spend)} {limit == null ? '· no cap' : `/ ${usd(limit)}`}</button>
                    {limit != null && <SpendMeter label={`${space.name} USD budget`} spent={spend ?? 0} limit={Number(limit)} />}
                  </div>
                  <button type="button" className="icon-button" aria-label={`New session in ${space.name}`} onClick={() => onNewSession(space.id)}><Plus size={14} aria-hidden /></button>
                  <button type="button" className="icon-button" aria-label={`Edit ${space.name} budget`}
                    onClick={() => onBudget({ scope: 'space', scope_id: space.id, name: space.name || 'Space' })}><SlidersHorizontal size={14} aria-hidden /></button>
                </div>;
              })}
            </section>
            <section className="home-card">
              <div className="home-section-heading"><h2>MCP &amp; skills</h2>
                <div className="home-segmented" role="group" aria-label="Workspace tools">
                  <button type="button" aria-pressed={dock === 'mcp'} onClick={() => setDock('mcp')}><Plug size={13} aria-hidden /> MCP</button>
                  <button type="button" aria-pressed={dock === 'skills'} onClick={() => setDock('skills')}><Sparkles size={13} aria-hidden /> Skills</button>
                </div>
              </div>
              {dock === 'mcp' ? data.servers?.length ? data.servers.map((server) =>
                <div className="home-tool" key={server.id}><span>{server.name}</span><span className="home-muted">{server.status}</span></div>)
                : <p className="home-empty">{data.servers ? 'No MCP servers.' : 'MCP status unavailable on this node.'}</p>
                : data.skills?.length ? data.skills.map((skill) =>
                  <div className="home-tool" key={skill.slug}><span>{skill.name || skill.slug}</span></div>)
                  : <p className="home-empty">{data.skills ? 'No skills.' : 'Skills unavailable on this node.'}</p>}
            </section>
          </div>
        </div>

        <section className="home-card home-recent">
          <div className="home-section-heading">
            <div className="home-actions"><h2>Recent agent activities</h2>
              {selectedSpace && <button type="button" className="home-link" aria-label={`Clear ${selectedSpace.name} filter`} onClick={() => setSpaceFilter(undefined)}>
                {selectedSpace.name} <X size={14} aria-hidden /></button>}</div>
            <div className="home-actions">
              <label className="home-search"><Search size={14} aria-hidden /><input value={search} onChange={(event) => setSearch(event.target.value)} placeholder="Search runs, spaces…" aria-label="Search activities" /></label>
              <div className="home-segmented" role="group" aria-label="Filter activities">{(['All', 'In progress', 'Completed', 'Changes'] as const).map((filter) =>
                <button key={filter} type="button" aria-pressed={activityFilter === filter} onClick={() => setActivityFilter(filter)}>{filter}</button>)}</div>
            </div>
          </div>
          <div className="home-table-scroll">
            <table className="home-table">
              <thead><tr><th scope="col">Run ID</th><th scope="col">Activity</th><th scope="col">Owner</th><th scope="col">Cost</th><th scope="col">Status</th><th scope="col">Time</th></tr></thead>
              <tbody>
                {matches.length === 0 && <tr><td className="home-empty" colSpan={6}>No matching agent activities.</td></tr>}
                {matches.map((row) => <tr key={row.id}>
                  <td className="home-numbers">{row.code || '—'}</td>
                  <td><button type="button" className="home-link" onClick={() => onHistory(row.detail)}>{row.title}</button>
                    <div className="home-muted">{data.spaces.find((space) => space.id === row.space)?.name}</div></td>
                  <td>{row.owner}</td><td className="home-numbers">{usd(row.cost)} {row.tokens != null && <span className="home-muted">({number(row.tokens)})</span>}</td>
                  <td>{row.status}</td><td className="home-numbers">{date(row.at)}</td>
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
      <strong className="home-numbers">{runCode(run)} · {runStatus(run)}</strong>
      <small>{date(run.created_at)} · {usd(run.cost)} · {number(run.usage?.total_tokens)} tokens</small>
      <small>{run.engine} {run.stop_reason && `· ${run.stop_reason}`}</small>
    </article>)}
  </div>;
}
