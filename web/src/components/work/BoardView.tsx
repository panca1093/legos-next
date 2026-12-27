import { useState } from 'react';
import { Button, Status } from 'virtual:legos-design-system';
import { AgentIcon } from '../agents/AgentIcon';
import type { Schema } from '../../lib/client';
import { ACCEPT_LABEL, COLUMN_ICON, COLUMN_LABEL, detail } from '../../lib/goals';
import type { Task } from '../../lib/tasks';
import './tasks.css';

const STARTED = ['working', 'needs', 'done'] as const;

/** What runs now and what waits for the owner. What is not started yet is on the page Tasks. */
export function BoardView({ tasks, spaces, agents, onOpen, onTasks, onAccept }: {
  tasks: Task[]; spaces: Schema['Space'][]; agents: Schema['Agent'][]; onOpen: (task: Task) => void; onTasks: () => void; onAccept: (task: Task) => Promise<void>;
}) {
  const [spaceId, setSpaceId] = useState('all');
  const [busy, setBusy] = useState('');
  const here = tasks.filter((task) => task.goal?.status !== 'discarded' && (spaceId === 'all' || (spaceId === 'direct' ? !task.spaceId : task.spaceId === spaceId)));
  const needs = here.filter((task) => task.column === 'needs').length;
  const waiting = here.filter((task) => task.column === 'planned').length;
  const spaceName = (id?: string) => spaces.find((space) => space.id === id)?.name || '';
  return <main className="board" aria-label="Board">
    <header>
      <div>
        <h1>Work Items</h1>
        <p>{needs === 0 ? 'Nothing needs you.' : needs === 1 ? 'One thing needs you.' : `${needs} things need you.`} Only what was started.{waiting > 0 && <> <button type="button" className="task-link" onClick={onTasks}>{waiting} not started yet</button></>}</p>
      </div>
      <div role="group" aria-label="Space" className="board-filter">
        {[{ id: 'all', name: 'All' }, { id: 'direct', name: 'Direct' }, ...spaces.map((space) => ({ id: space.id || '', name: space.name || '' }))].map((space) =>
          <button key={space.id} type="button" aria-pressed={spaceId === space.id} onClick={() => setSpaceId(space.id)}>{space.name}</button>)}
      </div>
    </header>
    <div className="board-columns">
      {STARTED.map((status) => {
        const list = here.filter((task) => task.column === status).reverse();
        const Glyph = COLUMN_ICON[status];
        return <section key={status} aria-label={COLUMN_LABEL[status]}>
          <h2><Glyph size={14} aria-hidden data-column={status} />{COLUMN_LABEL[status]}<span>{list.length}</span></h2>
          <div className="board-list">
            {list.length === 0 ? <p>{status === 'needs' ? 'Nothing waiting on you.' : 'Empty'}</p> : list.map((task) => {
              const active = task.jobs.filter(({ state }) => state === 'working');
              const people = [...new Set(task.jobs.flatMap(({ agentId }) => agentId || []))].flatMap((id) => agents.find((agent) => agent.id === id) || []);
              const said = task.jobs.filter(({ summary }) => summary).at(-1)?.summary;
              return <article key={task.id} className="board-card" data-needs={status === 'needs'}>
                <button type="button" className="task-name" onClick={() => onOpen(task)}><strong>{task.title}</strong></button>
                {status === 'working' && <Status state={task.state}>{task.paused || !active.length ? task.label : active.map((job) => `${agents.find(({ id }) => id === job.agentId)?.name || job.agentName}: ${job.title}`).join(', ')}</Status>}
                {status === 'needs' && <p className="goal-need">{task.need || task.label}</p>}
                {status !== 'needs' && said && <p className="board-said">{said}</p>}
                {task.jobs.length > 1 && <div className="goal-stage" role="img" aria-label={`${task.jobs.filter(({ state }) => state === 'done').length} of ${task.jobs.length} jobs done`}>
                  {task.jobs.map((job) => <span key={job.id} data-on={job.state === 'done'} />)}</div>}
                <div className="board-meta">
                  <span className="truncate">{[spaceName(task.spaceId), task.goal && detail(task.goal)].filter(Boolean).join(' · ')}</span>
                  <span className="flex">{people.slice(0, 4).map((agent) => <AgentIcon key={agent.id} agent={agent} size="xs" />)}</span>
                </div>
                {task.goal?.status === 'review' && task.goal.delivery?.state !== 'failed' && <Button size="sm" variant="accent" icon="check" busy={busy === task.id} disabled={Boolean(busy)}
                  onClick={() => { setBusy(task.id); void onAccept(task).finally(() => setBusy('')); }}>{ACCEPT_LABEL[task.goal.type || 'code']}</Button>}
              </article>;
            })}
          </div>
        </section>;
      })}
    </div>
  </main>;
}
