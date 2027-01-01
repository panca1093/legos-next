import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Button, Choice, Combobox, Field, Icon, IconButton, Kbd } from 'virtual:legos-design-system';
import type { IconName } from '../../../../docs/design-system/components';
import { AgentIcon } from '../agents/AgentIcon';
import { type Tree } from '../app/WorkspaceSidebar';
import { AttachmentList, AttachmentPicker, encodeAttachments, type FileSelection } from '../chat/ComposerAttachments';
import { FileView } from '../chat/FileView';
import { ComposerEditor } from '../chat/ComposerEditor';
import { errorText, type Client, type Schema } from '../../lib/client';
import { isVisibleAgent } from '../../lib/conversations';
import type { Goal } from '../../lib/goals';
import { cronOf, repeatOf, titleOf, WEEK, whenOf, type Job, type Task } from '../../lib/tasks';

type Agent = Schema['Agent'];
type Handoff = Schema['Handoff'];
type Issue = Schema['Issue'];
type Routine = Schema['Routine'];
type Plan = Schema['GoalPlan'] & { space_id?: string; type?: Goal['type']; remove_files?: number[] };

const WHEN = [
  { id: 'once', label: 'Once', icon: 'zap' }, { id: 'day', label: 'Every day', icon: 'refresh' },
  { id: 'weekday', label: 'Weekdays', icon: 'board' }, { id: 'week', label: 'Every week', icon: 'clock' },
] as const;
/** So many tiles stand side by side; with more agents the last one finds the others. */
const TILES = 5;

export const reposOf = (tree?: Tree) => (tree?.repos || []).flatMap(({ source }) => source?.id ? [{ id: source.id, name: source.name || 'Repository' }] : []);
/** Only agents of the space may work in it. */
export const agentsOf = (tree: Tree | undefined, agents: Agent[]) => agents.filter((agent) => agent.id && isVisibleAgent(agent) && tree?.space?.agent_ids?.includes(agent.id));
/** The agents to assign, as options of a `Combobox`. */
export const agentOptions = (agents: Agent[]) => agents.map((agent) => ({ id: agent.id!, label: agent.name || 'Agent', note: agent.role, media: <AgentIcon agent={agent} size="md" showTooltip={false} /> }));
/** Who gets a task in this space when nobody was chosen. */
export function firstAgent(tree: Tree | undefined, agents: Agent[]) {
  const members = agentsOf(tree, agents);
  return members.find(({ id }) => id === tree?.space?.lead_agent_id) || members[0];
}

/** Where a task works: a space, and one of its repositories or none. */
export const placeId = (spaceId = '', sourceId = '') => spaceId && `${spaceId}/${sourceId}`;
export const placeOptions = (trees: Tree[]) => trees.flatMap((tree) => {
  const { id, name = 'Space' } = tree.space || {};
  return id ? [...reposOf(tree).map((repo) => ({ id: placeId(id, repo.id), label: repo.name, text: `${name} · ${repo.name}`, group: name, icon: 'repo' as const })),
    { id: placeId(id), label: 'No repository', text: name, note: 'Reads and reports', group: name, icon: 'book' as const }] : [];
});
export const placeOf = (task: Task) => placeId(task.spaceId, (task.handoff ? task.handoff.source_id : task.goal?.issues?.find(({ source_id }) => source_id)?.source_id) || undefined);

/** A task with one job, which waits on the list. Who does it and where may be left open. */
export async function writeTask(api: Client, plan: Omit<Plan, 'issues' | 'checks'> & { brief?: string; agentId?: string; repo?: string; jobTitle?: string; kind?: Job['kind']; checks?: Plan['checks'] }) {
  const { brief, agentId = '', repo, jobTitle, kind, checks = [], ...rest } = plan;
  return (await api.request<Goal>('/goals', 'POST', { ...rest, checks,
    issues: [{ key: 'job', agent_id: agentId, kind: kind ?? (repo ? 'edit' : 'read'), source_id: repo, title: jobTitle || plan.title, brief: brief || plan.title }] })).data;
}

/** What was shown before must not be written over something newer. */
function sameAs(then: unknown[], now: unknown[]) {
  if (JSON.stringify(then) !== JSON.stringify(now)) throw new Error('This task changed in the meantime. Close it and open it again.');
}

/** The task as it is now. Every change of its plan makes new jobs. */
async function readGoal(api: Client, task: Task) {
  const read = await api.request<Goal>(`/goals/${task.id}`);
  sameAs([task.goal?.status, ...task.jobs.map(({ id }) => id)], [read.data.status, ...(read.data.issues || []).map(({ id }) => id)]);
  return read;
}

/** Changes a task that waits: every job by `edit`, and what `more` names. */
export async function changeGoal(api: Client, task: Task, edit: (issue: Issue) => Partial<Issue>, more: Partial<Plan> = {}) {
  const { id } = task;
  const { data, etag } = await readGoal(api, task);
  const plan = { title: data.title, checks: data.checks || [], limits: data.limits, issues: (data.issues || []).map((issue) => ({ ...issue, ...edit(issue) })), ...more };
  return (await api.request<Goal>(`/goals/${id}`, 'PATCH', plan, etag ? { 'If-Match': etag } : undefined)).data;
}

/** The checks that a task keeps in a space: a command needs files to run on. Without the reviewer that was named, the server chooses one there. */
function checksFor(checks: NonNullable<Goal['checks']>, edits: boolean, tree: Tree | undefined, agents: Agent[]) {
  const here = new Set(agentsOf(tree, agents).flatMap(({ id, name }) => [id, name?.toLowerCase()]));
  const known = (who: unknown) => here.has(String(who)) || here.has(String(who).toLowerCase());
  return checks.filter(({ kind }) => kind === 'review' || edits)
    .map((check) => check.kind !== 'review' || !check.spec?.agent || known(check.spec.agent) ? check : { ...check, spec: { ...check.spec, agent: undefined } });
}

/** Puts a whole task into another space or repository. Agents that are not there make room for the lead. */
export function moveGoal(api: Client, task: Task, to: string, trees: Tree[], agents: Agent[], more: Partial<Plan> = {}) {
  const [spaceId, repo] = to.split('/');
  const tree = trees.find(({ space }) => space?.id === spaceId);
  const here = new Set(agentsOf(tree, agents).map(({ id }) => id));
  const lead = firstAgent(tree, agents)?.id || '';
  const edited = task.jobs.some(({ kind }) => kind === 'edit');
  // Another repository changes where a job works, not what it may do. Only a task that had none starts to change files.
  const had = placeOf(task).split('/')[1];
  const edits = Boolean(repo) && (edited || (!had && task.jobs.some(({ kind }) => kind !== 'review')));
  return changeGoal(api, task, (issue) => ({
    agent_id: !issue.agent_id || here.has(issue.agent_id) ? issue.agent_id : lead, source_id: repo && (issue.source_id || !had) ? repo : undefined,
    kind: issue.kind === 'review' ? 'review' : !repo ? 'read' : had ? issue.kind : 'edit',
  }), {
    space_id: spaceId,
    ...(edits !== edited ? { type: edits ? 'code' : 'research' } : {}),
    checks: checksFor(task.goal?.checks || [], edits, tree, agents),
    ...more,
  });
}

/** Without `job` it is a task of several jobs as a whole. */
export type Editing = { task?: Task; job?: Job; routine?: Routine; reason?: string };

/** Writes a task, or changes one that waits. */
export function TaskDrawer({ api, trees, agents, edit, defaultSpaceId, onClose, onGoal, onHandoff, onSchedule, onStart }: {
  api: Client; trees: Tree[]; agents: Agent[]; edit?: Editing; defaultSpaceId?: string; onClose: () => void;
  onGoal: (goal: Goal) => void; onHandoff: (handoff: Handoff) => void; onSchedule: () => void; onStart: (id: string, handoff: boolean) => Promise<unknown>;
}) {
  const { task, job, routine } = edit || {};
  const handoff = task?.handoff;
  const goal = task?.goal;
  const several = Boolean(task && task.jobs.length > 1);
  /** One job of several: the space and the repository belong to the whole task. */
  const part = several && Boolean(job);
  const whole = several && !job;
  const old = {
    title: (part ? job?.title : task?.title) || routine?.title || '', brief: job?.brief || routine?.brief || '', agent: job?.agentId || routine?.agent_id || '',
    place: task ? placeOf(task) : placeId(routine?.space_id), check: goal?.checks?.find(({ kind }) => kind === 'command'),
    repeat: routine && (repeatOf(routine.cron) || { when: 'custom', day: '1', time: '08:00' }),
  };
  const [oldSpace = '', oldRepo = ''] = old.place.split('/');
  const dialog = useRef<HTMLDialogElement>(null);
  const finder = useRef<HTMLDivElement>(null);
  const [title, setTitle] = useState(old.title);
  const [brief, setBrief] = useState(old.brief === old.title ? '' : old.brief);
  const [files, setFiles] = useState<FileSelection[]>([]);
  const [removed, setRemoved] = useState<number[]>([]);
  const [spaceId, setSpaceId] = useState(edit ? oldSpace : defaultSpaceId || trees[0]?.space?.id || '');
  const [agentChoice, setAgent] = useState(old.agent);
  const [finding, setFinding] = useState(false);
  // An offer has no such choice of its own: without a repository it has nothing to change.
  const [reads, setReads] = useState(Boolean(edit) && (handoff ? !oldRepo : job?.kind !== 'edit'));
  const [repoChoice, setRepo] = useState(edit ? oldRepo : reposOf(trees.find(({ space }) => space?.id === (defaultSpaceId || trees[0]?.space?.id)))[0]?.id || '');
  const [when, setWhen] = useState(old.repeat?.when || 'once');
  const [day, setDay] = useState(old.repeat?.day || '1');
  const [time, setTime] = useState(old.repeat?.time || '08:00');
  const [check, setCheck] = useState(String(old.check?.spec?.run || ''));
  const [error, setError] = useState(edit?.reason || '');
  const [busy, setBusy] = useState<'start' | 'keep'>();
  /** What was made in place of the old record, so that a second try does not make another. */
  const made = useRef<{ id?: string }>(undefined);
  const tree = trees.find(({ space }) => space?.id === spaceId);
  const lead = tree?.space?.lead_agent_id;
  // An agent does not hand work to itself.
  const own = spaceId === oldSpace ? agents.find(({ id }) => id && id === old.agent) : undefined;
  const listed = agentsOf(tree, agents).filter(({ id }) => id !== handoff?.from_agent_id);
  // An offer may name an agent that joins the space with the start.
  const members = (own && !listed.includes(own) ? [...listed, own] : listed).sort((a, b) => Number(b.id === lead) - Number(a.id === lead));
  const agent = members.find(({ id }) => id === agentChoice) || (edit ? undefined : firstAgent(tree, agents));
  const near = members.length > TILES ? members.slice(0, TILES - 1) : members;
  const found = agent && !near.includes(agent) ? agent : undefined;
  const repos = reposOf(tree);
  const suggested = titleOf(brief);
  const name = title.trim() || suggested;
  const scheduled = when !== 'once';
  /** Where it works, also when it only reads. */
  const source = scheduled ? undefined : repos.find(({ id }) => id === repoChoice);
  const edits = Boolean(source) && !reads;
  const kept = (goal?.files || []).filter(({ index }) => !removed.includes(index));
  const others = (goal?.checks || []).filter((item) => item !== old.check).length;
  /** Checks that the task cannot hold any more after this change. */
  const lost = several ? 0 : (goal?.checks || []).filter(({ kind }) => scheduled || (kind !== 'review' && !edits)).length;
  // The records of an offer, a schedule and a task hold different things, so some changes make a new one in place of the old.
  const replaces = Boolean(edit) && !several && (scheduled !== Boolean(routine) || (spaceId !== oldSpace && goal?.origin?.by !== 'user') || Boolean(handoff && (files.length || check.trim())));
  const places = placeOptions(trees).filter(({ id }) => !whole || goal?.origin?.by === 'user' || id.startsWith(`${oldSpace}/`));

  useEffect(() => {
    dialog.current?.showModal();
    dialog.current?.querySelector<HTMLInputElement>('.task-title')?.focus();
  }, []);
  useEffect(() => {
    const field = finding && finder.current?.querySelector('input');
    if (!field) return;
    field.focus();
    field.click();
  }, [finding]);

  function setPlace(to: string) {
    const [space, source] = to.split('/');
    // A first repository is there to be changed; another one leaves what the task may do.
    if (!source || !repoChoice) setReads(!source || job?.kind === 'review');
    setSpaceId(space);
    setRepo(source);
    setFinding(false);
  }

  function allow(id: string) {
    setReads(id === 'reads');
    if (id === 'edits' && !source) setRepo(repos[0]?.id || '');
    if (id === 'reads' && handoff) setRepo('');
  }

  async function unchanged() {
    if (goal && task) await readGoal(api, task);
    if (handoff) {
      const { data } = await api.request<Handoff>(`/handoffs/${handoff.id}`);
      sameAs([handoff.state, handoff.title, handoff.brief, handoff.agent.id, handoff.source_id], [data.state, data.title, data.brief, data.agent.id, data.source_id]);
    }
    if (routine) {
      const current = await api.request<Routine>(`/routines/${routine.id}`);
      const fields = (item: Routine) => [item.title, item.brief, item.cron, item.agent_id, item.enabled];
      sameAs(fields(routine), fields(current.data));
      return current;
    }
  }

  /** Takes away what a new record replaced. */
  async function drop() {
    if (routine) await api.request(`/routines/${routine.id}`, 'DELETE');
    if (handoff) onHandoff((await api.request<Handoff>(`/handoffs/${handoff.id}/decline`, 'POST')).data);
    else if (goal) onGoal((await api.request<Goal>(`/goals/${goal.id}/decline`, 'POST')).data);
  }

  async function keep(): Promise<string | undefined> {
    const words = brief.trim() || name;
    if (whole && task) {
      const to = placeId(spaceId, source?.id);
      onGoal(to === old.place
        ? await changeGoal(api, task, () => ({}), { title: name })
        : await moveGoal(api, task, to, trees, agents, { title: name }));
      return task.id;
    }
    if (part && task) {
      onGoal(await changeGoal(api, task, (issue) => issue.id === job?.id ? { title: name, brief: words, agent_id: agent?.id || '' } : {}));
      return task.id;
    }
    const current = made.current ? undefined : await unchanged();
    if (scheduled) {
      const plan = { agent_id: agent!.id, title: name, brief: words, cron: when === 'custom' ? routine!.cron : cronOf(when === 'week' ? day : when, time) };
      if (routine && spaceId === oldSpace) {
        const etag = current?.etag;
        await api.request(`/routines/${routine.id}`, 'PATCH', plan, etag ? { 'If-Match': etag } : undefined);
      } else {
        if (!made.current) await api.request(`/spaces/${spaceId}/routines`, 'POST', { ...plan, enabled: current?.data.enabled !== false });
        made.current = {};
        if (edit) await drop();
      }
      onSchedule();
      return undefined;
    }
    if (handoff && !replaces) {
      const { data } = await api.request<Handoff>(`/handoffs/${handoff.id}`, 'PATCH', { title: name, brief: words, ...((source?.id || '') !== oldRepo ? { source_id: source?.id || null } : {}), ...(agent && agent.id !== old.agent ? { agent_id: agent.id } : {}) });
      onHandoff(data);
      return data.id;
    }
    // The field is the first command; every other check stays.
    const command = check.trim() ? [{ ...old.check, kind: 'command' as const, spec: { ...old.check?.spec, run: check.trim() } }] : [];
    const all = goal?.checks || [];
    const checks = checksFor(old.check ? all.flatMap((item) => item === old.check ? command : [item]) : [...all, ...command], edits, tree, agents);
    const attachments = files.length ? { attachments: await encodeAttachments(files) } : {};
    const kind = edits ? 'edit' : job?.kind === 'review' ? 'review' : 'read';
    const jobTitle = goal && job?.title && job.title !== old.title ? job.title : name;
    if (task && goal && !replaces) {
      const changed = await changeGoal(api, task, () => ({
        title: jobTitle, brief: words, agent_id: agent?.id || '', kind, source_id: source?.id,
      }), {
        title: name, space_id: spaceId, checks, ...attachments, ...(removed.length ? { remove_files: removed } : {}), ...(edits !== (job?.kind === 'edit') ? { type: edits ? 'code' : 'research' } : {}),
      });
      onGoal(changed);
      return changed.id;
    }
    if (!made.current) {
      const task = await writeTask(api, { title: name, brief: words, space_id: spaceId, agentId: agent?.id, repo: source?.id, jobTitle, kind, checks, ...attachments,
        ...(goal ? { limits: goal.limits, ...(goal.done_criteria?.length ? { done_criteria: goal.done_criteria } : {}), ...(edits === (job?.kind === 'edit') ? { type: goal.type } : {}) } : {}) });
      made.current = task;
      onGoal(task);
    }
    if (edit) {
      await drop();
      if (routine) onSchedule();
    }
    return made.current.id;
  }

  async function save(start: boolean) {
    if (busy) return;
    if (!name) { setError('Write what should be done.'); return; }
    if ((start || scheduled) && !several && (!tree || !agent)) { setError(tree ? 'Choose who does it.' : 'Choose a space, and who does it.'); return; }
    if (scheduled && (files.length || kept.length)) { setError('A repeating task cannot carry files yet. Remove them, or let it run once.'); return; }
    if (replaces && kept.length) { setError('Remove the files first and attach them again: they cannot move along.'); return; }
    setBusy(start ? 'start' : 'keep');
    setError('');
    try {
      const id = await keep();
      onClose();
      if (id && start) await onStart(id, Boolean(handoff) && !replaces);
    } catch (reason) {
      setError(errorText(reason));
      setBusy(undefined);
    }
  }

  const heading = edit ? 'Edit task' : 'New task';
  return <dialog ref={dialog} className="task-drawer" aria-label={heading} onClose={onClose}
    onClick={(event) => { if (event.target === dialog.current) dialog.current?.close(); }}
    // Escape first closes an open menu, then the drawer.
    onKeyDownCapture={(event) => { if (event.key === 'Escape' && dialog.current?.querySelector('[aria-expanded="true"]')) event.preventDefault(); }}>
    <form onSubmit={(event: FormEvent) => { event.preventDefault(); void save(false); }}>
      <header><h2 className="text-title">{heading}</h2><IconButton icon="x" label="Close" onClick={() => dialog.current?.close()} /></header>
      <div className="task-drawer-body">
        <input data-ds-raw="the title, written as a heading" className="task-title" type="text" aria-label="Title" placeholder={suggested || 'What is the task called?'} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
        {whole ? <p className="text-body-sm text-[var(--muted)]">{task?.jobs.length} jobs. Each is changed in its own row of the list.</p>
          : <div className="lx-composer lx-composer-grow studio-composer task-brief"><div className="lx-composer-card">
            {kept.length > 0 && <ul className="composer-files" aria-label="Files it has">{kept.map((file) => <FileView key={file.index} small
              file={{ id: `${goal!.id}/${file.index}`, name: file.name, kind: file.kind, size: file.size, load: () => api.file(`/goals/${goal!.id}/files/${file.index}`) }}
              onRemove={busy ? undefined : () => setRemoved([...removed, file.index])} />)}</ul>}
            <AttachmentList files={files} disabled={Boolean(busy)} onChange={setFiles} />
            <ComposerEditor lines value={brief} onChange={setBrief} label="What should be done" maxLength={20_000} placeholder="What should be done, and when is it good?" onEnter={() => void save(!scheduled && !edit)} />
            <div className="lx-composer-bar composer-toolbar">
              {part ? <span /> : <AttachmentPicker files={files} disabled={Boolean(busy)} onChange={setFiles} onError={setError} />}
              <small><Kbd>⌘↵</Kbd> {edit ? 'saves it' : scheduled ? 'schedules it' : 'starts it'}</small>
            </div>
          </div></div>}

        {!part && <Part icon="spaces" label="Where"><Combobox label="Space and repository" value={placeId(spaceId, source?.id)} placeholder="Choose a space" onChange={setPlace} options={places} /></Part>}

        {!whole && <Part icon="user" label="Who does it">
          {members.length > 0 && <Choice label="Agent" look="tiles" value={agent?.id || ''} onChange={(id) => { setAgent(id); setFinding(false); }}
            options={near.map((item) => ({ id: item.id!, label: item.name || 'Agent', note: item.role, media: <AgentIcon agent={item} size="md" showTooltip={false} animate={item.id === agent?.id} /> }))}
            more={members.length > TILES ? { label: found?.name || 'Find', note: found ? found.role : `${members.length - near.length} more`, title: found ? `${found.name}, find another agent` : 'Find another agent', on: Boolean(found), expanded: finding,
              media: found && <AgentIcon agent={found} size="md" showTooltip={false} animate />, onClick: () => setFinding(!finding) } : undefined} />}
          {finding && <div ref={finder} className="task-reveal" onKeyDown={(event) => { if (event.key === 'Escape') setFinding(false); }}>
            <Combobox label="Find an agent" value={found?.id || ''} placeholder="Type a name or a role" onChange={(id) => { setAgent(id); setFinding(false); }} options={agentOptions(members)} /></div>}
          {!members.length && <p className="text-body-sm text-[var(--muted)]">{tree ? 'No agent in this space.' : 'Choose a space to see its agents.'}</p>}
        </Part>}

        {!several && <Part icon="clock" label="When">
          <Choice label="When" look="pills" value={when} onChange={setWhen} options={old.repeat?.when === 'custom' ? [...WHEN, { id: 'custom', label: whenOf(routine!.cron), icon: 'clock' }] : WHEN} />
          {scheduled && when !== 'custom' && <div className="task-reveal">
            {when === 'week' && <Choice label="Day" look="pills" value={day} onChange={setDay} options={WEEK} />}
            <span className="lx-input lx-input-mono task-time"><input data-ds-raw="time picker" type="time" aria-label="Time" required value={time} onChange={(event) => setTime(event.target.value)} /></span>
          </div>}
        </Part>}

        {!several && <Part icon="shield" label="What it may do">
          <Choice label="What it may do" value={edits ? 'edits' : 'reads'} onChange={allow} options={[
            { id: 'edits', label: 'Change files', icon: 'hammer', disabled: scheduled || !repos.length,
              note: scheduled ? 'Not on a schedule yet' : repos.length ? `Own branch of ${(source || repos[0]).name}${handoff && !replaces ? '' : ', ends in a pull request'}` : tree ? 'This space has no repository' : 'Choose a space first' },
            { id: 'reads', label: 'Read and report', icon: 'book', note: 'Changes nothing' }]} />
          {edits && <div className="task-reveal"><Field label="Check, optional" icon="terminal" mono value={check} onChange={(event) => setCheck(event.target.value)} placeholder="npm test" hint={others ? `Studio runs it before the task is ready for you. ${others === 1 ? 'One other check stays' : `${others} other checks stay`}.` : 'Studio runs it before the task is ready for you.'} /></div>}
        </Part>}
        {lost > 0 && <p role="note" className="task-note">{lost === 1 ? '1 check does' : `${lost} checks do`} not come along: {scheduled ? 'a repeating task has none.' : 'a command needs files that the task may change.'}</p>}
        {replaces && Boolean(task?.sessionId || handoff) && <p role="note" className="task-note">With this change it becomes a task of its own. The chat it came from does not hear the result.</p>}
      </div>
      <footer>
        {error && <p role="alert" className="form-error">{error}</p>}
        {!edit ? scheduled ? <Button type="submit" variant="accent" icon="clock" busy={busy === 'keep'}>Schedule</Button> : <>
          <Button type="button" variant="accent" icon="play" busy={busy === 'start'} disabled={busy === 'keep'} onClick={() => void save(true)}>Start now</Button>
          <Button type="submit" variant="quiet" icon="plus" busy={busy === 'keep'} disabled={busy === 'start'}>Add to list</Button>
        </> : <>
          <Button type="submit" variant="accent" icon="check" busy={busy === 'keep'} disabled={busy === 'start'}>Save</Button>
          {!part && !scheduled && <Button type="button" variant="quiet" icon="play" busy={busy === 'start'} disabled={busy === 'keep'} onClick={() => void save(true)}>Save and start</Button>}
        </>}
        <Button type="button" className="ml-auto" variant="ghost" onClick={() => dialog.current?.close()}>Cancel</Button>
      </footer>
    </form>
  </dialog>;
}

function Part({ icon, label, children }: { icon: IconName; label: string; children: ReactNode }) {
  return <section className="task-part"><h3><Icon name={icon} size={14} />{label}</h3>{children}</section>;
}
