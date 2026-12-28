import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Button, Choice, Combobox, ComposerMenu, Field, Icon, IconButton, Kbd } from 'virtual:legos-design-system';
import type { IconName } from '../../../../docs/design-system/components';
import { AgentIcon } from '../agents/AgentIcon';
import { type Tree } from '../app/WorkspaceSidebar';
import { AttachmentList, AttachmentPicker, encodeAttachments, type Attachment, type FileSelection } from '../chat/ComposerAttachments';
import { ComposerEditor } from '../chat/ComposerEditor';
import { errorText, type Client, type Schema } from '../../lib/client';
import { isVisibleAgent } from '../../lib/conversations';
import type { Goal } from '../../lib/goals';
import { cronOf, titleOf, WEEK } from '../../lib/tasks';

const WHEN = [
  { id: 'once', label: 'Once', icon: 'zap' }, { id: 'day', label: 'Every day', icon: 'refresh' },
  { id: 'weekday', label: 'Weekdays', icon: 'board' }, { id: 'week', label: 'Every week', icon: 'clock' },
] as const;

export const reposOf = (tree?: Tree) => (tree?.repos || []).flatMap(({ source }) => source?.id ? [{ id: source.id, name: source.name || 'Repository' }] : []);
/** Only agents of the space may work in it. */
export const agentsOf = (tree: Tree | undefined, agents: Schema['Agent'][]) => agents.filter((agent) => agent.id && isVisibleAgent(agent) && tree?.space?.agent_ids?.includes(agent.id));

const FEW = 5;
const face = (agent: Schema['Agent']) => <AgentIcon agent={agent} size="xs" showTooltip={false} />;
/** The agents to assign, as options of a `Combobox`. */
export const agentOptions = (agents: Schema['Agent'][]) => agents.map((agent) => ({ id: agent.id!, label: agent.name || 'Agent', note: agent.role, media: face(agent) }));

/** Where a task works: a space, and one of its repositories or none. */
export const placeId = (spaceId = '', sourceId = '') => `${spaceId}/${sourceId}`;
export const placeOptions = (trees: Tree[]) => trees.flatMap((tree) => {
  const { id, name = 'Space' } = tree.space || {};
  return id ? [...reposOf(tree).map((repo) => ({ id: placeId(id, repo.id), label: repo.name, text: `${name} · ${repo.name}`, group: name, icon: 'repo' as const })),
    { id: placeId(id), label: 'No repository', text: name, note: 'Reads and reports', group: name, icon: 'book' as const }] : [];
});
/** Who gets a task in this space when nobody was chosen. */
export function firstAgent(tree: Tree | undefined, agents: Schema['Agent'][]) {
  const members = agentsOf(tree, agents);
  return members.find(({ id }) => id === tree?.space?.lead_agent_id) || members[0];
}

/** A task with one job: it waits on the list until somebody starts it. */
export async function writeTask(api: Client, tree: Tree, input: { title: string; brief?: string; agentId: string; repo?: string; check?: string; attachments?: Attachment[] }) {
  const plan: Schema['GoalPlan'] = {
    title: input.title,
    checks: input.repo && input.check ? [{ kind: 'command', spec: { run: input.check } }] : [],
    issues: [{ key: 'job', agent_id: input.agentId, kind: input.repo ? 'edit' : 'read', source_id: input.repo, title: input.title, brief: input.brief || input.title }],
    ...(input.attachments?.length ? { attachments: input.attachments } : {}),
  };
  return (await api.request<Goal>(`/spaces/${tree.space?.id}/goals`, 'POST', plan)).data;
}

export function NewTask({ api, trees, agents, defaultSpaceId, onClose, onAdded }: {
  api: Client; trees: Tree[]; agents: Schema['Agent'][]; defaultSpaceId?: string; onClose: () => void;
  /** `goal` is missing when a schedule was made. */
  onAdded: (goal: Goal | undefined, start: boolean) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [title, setTitle] = useState('');
  const [brief, setBrief] = useState('');
  const [files, setFiles] = useState<FileSelection[]>([]);
  const [spaceId, setSpaceId] = useState(defaultSpaceId || trees[0]?.space?.id || '');
  const [agentChoice, setAgent] = useState('');
  const [reads, setReads] = useState(false);
  const [repoChoice, setRepo] = useState('');
  const [when, setWhen] = useState('once');
  const [day, setDay] = useState('1');
  const [time, setTime] = useState('08:00');
  const [check, setCheck] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<'start' | 'add'>();
  const tree = trees.find(({ space }) => space?.id === spaceId);
  const spaces = trees.flatMap(({ space }) => space?.id ? [{ id: space.id, label: space.name || 'Space' }] : []);
  const members = agentsOf(tree, agents);
  const agent = members.find(({ id }) => id === agentChoice) || firstAgent(tree, agents);
  const repos = reposOf(tree);
  const suggested = titleOf(brief);
  const name = title.trim() || suggested;
  const scheduled = when !== 'once';
  const repo = scheduled || reads ? undefined : repos.find(({ id }) => id === repoChoice) || repos[0];

  useEffect(() => {
    dialog.current?.showModal();
    dialog.current?.querySelector<HTMLElement>('.cm-content')?.focus();
  }, []);

  async function save(start: boolean) {
    if (busy) return;
    if (!name) { setError('Write what should be done.'); return; }
    if (!tree || !agent?.id) { setError('Add an agent to this space first.'); return; }
    if (scheduled && files.length) { setError('A repeating task cannot carry files yet. Remove them, or let it run once.'); return; }
    setBusy(start ? 'start' : 'add');
    setError('');
    try {
      if (scheduled) {
        await api.request(`/spaces/${spaceId}/routines`, 'POST', { agent_id: agent.id, title: name, brief: brief.trim() || name, cron: cronOf(when === 'week' ? day : when, time) });
        await onAdded(undefined, false);
      } else {
        const attachments = await encodeAttachments(files);
        await onAdded(await writeTask(api, tree, { title: name, brief: brief.trim(), agentId: agent.id, repo: repo?.id, check: check.trim(), attachments }), start);
      }
      onClose();
    } catch (reason) {
      setError(errorText(reason));
      setBusy(undefined);
    }
  }

  return <dialog ref={dialog} className="task-drawer" aria-label="New task" onClose={onClose}
    onClick={(event) => { if (event.target === dialog.current) dialog.current?.close(); }}
    // Escape first closes an open menu, then the drawer.
    onKeyDownCapture={(event) => { if (event.key === 'Escape' && dialog.current?.querySelector('[aria-expanded="true"]')) event.preventDefault(); }}>
    <form onSubmit={(event: FormEvent) => { event.preventDefault(); void save(false); }}>
      <header><h2 className="text-title">New task</h2><IconButton icon="x" label="Close" onClick={() => dialog.current?.close()} /></header>
      <div className="task-drawer-body">
        <div className="lx-composer lx-composer-grow studio-composer task-brief"><div className="lx-composer-card">
          <AttachmentList files={files} disabled={Boolean(busy)} onChange={setFiles} />
          <ComposerEditor lines value={brief} onChange={setBrief} label="What should be done" maxLength={20_000} placeholder="What should be done, and when is it good?" onEnter={() => void save(!scheduled)} />
          <div className="lx-composer-bar composer-toolbar">
            <AttachmentPicker files={files} disabled={Boolean(busy)} onChange={setFiles} onError={setError} />
            <small><Kbd>⌘↵</Kbd> {scheduled ? 'schedules it' : 'starts it'}</small>
          </div>
        </div></div>
        <Field label="Title, optional" value={title} onChange={(event) => setTitle(event.target.value)} placeholder={suggested || 'Taken from the first words above'} />

        <Part icon="user" label="Who does it" aside={spaces.length > 1 && <ComposerMenu icon="spaces" title="Space" align="right" label={tree?.space?.name || 'Space'} value={spaceId} options={spaces}
          onChange={(id) => { setSpaceId(id); setAgent(''); setRepo(''); }} />}>
          {members.length > FEW ? <Combobox label="Agent" value={agent?.id || ''} onChange={setAgent} options={agentOptions(members)} />
            : members.length ? <Choice label="Agent" look="pills" value={agent?.id || ''} onChange={setAgent}
              options={members.map((item) => ({ id: item.id!, label: item.name || 'Agent', title: item.role, media: face(item) }))} />
            : <p className="text-body-sm text-[var(--muted)]">No agent in this space.</p>}
        </Part>

        <Part icon="clock" label="When">
          <Choice label="When" look="pills" value={when} onChange={setWhen} options={WHEN} />
          {scheduled && <div className="task-reveal">
            {when === 'week' && <Choice label="Day" look="pills" value={day} onChange={setDay} options={WEEK} />}
            <span className="lx-input lx-input-mono task-time"><input data-ds-raw="time picker" type="time" aria-label="Time" required value={time} onChange={(event) => setTime(event.target.value)} /></span>
          </div>}
        </Part>

        <Part icon="shield" label="What it may do" aside={repo && repos.length > 1 && <ComposerMenu icon="repo" title="Repository" align="right" label={repo.name} value={repo.id}
          options={repos.map(({ id, name }) => ({ id, label: name }))} onChange={setRepo} />}>
          <Choice label="What it may do" value={repo ? 'edits' : 'reads'} onChange={(id) => setReads(id === 'reads')} options={[
            { id: 'edits', label: 'Change files', icon: 'hammer', disabled: scheduled || !repos.length,
              note: scheduled ? 'Not on a schedule yet' : repos.length ? `Own branch of ${(repo || repos[0]).name}, ends in a pull request` : 'This space has no repository' },
            { id: 'reads', label: 'Read and report', icon: 'book', note: 'Changes nothing' }]} />
          {repo && <div className="task-reveal"><Field label="Check, optional" icon="terminal" mono value={check} onChange={(event) => setCheck(event.target.value)} placeholder="npm test" hint="Studio runs it before the task is ready for you." /></div>}
        </Part>
      </div>
      <footer>
        {error && <p role="alert" className="form-error">{error}</p>}
        {scheduled ? <Button type="submit" variant="accent" icon="clock" busy={busy === 'add'}>Schedule</Button> : <>
          <Button type="button" variant="accent" icon="play" busy={busy === 'start'} disabled={busy === 'add'} onClick={() => void save(true)}>Start now</Button>
          <Button type="submit" variant="quiet" icon="plus" busy={busy === 'add'} disabled={busy === 'start'}>Add to list</Button>
        </>}
        <Button type="button" className="ml-auto" variant="ghost" onClick={() => dialog.current?.close()}>Cancel</Button>
      </footer>
    </form>
  </dialog>;
}

function Part({ icon, label, aside, children }: { icon: IconName; label: string; aside?: ReactNode; children: ReactNode }) {
  return <section className="task-part"><h3><Icon name={icon} size={14} />{label}{aside}</h3>{children}</section>;
}
