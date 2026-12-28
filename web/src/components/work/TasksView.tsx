import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { ChevronRight, ListTodo, Plus, Repeat } from 'lucide-react';
import { Button, Combobox, Segmented, Select, Status, Switch } from 'virtual:legos-design-system';
import { type Tree } from '../app/WorkspaceSidebar';
import { AgentIcon } from '../agents/AgentIcon';
import { EmptyState } from '../ui/SettingsControls';
import { NewTask, agentOptions, agentsOf, firstAgent, placeId, placeOptions, reposOf, writeTask } from './NewTask';
import { errorText, type Client, type Page, type Schema } from '../../lib/client';
import { detail, type Goal } from '../../lib/goals';
import { whenOf, type Job, type Task } from '../../lib/tasks';
import './tasks.css';

type Group = 'all' | 'todo' | 'scheduled' | 'running' | 'done';
type Routine = Schema['Routine'];
type Issue = Schema['Issue'];
const GROUPS = [{ id: 'todo', label: 'To do' }, { id: 'scheduled', label: 'Scheduled' }, { id: 'running', label: 'Running' }, { id: 'done', label: 'Done' }] as const;
const groupOf = (task: Task): Group => task.column === 'planned' ? 'todo' : task.column === 'done' ? 'done' : 'running';

/** Everything there is to do, started or not. Work Items shows only what was started. */
export function TasksView({ api, tasks, trees, agents, sessions, refresh, onOpen, onStart, onGoal, onHandoff, onError }: {
  api: Client; tasks: Task[]; trees: Tree[]; agents: Schema['Agent'][]; sessions: Schema['SessionSummary'][]; refresh: number;
  onOpen: (task: Task, jobId?: string) => void; onStart: (task: Task) => Promise<void>; onGoal: (goal: Goal) => void; onHandoff: (handoff: Schema['Handoff']) => void; onError: (message: string) => void;
}) {
  const [group, setGroup] = useState<Group>('all');
  const [spaceId, setSpaceId] = useState('all');
  const [line, setLine] = useState('');
  const [lineAgent, setLineAgent] = useState('');
  const [linePlace, setLinePlace] = useState('');
  const [drawer, setDrawer] = useState(false);
  const [busy, setBusy] = useState<string>();
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [routines, setRoutines] = useState<Routine[]>([]);
  const spaceIds = trees.flatMap(({ space }) => space?.id || []).join(',');
  const loadRoutines = useCallback(async () => {
    const pages = await Promise.all(spaceIds.split(',').filter(Boolean).map((id) => api.request<Page<Routine>>(`/spaces/${id}/routines`)));
    setRoutines(pages.flatMap(({ data }) => data.items || []));
  }, [api, spaceIds]);
  useEffect(() => { void loadRoutines().catch((error) => onError(errorText(error))); }, [loadRoutines, refresh, onError]);

  const spaceName = (id?: string) => trees.find(({ space }) => space?.id === id)?.space?.name || 'No space';
  const agentOf = (id?: string) => agents.find((agent) => agent.id === id);
  const here = (id?: string) => spaceId === 'all' || id === spaceId;
  const shown = tasks.filter((task) => here(task.spaceId));
  const planned = routines.filter((routine) => here(routine.space_id));
  const count = (id: Group) => id === 'scheduled' ? planned.length : shown.filter((task) => id === 'all' || groupOf(task) === id).length + (id === 'all' ? planned.length : 0);
  const target = trees.find(({ space }) => space?.id === spaceId) || trees[0];
  const places = placeOptions(trees);
  // The line takes the space that is shown, until another place is chosen.
  const place = places.some(({ id }) => id === linePlace) ? linePlace : placeId(target?.space?.id, reposOf(target)[0]?.id);
  const [placeSpace, placeRepo] = place.split('/');
  const placeTree = trees.find(({ space }) => space?.id === placeSpace);
  const helpers = agentsOf(placeTree, agents);
  const helper = helpers.find(({ id }) => id === lineAgent) || firstAgent(placeTree, agents);

  async function run(id: string, work: () => Promise<unknown>) {
    setBusy(id);
    try { await work(); } catch (error) { onError(errorText(error)); } finally { setBusy(undefined); }
  }
  function add(event: FormEvent) {
    event.preventDefault();
    const title = line.trim();
    if (!title || busy) return;
    if (!placeTree || !helper?.id) { onError('Add an agent to this space first.'); return; }
    void run('add', async () => {
      onGoal(await writeTask(api, placeTree, { title, agentId: helper.id!, repo: placeRepo || undefined }));
      setLine('');
    });
  }
  const assign = (task: Task, jobId: string, agentId: string) => run(task.id, async () => {
    if (task.handoff) { onHandoff((await api.request<Schema['Handoff']>(`/handoffs/${task.id}`, 'PATCH', { agent_id: agentId })).data); return; }
    await change(task, (issue) => issue.id === jobId ? { ...issue, agent_id: agentId } : issue);
  });
  async function change(task: Task, edit: (issue: Issue) => Issue, more: { space_id?: string; type?: Goal['type']; checks?: Goal['checks'] } = {}) {
    const { data, etag } = await api.request<Goal>(`/goals/${task.id}`);
    const plan = { title: data.title, checks: data.checks || [], limits: data.limits, issues: (data.issues || []).map(edit), ...more };
    onGoal((await api.request<Goal>(`/goals/${task.id}`, 'PATCH', plan, etag ? { 'If-Match': etag } : undefined)).data);
  }
  const move = (task: Task, to: string) => run(task.id, async () => {
    const [space, repo] = to.split('/');
    const tree = trees.find((item) => item.space?.id === space);
    const [job] = task.jobs;
    const agentId = agentsOf(tree, agents).some(({ id }) => id === job.agentId) ? job.agentId : firstAgent(tree, agents)?.id;
    if (!agentId) throw new Error('Add an agent to this space first.');
    await change(task, (issue) => ({ ...issue, agent_id: agentId, source_id: repo || undefined, kind: repo ? 'edit' : 'read' }), {
      space_id: space,
      ...(Boolean(repo) !== (job.kind === 'edit') ? { type: repo ? 'code' as const : 'research' as const } : {}),
      // A command needs files to run on.
      ...(repo ? {} : { checks: task.goal?.checks?.filter(({ kind }) => kind === 'review') || [] }),
    });
  });
  const toggle = (routine: Routine, enabled: boolean) => run(routine.id!, async () => {
    const { etag } = await api.request<Routine>(`/routines/${routine.id}`);
    await api.request(`/routines/${routine.id}`, 'PATCH', { enabled }, etag ? { 'If-Match': etag } : undefined);
    await loadRoutines();
  });

  const row = (task: Task) => {
    const [job] = task.jobs;
    const big = task.jobs.length > 1;
    const unfolded = open.has(task.id);
    const from = sessions.find((session) => session.id === task.sessionId)?.title;
    const members = agentsOf(trees.find(({ space }) => space?.id === task.spaceId), agents);
    // An agent does not hand work to itself, and an agent that is yet to be made is part of the offer.
    const editable = task.column === 'planned' && task.handoff?.agent.placement !== 'new';
    const choices = members.filter(({ id }) => id !== task.handoff?.from_agent_id);
    const picker = (item: Job) => <Combobox label={`Agent of ${item.title}`} value={item.agentId || ''} disabled={Boolean(busy)} onChange={(id) => void assign(task, item.id, id)} options={agentOptions(choices)} />;
    const source = task.goal?.issues?.find(({ source_id }) => source_id)?.source_id || undefined;
    const at = placeId(task.spaceId, source);
    // A task from a chat stays in the space of that chat.
    const movable = task.column === 'planned' && task.goal && !big ? places.filter(({ id }) => task.goal?.origin?.by === 'user' || id.startsWith(`${task.spaceId}/`)) : [];
    const people = [...new Set(task.jobs.flatMap(({ agentId }) => agentId || []))].flatMap((id) => agentOf(id) || []);
    return <li key={task.id}>
      <div className="task-row">
        {big ? <button type="button" className="icon-button task-fold" aria-expanded={unfolded} aria-label={`Jobs of ${task.title}`}
          onClick={() => setOpen((old) => { const next = new Set(old); if (!next.delete(task.id)) next.add(task.id); return next; })}><ChevronRight size={14} aria-hidden /></button> : <span />}
        <button type="button" className="task-name" onClick={() => onOpen(task)}><strong>{task.title}</strong>
          <small>{[from || (task.goal?.origin && 'by' in task.goal.origin ? 'Written by you' : task.handoff ? 'Handed off' : 'From a chat'), big && `${task.jobs.length} jobs`, task.goal && detail(task.goal)].filter(Boolean).join(' · ')}</small></button>
        <span className="task-who">{editable && !big ? picker(job)
          : <span title={task.column !== 'planned' && task.column !== 'done' ? 'The agent is fixed once the task started' : undefined}>{people.length ? <>{people.slice(0, 4).map((agent) => <AgentIcon key={agent.id} agent={agent} size="xs" />)}{people.length === 1 && people[0].name}</> : job?.agentName}</span>}</span>
        <span className="task-space">{movable.length > 1 ? <Combobox label={`Space and repository of ${task.title}`} value={at} disabled={Boolean(busy)} onChange={(to) => void move(task, to)} options={movable} />
          : <span>{places.find(({ id }) => id === at)?.text || spaceName(task.spaceId)}</span>}</span>
        <span className="task-end">{task.column === 'planned'
          ? <Button size="sm" icon="play" busy={busy === task.id} disabled={Boolean(busy)} onClick={() => void run(task.id, () => onStart(task))}>Start</Button>
          : <Status state={task.state}>{task.label}</Status>}</span>
      </div>
      {big && unfolded && <ul className="task-jobs">{task.jobs.map((item) => <li key={item.id} className="task-row">
        <span />
        <button type="button" className="task-name" onClick={() => onOpen(task, item.id)}>{item.title}</button>
        <span className="task-who">{editable ? picker(item) : <span>{agentOf(item.agentId) && <AgentIcon agent={agentOf(item.agentId)!} size="xs" />}{agentOf(item.agentId)?.name}</span>}</span><span className="task-space" />
        <span className="task-end">{task.column === 'planned' ? null : <Status state={item.state}>{item.label}</Status>}</span>
      </li>)}</ul>}
    </li>;
  };

  return <main className="tasks" aria-label="Tasks">
    <header>
      <div><h1>Tasks</h1><p>Everything there is to do, started or not.</p></div>
      <Button variant="accent" icon="plus" onClick={() => setDrawer(true)} disabled={!trees.length}>New task</Button>
    </header>
    <div className="task-tools">
      <Segmented label="Show" value={group} onChange={(value) => setGroup(value as Group)}
        options={[{ value: 'all', label: `All ${count('all')}` }, ...GROUPS.map(({ id, label }) => ({ value: id, label: `${label} ${count(id)}` }))]} />
      {trees.length > 1 && <Select label="Space" value={spaceId} onChange={setSpaceId}
        options={[{ id: 'all', label: 'All spaces' }, ...trees.flatMap(({ space }) => space?.id ? [{ id: space.id, label: space.name || 'Space' }] : [])]} />}
    </div>
    {target && <form className="task-add" onSubmit={add}>
      <Plus size={16} aria-hidden />
      <input data-ds-raw="one line that adds to the list below" type="text" aria-label="Add a task" placeholder="Add a task" value={line} disabled={busy === 'add'} onChange={(event) => setLine(event.target.value)} />
      <Combobox label="Agent of the new task" value={helper?.id || ''} onChange={setLineAgent} placeholder="No agent" options={agentOptions(helpers)} />
      <Combobox label="Space and repository of the new task" value={place} onChange={setLinePlace} options={places} />
      <Button type="submit" size="sm" icon="plus" busy={busy === 'add'} disabled={!line.trim() || Boolean(busy)}>Add</Button>
    </form>}
    {GROUPS.filter(({ id }) => group === 'all' || group === id).map(({ id, label }) => {
      const list = shown.filter((task) => groupOf(task) === id).reverse();
      if (!count(id) && group === 'all') return null;
      return <section key={id} aria-label={label}>
        <h2>{label}<span>{count(id)}</span></h2>
        {!count(id) && <p className="text-body-sm text-[var(--muted)]">Nothing here.</p>}
        <ul>{id === 'scheduled' ? planned.map((routine) => <li key={routine.id} className="task-row">
          <Repeat size={14} aria-hidden />
          <span className="task-name"><strong>{routine.title}</strong><small>{whenOf(routine.cron)}</small></span>
          <span className="task-who"><span>{agentOf(routine.agent_id) && <AgentIcon agent={agentOf(routine.agent_id)!} size="xs" />}{agentOf(routine.agent_id)?.name}</span></span>
          <span className="task-space"><span>{spaceName(routine.space_id)}</span></span>
          <span className="task-end"><Switch checked={routine.enabled !== false} label={`Run ${routine.title}`} disabled={Boolean(busy)} onChange={(enabled) => void toggle(routine, enabled)} /></span>
        </li>) : list.map(row)}</ul>
      </section>;
    })}
    {!tasks.length && !routines.length && <EmptyState icon={ListTodo} title="No tasks yet" detail="Ask an agent in a chat, or write one here." />}
    {drawer && <NewTask api={api} trees={trees} agents={agents} defaultSpaceId={target?.space?.id} onClose={() => setDrawer(false)}
      onAdded={async (goal, start) => {
        if (goal) onGoal(goal); else await loadRoutines();
        if (goal && start) await api.request<Goal>(`/goals/${goal.id}/start`, 'POST').then(({ data }) => onGoal(data));
      }} />}
  </main>;
}
