import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { ChevronRight, Plus, Repeat } from 'lucide-react';
import { Button, Combobox, IconButton, Segmented, Select, Status, Switch } from 'virtual:legos-design-system';
import { type Tree } from '../app/WorkspaceSidebar';
import { AgentIcon } from '../agents/AgentIcon';
import { agentOptions, agentsOf, changeGoal, moveGoal, placeOf, placeOptions, writeTask, type Editing } from './TaskDrawer';
import { errorText, type Client, type Page, type Schema } from '../../lib/client';
import type { Goal } from '../../lib/goals';
import { whenOf, type Job, type Task } from '../../lib/tasks';
import './tasks.css';

type Group = 'all' | 'todo' | 'scheduled' | 'running' | 'done';
type Routine = Schema['Routine'];
const GROUPS = [{ id: 'todo', label: 'To do' }, { id: 'scheduled', label: 'Scheduled' }, { id: 'running', label: 'Running' }, { id: 'done', label: 'Done' }] as const;
const groupOf = (task: Task): Group => task.column === 'planned' ? 'todo' : task.column === 'done' ? 'done' : 'running';

/** Everything there is to do, started or not. Work Items shows only what was started. */
export function TasksView({ api, tasks, trees, agents, refresh, onOpen, onStart, onGoal, onHandoff, onNew, onEdit, onError }: {
  api: Client; tasks: Task[]; trees: Tree[]; agents: Schema['Agent'][]; refresh: number;
  onOpen: (task: Task, jobId?: string) => void; onStart: (task: Task) => Promise<void>; onGoal: (goal: Goal) => void; onHandoff: (handoff: Schema['Handoff']) => void;
  onNew: (spaceId?: string) => void; onEdit: (edit: Editing) => void; onError: (message: string) => void;
}) {
  const [group, setGroup] = useState<Group>('all');
  const [spaceId, setSpaceId] = useState('all');
  const [line, setLine] = useState('');
  const [lineAgent, setLineAgent] = useState('');
  const [linePlace, setLinePlace] = useState('');
  const field = useRef<HTMLInputElement>(null);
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
  const places = placeOptions(trees);
  const everybody = [...new Set(trees.flatMap((tree) => agentsOf(tree, agents)))];
  const shownSpace = spaceId === 'all' ? '' : spaceId;
  const treeOf = (id?: string) => trees.find(({ space }) => space?.id === id);
  /** The first space that an agent belongs to, for a task that has none yet. */
  const homeOf = (agentId: string) => trees.find(({ space }) => space?.agent_ids?.includes(agentId))?.space?.id || '';
  // The line takes the space that is shown; who and where may stay open.
  const [lineSpace = '', lineRepo = ''] = (linePlace || (shownSpace && `${shownSpace}/`)).split('/');

  async function run(id: string, work: () => Promise<unknown>) {
    setBusy(id);
    try { await work(); } catch (error) { onError(errorText(error)); } finally { setBusy(undefined); }
  }
  function add(event: FormEvent) {
    event.preventDefault();
    const title = line.trim();
    if (!title || busy) return;
    void run('add', async () => {
      onGoal(await writeTask(api, { title, space_id: lineSpace || (lineAgent && homeOf(lineAgent)), agentId: lineAgent, repo: lineRepo || undefined }));
      setLine('');
      setLineAgent('');
      setLinePlace('');
    }).then(() => field.current?.focus());
  }
  const assign = (task: Task, jobId: string, agentId: string) => run(task.id, async () => {
    if (task.handoff) onHandoff((await api.request<Schema['Handoff']>(`/handoffs/${task.id}`, 'PATCH', { agent_id: agentId })).data);
    else onGoal(await changeGoal(api, task, (issue) => issue.id === jobId ? { agent_id: agentId } : {}, task.spaceId ? {} : { space_id: homeOf(agentId) }));
  });
  const move = (task: Task, to: string) => run(task.id, async () => {
    if (task.handoff) onHandoff((await api.request<Schema['Handoff']>(`/handoffs/${task.id}`, 'PATCH', { source_id: to.split('/')[1] || null })).data);
    else onGoal(await moveGoal(api, task, to, trees, agents));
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
    // An agent that is yet to be made is part of the offer; an agent does not hand work to itself.
    const editable = task.column === 'planned' && task.handoff?.agent.placement !== 'new';
    const named = task.jobs.flatMap(({ agentId }) => agentOf(agentId) || []);
    const choices = [...new Set([...(task.spaceId ? agentsOf(treeOf(task.spaceId), agents) : everybody).filter(({ id }) => id !== task.handoff?.from_agent_id), ...named])];
    const picker = (item: Job) => <Combobox quiet label={`Agent of ${item.title}`} value={item.agentId || ''} placeholder="Assign" disabled={Boolean(busy)} onChange={(id) => void assign(task, item.id, id)} options={agentOptions(choices)} />;
    const at = placeOf(task);
    // A task from a chat stays in the space of that chat.
    const reach = places.filter(({ id }) => task.goal?.origin?.by === 'user' || id.startsWith(`${task.spaceId}/`));
    const people = [...new Set(task.jobs.flatMap(({ agentId }) => agentId || []))].flatMap((id) => agentOf(id) || []);
    return <li key={task.id}>
      <div className="task-row">
        {big ? <button type="button" className="icon-button task-fold" aria-expanded={unfolded} aria-label={`Jobs of ${task.title}`}
          onClick={() => setOpen((old) => { const next = new Set(old); if (!next.delete(task.id)) next.add(task.id); return next; })}><ChevronRight size={14} aria-hidden /></button> : <span />}
        <button type="button" className="task-name" title={task.title} onClick={() => onOpen(task)}><strong>{task.title}</strong>{big && <small>{task.jobs.length} jobs</small>}</button>
        <span className="task-who">{editable && !big ? picker(job)
          : <span title={task.column !== 'planned' && task.column !== 'done' ? 'The agent is fixed once the task started' : undefined}>{people.length ? <>{people.slice(0, 4).map((agent) => <AgentIcon key={agent.id} agent={agent} size="xs" />)}{people.length === 1 && people[0].name}</> : job?.agentName}</span>}</span>
        <span className="task-space">{editable ? <Combobox quiet label={`Space and repository of ${task.title}`} value={at} placeholder="Choose a space" disabled={Boolean(busy)} onChange={(to) => void move(task, to)} options={reach} />
          : <span>{places.find(({ id }) => id === at)?.text || spaceName(task.spaceId)}</span>}</span>
        <span className="task-edit">{editable && <IconButton icon="pencil" label={`Edit ${task.title}`} onClick={() => onEdit({ task, job: big ? undefined : job })} />}</span>
        <span className="task-end">{task.column === 'planned'
          ? <Button size="sm" icon="play" busy={busy === task.id} disabled={Boolean(busy)} onClick={() => void run(task.id, () => onStart(task))}>Start</Button>
          : <Status state={task.state}>{task.label}</Status>}</span>
      </div>
      {big && unfolded && <ul className="task-jobs">{task.jobs.map((item) => <li key={item.id} className="task-row">
        <span />
        <button type="button" className="task-name" title={item.title} onClick={() => onOpen(task, item.id)}><strong>{item.title}</strong></button>
        <span className="task-who">{editable ? picker(item) : <span>{agentOf(item.agentId) && <AgentIcon agent={agentOf(item.agentId)!} size="xs" />}{agentOf(item.agentId)?.name}</span>}</span><span className="task-space" />
        <span className="task-edit">{editable && <IconButton icon="pencil" label={`Edit ${item.title}`} onClick={() => onEdit({ task, job: item })} />}</span>
        <span className="task-end">{task.column === 'planned' ? null : <Status state={item.state}>{item.label}</Status>}</span>
      </li>)}</ul>}
    </li>;
  };

  return <main className="tasks" aria-label="Tasks">
    <header>
      <div><h1>Tasks</h1><p>Everything there is to do, started or not.</p></div>
      <Button variant="accent" icon="plus" onClick={() => onNew(shownSpace || undefined)} disabled={!trees.length}>New task</Button>
    </header>
    <div className="task-tools">
      <Segmented label="Show" value={group} onChange={(value) => setGroup(value as Group)}
        options={[{ value: 'all', label: `All ${count('all')}` }, ...GROUPS.map(({ id, label }) => ({ value: id, label: `${label} ${count(id)}` }))]} />
      {trees.length > 1 && <Select label="Space" value={spaceId} onChange={setSpaceId}
        options={[{ id: 'all', label: 'All spaces' }, ...trees.flatMap(({ space }) => space?.id ? [{ id: space.id, label: space.name || 'Space' }] : [])]} />}
    </div>
    {GROUPS.filter(({ id }) => group === 'all' || group === id).map(({ id, label }) => {
      const list = shown.filter((task) => groupOf(task) === id).reverse();
      if (!count(id) && group === 'all' && id !== 'todo') return null;
      return <section key={id} aria-label={label}>
        <h2>{label}<span>{count(id)}</span></h2>
        {id === 'todo' && <form className="task-row task-add" onSubmit={add} data-on={Boolean(line) || undefined}>
          <Plus size={16} aria-hidden />
          <input ref={field} data-ds-raw="the first row of the list" type="text" aria-label="Add task" placeholder="Add task" maxLength={200} value={line} onChange={(event) => setLine(event.target.value)} />
          <Combobox quiet className="task-who" label="Agent of the new task" value={lineAgent} placeholder="Assign" onChange={setLineAgent} options={agentOptions(lineSpace ? agentsOf(treeOf(lineSpace), agents) : everybody)} />
          <Combobox quiet className="task-space" label="Space and repository of the new task" value={lineSpace && `${lineSpace}/${lineRepo}`} placeholder="Choose a space" onChange={(to) => { setLinePlace(to); if (!treeOf(to.split('/')[0])?.space?.agent_ids?.includes(lineAgent)) setLineAgent(''); }} options={places} />
          <span className="task-edit" />
          <span className="task-end"><Button type="submit" size="sm" icon="plus" busy={busy === 'add'} disabled={!line.trim() || Boolean(busy)}>Add</Button></span>
        </form>}
        {!count(id) && id !== 'todo' && <p className="text-body-sm text-[var(--muted)]">Nothing here.</p>}
        <ul>{id === 'scheduled' ? planned.map((routine) => <li key={routine.id} className="task-row">
          <Repeat size={14} aria-hidden />
          <button type="button" className="task-name" title={routine.title} onClick={() => onEdit({ routine })}><strong>{routine.title}</strong><small>{whenOf(routine.cron)}</small></button>
          <span className="task-who"><span>{agentOf(routine.agent_id) && <AgentIcon agent={agentOf(routine.agent_id)!} size="xs" />}{agentOf(routine.agent_id)?.name}</span></span>
          <span className="task-space"><span>{spaceName(routine.space_id)}</span></span>
          <span className="task-edit"><IconButton icon="pencil" label={`Edit ${routine.title}`} onClick={() => onEdit({ routine })} /></span>
          <span className="task-end"><Switch checked={routine.enabled !== false} label={`Run ${routine.title}`} disabled={Boolean(busy)} onChange={(enabled) => void toggle(routine, enabled)} /></span>
        </li>) : list.map(row)}</ul>
      </section>;
    })}
  </main>;
}
