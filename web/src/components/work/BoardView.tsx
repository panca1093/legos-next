import { useState } from 'react';
import { AgentIcon } from '../agents/AgentIcon';
import { GoalTypeIcon } from './GoalTypeIcon';
import type { Schema } from '../../lib/client';
import { COLUMNS, COLUMN_ICON, COLUMN_LABEL, column, detail, needsText, stage, type Goal } from '../../lib/goals';

/** Every goal in every space as columns. A page you open on purpose; chat stays the main place. */
export function BoardView({ goals, spaces, agents, onOpen }: {
  goals: Goal[]; spaces: Schema['Space'][]; agents: Schema['Agent'][]; onOpen: (goal: Goal) => void;
}) {
  const [spaceId, setSpaceId] = useState('all');
  const shown = goals.filter((goal) => column(goal) && (spaceId === 'all' || (spaceId === 'direct' ? !goal.space_id : goal.space_id === spaceId)));
  const needs = shown.filter((goal) => column(goal) === 'needs').length;
  const spaceName = (id?: string) => spaces.find((space) => space.id === id)?.name || '';
  return <main className="board" aria-label="Board">
    <header>
      <div>
        <h1>Work Items</h1>
        <p>{needs === 0 ? 'Nothing needs you.' : needs === 1 ? 'One thing needs you.' : `${needs} things need you.`} All workspaces and direct chats.</p>
      </div>
      <div role="group" aria-label="Space" className="board-filter">
        {[{ id: 'all', name: 'All' }, { id: 'direct', name: 'Direct' }, ...spaces.map((space) => ({ id: space.id || '', name: space.name || '' }))].map((space) =>
          <button key={space.id} type="button" aria-pressed={spaceId === space.id} onClick={() => setSpaceId(space.id)}>{space.name}</button>)}
      </div>
    </header>
    <div className="board-columns">
      {COLUMNS.map((status) => {
        const list = shown.filter((goal) => column(goal) === status);
        const Glyph = COLUMN_ICON[status];
        return <section key={status} aria-label={COLUMN_LABEL[status]}>
          <h2><Glyph size={14} aria-hidden data-column={status} />{COLUMN_LABEL[status]}<span>{list.length}</span></h2>
          <div className="board-list">
            {list.length === 0 ? <p>{status === 'needs' ? 'Nothing waiting on you.' : 'Empty'}</p> : list.map((goal) => {
              const agent = agents.find((item) => item.id === goal.proposed_by);
              return <div key={goal.id} role="button" tabIndex={0} aria-label={goal.title} className="board-card" data-needs={status === 'needs'}
                onClick={() => onOpen(goal)} onKeyDown={(event) => { if (event.key === 'Enter') onOpen(goal); }}>
                <div className="flex items-start gap-2">
                  <span className="text-[var(--muted)]"><GoalTypeIcon type={goal.type || 'code'} /></span>
                  <strong>{goal.title}</strong>
                </div>
                <div className="board-meta">
                  <span className="truncate">{spaceName(goal.space_id)}{detail(goal) ? ` · ${detail(goal)}` : ''}</span>
                  {agent && <AgentIcon agent={agent} size="xs" />}
                </div>
                <div className="goal-stage" role="img" aria-label={`Progress ${stage(goal)} of 4`}>
                  {[1, 2, 3, 4].map((n) => <span key={n} data-on={n <= stage(goal)} />)}
                </div>
                {status === 'needs' && <p className="goal-need">{needsText(goal)}</p>}
              </div>;
            })}
          </div>
        </section>;
      })}
    </div>
  </main>;
}
