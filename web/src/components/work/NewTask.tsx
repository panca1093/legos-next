import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Field, IconButton, Select } from 'virtual:legos-design-system';
import { type Tree } from '../app/WorkspaceSidebar';
import { errorText, type Client, type Schema } from '../../lib/client';
import { isVisibleAgent } from '../../lib/conversations';
import type { Goal } from '../../lib/goals';
import { cronOf, REPEATS } from '../../lib/tasks';

const ONCE = 'once';
const READS = 'reads';

export const reposOf = (tree?: Tree) => (tree?.repos || []).flatMap(({ source }) => source?.id ? [{ id: source.id, name: source.name || 'Repository' }] : []);
/** Only agents of the space may work in it. */
export const agentsOf = (tree: Tree | undefined, agents: Schema['Agent'][]) => agents.filter((agent) => agent.id && isVisibleAgent(agent) && tree?.space?.agent_ids?.includes(agent.id));

/** A task with one job: it waits on the list until somebody starts it. */
export async function writeTask(api: Client, tree: Tree, input: { title: string; brief?: string; agentId: string; repo?: string; check?: string }) {
  const plan: Schema['GoalPlan'] = {
    title: input.title,
    checks: input.repo && input.check ? [{ kind: 'command', spec: { run: input.check } }] : [],
    issues: [{ key: 'job', agent_id: input.agentId, kind: input.repo ? 'edit' : 'read', source_id: input.repo, title: input.title, brief: input.brief || input.title }],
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
  const [spaceId, setSpaceId] = useState(defaultSpaceId || trees[0]?.space?.id || '');
  const [agentChoice, setAgent] = useState('');
  const [repoChoice, setRepo] = useState('');
  const [repeat, setRepeat] = useState(ONCE);
  const [time, setTime] = useState('08:00');
  const [check, setCheck] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<'start' | 'add'>();
  const tree = trees.find(({ space }) => space?.id === spaceId);
  const members = agentsOf(tree, agents);
  const agent = members.find(({ id }) => id === agentChoice) || members.find(({ id }) => id === tree?.space?.lead_agent_id) || members[0];
  const repos = reposOf(tree);
  const scheduled = repeat !== ONCE;
  const repo = scheduled || repoChoice === READS ? undefined : repos.find(({ id }) => id === repoChoice) || repos[0];

  useEffect(() => { dialog.current?.showModal(); }, []);

  async function save(start: boolean) {
    if (busy) return;
    if (!title.trim()) { setError('Write what the task is called.'); return; }
    if (!tree || !agent?.id) { setError('Add an agent to this space first.'); return; }
    setBusy(start ? 'start' : 'add');
    setError('');
    try {
      if (scheduled) {
        await api.request(`/spaces/${spaceId}/routines`, 'POST', { agent_id: agent.id, title: title.trim(), brief: brief.trim() || title.trim(), cron: cronOf(repeat, time) });
        await onAdded(undefined, false);
      } else {
        await onAdded(await writeTask(api, tree, { title: title.trim(), brief: brief.trim(), agentId: agent.id, repo: repo?.id, check: check.trim() }), start);
      }
      onClose();
    } catch (reason) {
      setError(errorText(reason));
      setBusy(undefined);
    }
  }

  return <dialog ref={dialog} className="task-drawer" aria-label="New task" onClose={onClose}
    onClick={(event) => { if (event.target === dialog.current) dialog.current?.close(); }}>
    <form onSubmit={(event: FormEvent) => { event.preventDefault(); void save(false); }}>
      <header><h2 className="text-title">New task</h2><IconButton icon="x" label="Close" onClick={() => dialog.current?.close()} /></header>
      <div className="task-drawer-body">
        {error && <p role="alert" className="form-error">{error}</p>}
        <Field label="Title" value={title} onChange={(event) => setTitle(event.target.value)} placeholder="Fix the product filter" />
        <label className="lx-field">
          <span className="lx-field-label">What should be done</span>
          <span className="lx-input task-brief"><textarea data-ds-raw="several lines" rows={5} value={brief} onChange={(event) => setBrief(event.target.value)} /></span>
        </label>
        <Pick label="Space"><Select label="Space" align="left" value={spaceId} onChange={(id) => { setSpaceId(id); setAgent(''); setRepo(''); }}
          options={trees.flatMap(({ space }) => space?.id ? [{ id: space.id, label: space.name || 'Space' }] : [])} /></Pick>
        <Pick label="Agent"><Select label="Agent" align="left" value={agent?.id || ''} onChange={setAgent} placeholder="No agent in this space"
          options={members.map((item) => ({ id: item.id!, label: item.name || 'Agent', note: item.role }))} /></Pick>
        <Pick label="Repeats"><Select label="Repeats" align="left" value={repeat} onChange={setRepeat}
          options={[{ id: ONCE, label: 'Does not repeat' }, ...REPEATS]} />
          {scheduled && <span className="lx-input lx-input-mono task-time"><input data-ds-raw="time picker" type="time" aria-label="Time" required value={time} onChange={(event) => setTime(event.target.value)} /></span>}</Pick>
        {scheduled ? <p className="text-body-sm text-[var(--muted)]">A repeating task reads and reports. It does not change files.</p> : <>
          <Pick label="Works in"><Select label="Works in" align="left" value={repo?.id || READS} onChange={setRepo}
            options={[...repos.map(({ id, name }) => ({ id, label: name, note: 'Own branch, ends in a pull request' })), { id: READS, label: 'No repository', note: 'Reads and reports' }]} /></Pick>
          {repo && <Field label="Check, optional" mono value={check} onChange={(event) => setCheck(event.target.value)} placeholder="npm test" hint="Studio runs it before the task is ready for you." />}
        </>}
      </div>
      <footer>
        {scheduled ? <Button type="submit" variant="accent" icon="clock" busy={busy === 'add'}>Schedule</Button> : <>
          <Button type="button" variant="accent" icon="play" busy={busy === 'start'} disabled={busy === 'add'} onClick={() => void save(true)}>Start now</Button>
          <Button type="submit" variant="quiet" busy={busy === 'add'} disabled={busy === 'start'}>Add to list</Button>
        </>}
        <Button type="button" className="ml-auto" variant="ghost" onClick={() => dialog.current?.close()}>Cancel</Button>
      </footer>
    </form>
  </dialog>;
}

function Pick({ label, children }: { label: string; children: React.ReactNode }) {
  return <div className="lx-field"><span className="lx-field-label" aria-hidden>{label}</span><div className="flex flex-wrap items-center gap-2">{children}</div></div>;
}
