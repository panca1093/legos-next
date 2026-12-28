import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Paperclip } from 'lucide-react';
import { Button, Choice, Combobox, ComposerMenu, Field, Icon, IconButton, Kbd } from 'virtual:legos-design-system';
import type { IconName } from '../../../../docs/design-system/components';
import { AgentIcon } from '../agents/AgentIcon';
import { type Tree } from '../app/WorkspaceSidebar';
import { AttachmentList, AttachmentPicker, encodeAttachments, type FileSelection } from '../chat/ComposerAttachments';
import { ComposerEditor } from '../chat/ComposerEditor';
import { errorText, type Client, type Schema } from '../../lib/client';
import { isVisibleAgent } from '../../lib/conversations';
import type { Goal } from '../../lib/goals';
import { cronOf, titleOf, WEEK, type Job, type Task } from '../../lib/tasks';

type Agent = Schema['Agent'];
type Handoff = Schema['Handoff'];
type Issue = Schema['Issue'];
type Plan = Schema['GoalPlan'] & { space_id?: string; type?: Goal['type'] };

const WHEN = [
  { id: 'once', label: 'Once', icon: 'zap' }, { id: 'day', label: 'Every day', icon: 'refresh' },
  { id: 'weekday', label: 'Weekdays', icon: 'board' }, { id: 'week', label: 'Every week', icon: 'clock' },
] as const;
/** So many faces stand side by side; the rest is found by typing. */
const FACES = 5;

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
export async function writeTask(api: Client, plan: Omit<Plan, 'issues' | 'checks'> & { brief?: string; agentId?: string; repo?: string; checks?: Plan['checks'] }) {
  const { brief, agentId = '', repo, checks = [], ...rest } = plan;
  return (await api.request<Goal>('/goals', 'POST', { ...rest, checks,
    issues: [{ key: 'job', agent_id: agentId, kind: repo ? 'edit' : 'read', source_id: repo, title: plan.title, brief: brief || plan.title }] })).data;
}

/** Changes a task that waits: every job by `edit`, and what `more` names. */
export async function changeGoal(api: Client, id: string, edit: (issue: Issue) => Partial<Issue>, more: Partial<Plan> = {}) {
  const { data, etag } = await api.request<Goal>(`/goals/${id}`);
  const plan = { title: data.title, checks: data.checks || [], limits: data.limits, issues: (data.issues || []).map((issue) => ({ ...issue, ...edit(issue) })), ...more };
  return (await api.request<Goal>(`/goals/${id}`, 'PATCH', plan, etag ? { 'If-Match': etag } : undefined)).data;
}

/** Puts a whole task into another space or repository. Agents that are not there make room for the lead. */
export function moveGoal(api: Client, task: Task, to: string, trees: Tree[], agents: Agent[]) {
  const [spaceId, repo] = to.split('/');
  const tree = trees.find(({ space }) => space?.id === spaceId);
  const here = new Set(agentsOf(tree, agents).map(({ id }) => id));
  const lead = firstAgent(tree, agents)?.id || '';
  const edited = task.jobs.some(({ kind }) => kind === 'edit');
  return changeGoal(api, task.id, (issue) => ({
    agent_id: !issue.agent_id || here.has(issue.agent_id) ? issue.agent_id : lead, source_id: repo || undefined,
    kind: issue.kind === 'review' ? 'review' : repo && (issue.kind === 'edit' || !edited) ? 'edit' : 'read',
  }), {
    space_id: spaceId,
    ...(Boolean(repo) !== edited ? { type: repo ? 'code' : 'research' } : {}),
    // A command needs files to run on, and a reviewer has to be there.
    checks: (task.goal?.checks || []).filter(({ kind, spec }) => kind === 'review' ? !spec?.agent || here.has(String(spec.agent)) : Boolean(repo)),
  });
}

export type Editing = { task: Task; job: Job; reason?: string };

/** Writes a task, or changes one that waits. */
export function TaskDrawer({ api, trees, agents, edit, defaultSpaceId, onClose, onGoal, onHandoff, onSchedule, onStart }: {
  api: Client; trees: Tree[]; agents: Agent[]; edit?: Editing; defaultSpaceId?: string; onClose: () => void;
  onGoal: (goal: Goal) => void; onHandoff: (handoff: Handoff) => void; onSchedule: () => void; onStart: (id: string, handoff: boolean) => Promise<unknown>;
}) {
  const task = edit?.task;
  const job = edit?.job;
  const handoff = task?.handoff;
  /** One job of several: the space and the repository belong to the whole task. */
  const part = Boolean(task && task.jobs.length > 1);
  const oldTitle = (part ? job?.title : task?.title) || '';
  const oldCheck = task?.goal?.checks?.find(({ kind }) => kind === 'command');
  const [oldSpace = '', oldRepo = ''] = task ? placeOf(task).split('/') : [];
  const dialog = useRef<HTMLDialogElement>(null);
  const [title, setTitle] = useState(oldTitle);
  const [brief, setBrief] = useState(job && job.brief !== oldTitle ? job.brief : '');
  const [files, setFiles] = useState<FileSelection[]>([]);
  const [spaceId, setSpaceId] = useState(task ? oldSpace : defaultSpaceId || trees[0]?.space?.id || '');
  const [agentChoice, setAgent] = useState(job?.agentId || '');
  const [reads, setReads] = useState(Boolean(task) && !oldRepo);
  const [repoChoice, setRepo] = useState(oldRepo);
  const [when, setWhen] = useState('once');
  const [day, setDay] = useState('1');
  const [time, setTime] = useState('08:00');
  const [check, setCheck] = useState(String(oldCheck?.spec?.run || ''));
  const [error, setError] = useState(edit?.reason || '');
  const [busy, setBusy] = useState<'start' | 'keep'>();
  const tree = trees.find(({ space }) => space?.id === spaceId);
  const spaces = trees.flatMap(({ space }) => space?.id ? [{ id: space.id, label: space.name || 'Space' }] : []);
  // A task from a chat stays in the space of that chat.
  const fixedSpace = spaces.length < 2 && Boolean(spaceId) || part || Boolean(task && task.goal?.origin?.by !== 'user');
  const lead = tree?.space?.lead_agent_id;
  // An agent does not hand work to itself.
  const members = agentsOf(tree, agents).filter(({ id }) => id !== handoff?.from_agent_id).sort((a, b) => Number(b.id === lead) - Number(a.id === lead));
  const agent = members.find(({ id }) => id === agentChoice) || (task ? undefined : firstAgent(tree, agents));
  const near = members.slice(0, FACES);
  if (agent && !near.includes(agent)) near[FACES - 1] = agent;
  const repos = reposOf(tree);
  const suggested = titleOf(brief);
  const name = title.trim() || suggested;
  const scheduled = when !== 'once';
  const repo = scheduled || reads ? undefined : repos.find(({ id }) => id === repoChoice) || repos[0];

  useEffect(() => {
    dialog.current?.showModal();
    dialog.current?.querySelector<HTMLInputElement>('.task-title')?.focus();
  }, []);

  async function keep(): Promise<string | undefined> {
    const words = brief.trim() || name;
    if (scheduled) {
      await api.request(`/spaces/${spaceId}/routines`, 'POST', { agent_id: agent!.id, title: name, brief: words, cron: cronOf(when === 'week' ? day : when, time) });
      onSchedule();
      return undefined;
    }
    if (handoff) {
      const { data } = await api.request<Handoff>(`/handoffs/${handoff.id}`, 'PATCH', { title: name, brief: words, source_id: repo?.id || null, ...(agent && agent.id !== job?.agentId ? { agent_id: agent.id } : {}) });
      onHandoff(data);
      return data.id;
    }
    if (task && part) {
      onGoal(await changeGoal(api, task.id, (issue) => issue.id === job?.id ? { title: name, brief: words, agent_id: agent?.id || '' } : {}));
      return task.id;
    }
    const command = repo && check.trim() ? [{ ...oldCheck, kind: 'command' as const, spec: { run: check.trim() } }] : [];
    const attachments = files.length ? { attachments: await encodeAttachments(files) } : {};
    const goal = task
      ? await changeGoal(api, task.id, () => ({ title: name, brief: words, agent_id: agent?.id || '', kind: repo ? 'edit' : 'read', source_id: repo?.id }), {
        title: name, space_id: spaceId, ...attachments, ...(Boolean(repo) !== Boolean(oldRepo) ? { type: repo ? 'code' : 'research' } : {}),
        checks: [...(task.goal?.checks || []).filter(({ kind }) => kind === 'review' || (kind === 'http' && repo)), ...command],
      })
      : await writeTask(api, { title: name, brief: words, space_id: spaceId, agentId: agent?.id, repo: repo?.id, checks: command, ...attachments });
    onGoal(goal);
    return goal.id;
  }

  async function save(start: boolean) {
    if (busy) return;
    if (!name) { setError('Write what should be done.'); return; }
    if ((start || scheduled) && (!tree || !agent)) { setError(tree ? 'Choose who does it.' : 'Choose a space, and who does it.'); return; }
    if (scheduled && files.length) { setError('A repeating task cannot carry files yet. Remove them, or let it run once.'); return; }
    setBusy(start ? 'start' : 'keep');
    setError('');
    try {
      const id = await keep();
      onClose();
      if (id && start) await onStart(id, Boolean(handoff));
    } catch (reason) {
      setError(errorText(reason));
      setBusy(undefined);
    }
  }

  const heading = task ? 'Edit task' : 'New task';
  return <dialog ref={dialog} className="task-drawer" aria-label={heading} onClose={onClose}
    onClick={(event) => { if (event.target === dialog.current) dialog.current?.close(); }}
    // Escape first closes an open menu, then the drawer.
    onKeyDownCapture={(event) => { if (event.key === 'Escape' && dialog.current?.querySelector('[aria-expanded="true"]')) event.preventDefault(); }}>
    <form onSubmit={(event: FormEvent) => { event.preventDefault(); void save(false); }}>
      <header><h2 className="text-title">{heading}</h2><IconButton icon="x" label="Close" onClick={() => dialog.current?.close()} /></header>
      <div className="task-drawer-body">
        <input data-ds-raw="the title, written as a heading" className="task-title" type="text" aria-label="Title" placeholder={suggested || 'What is the task called?'} maxLength={200} value={title} onChange={(event) => setTitle(event.target.value)} />
        <div className="lx-composer lx-composer-grow studio-composer task-brief"><div className="lx-composer-card">
          {Boolean(task?.goal?.files?.length) && <ul className="composer-files" aria-label="Files it has">{task?.goal?.files?.map((file, index) =>
            <li key={index} className="composer-file"><Paperclip size={12} aria-hidden />{file.name}</li>)}</ul>}
          <AttachmentList files={files} disabled={Boolean(busy)} onChange={setFiles} />
          <ComposerEditor lines value={brief} onChange={setBrief} label="What should be done" maxLength={20_000} placeholder="What should be done, and when is it good?" onEnter={() => void save(!scheduled && !task)} />
          <div className="lx-composer-bar composer-toolbar">
            {handoff || part ? <span /> : <AttachmentPicker files={files} disabled={Boolean(busy)} onChange={setFiles} onError={setError} />}
            <small><Kbd>⌘↵</Kbd> {task ? 'saves it' : scheduled ? 'schedules it' : 'starts it'}</small>
          </div>
        </div></div>

        <Part icon="user" label="Who does it" aside={fixedSpace ? undefined : <ComposerMenu icon="spaces" title="Space" align="right" label={tree?.space?.name || 'Choose a space'} value={spaceId} options={spaces}
          onChange={(id) => { setSpaceId(id); setAgent(''); setRepo(''); }} />}>
          {near.length > 0 && <Choice label="Agent" look="tiles" value={agent?.id || ''} onChange={setAgent}
            options={near.map((item) => ({ id: item.id!, label: item.name || 'Agent', note: item.role, media: <AgentIcon agent={item} size="md" showTooltip={false} animate={item.id === agent?.id} /> }))} />}
          {members.length > FACES && <Combobox label="Find an agent" value="" placeholder={`Find another of ${members.length} agents`} onChange={setAgent} options={agentOptions(members)} />}
          {!members.length && <p className="text-body-sm text-[var(--muted)]">{tree ? 'No agent in this space.' : 'Choose a space to see its agents.'}</p>}
        </Part>

        {!task && <Part icon="clock" label="When">
          <Choice label="When" look="pills" value={when} onChange={setWhen} options={WHEN} />
          {scheduled && <div className="task-reveal">
            {when === 'week' && <Choice label="Day" look="pills" value={day} onChange={setDay} options={WEEK} />}
            <span className="lx-input lx-input-mono task-time"><input data-ds-raw="time picker" type="time" aria-label="Time" required value={time} onChange={(event) => setTime(event.target.value)} /></span>
          </div>}
        </Part>}

        {!part && <Part icon="shield" label="What it may do" aside={repo && repos.length > 1 && <ComposerMenu icon="repo" title="Repository" align="right" label={repo.name} value={repo.id}
          options={repos.map(({ id, name }) => ({ id, label: name }))} onChange={setRepo} />}>
          <Choice label="What it may do" value={repo ? 'edits' : 'reads'} onChange={(id) => setReads(id === 'reads')} options={[
            { id: 'edits', label: 'Change files', icon: 'hammer', disabled: scheduled || !repos.length,
              note: scheduled ? 'Not on a schedule yet' : repos.length ? `Own branch of ${(repo || repos[0]).name}${handoff ? '' : ', ends in a pull request'}` : tree ? 'This space has no repository' : 'Choose a space first' },
            { id: 'reads', label: 'Read and report', icon: 'book', note: 'Changes nothing' }]} />
          {repo && !handoff && <div className="task-reveal"><Field label="Check, optional" icon="terminal" mono value={check} onChange={(event) => setCheck(event.target.value)} placeholder="npm test" hint="Studio runs it before the task is ready for you." /></div>}
        </Part>}
      </div>
      <footer>
        {error && <p role="alert" className="form-error">{error}</p>}
        {scheduled ? <Button type="submit" variant="accent" icon="clock" busy={busy === 'keep'}>Schedule</Button>
          : task ? <>
            <Button type="submit" variant="accent" icon="check" busy={busy === 'keep'} disabled={busy === 'start'}>Save</Button>
            {!part && <Button type="button" variant="quiet" icon="play" busy={busy === 'start'} disabled={busy === 'keep'} onClick={() => void save(true)}>Save and start</Button>}
          </> : <>
            <Button type="button" variant="accent" icon="play" busy={busy === 'start'} disabled={busy === 'keep'} onClick={() => void save(true)}>Start now</Button>
            <Button type="submit" variant="quiet" icon="plus" busy={busy === 'keep'} disabled={busy === 'start'}>Add to list</Button>
          </>}
        <Button type="button" className="ml-auto" variant="ghost" onClick={() => dialog.current?.close()}>Cancel</Button>
      </footer>
    </form>
  </dialog>;
}

function Part({ icon, label, aside, children }: { icon: IconName; label: string; aside?: ReactNode; children: ReactNode }) {
  return <section className="task-part"><h3><Icon name={icon} size={14} />{label}{aside}</h3>{children}</section>;
}
