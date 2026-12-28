import { useState } from 'react';
import { ArrowRight } from 'lucide-react';
import { Button, Status } from 'virtual:legos-design-system';
import { errorText, morphed, type Schema } from '../../lib/client';
import { AgentIcon, type CharacterId } from '../agents/AgentIcon';

type Props = {
  handoff?: Schema['Handoff'];
  onAccept: (id: string) => Promise<void>;
  onDecline: (id: string) => Promise<void>;
  onOpen: (sessionId: string) => void;
  onTask: (id: string) => void;
};

const START = { in_space: ['play', 'Start'], join: ['userPlus', 'Add to space and start'], new: ['plus', 'Create and start'] } as const;

export function HandoffCard({ handoff, onAccept, onDecline, onOpen, onTask }: Props) {
  const [busy, setBusy] = useState<'accept' | 'decline'>();
  const [error, setError] = useState('');

  if (!handoff) {
    return <div className="lx-card"><p className="lx-muted">Loading handoff offer…</p></div>;
  }

  const { id, agent, state, status, session_id: sessionId } = handoff;
  const figure = { name: agent.name, role: agent.role, character: agent.character as CharacterId | undefined };

  async function act(action: 'accept' | 'decline') {
    if (busy) return;
    setBusy(action);
    setError('');
    try {
      await morphed();
      await (action === 'accept' ? onAccept : onDecline)(id);
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(undefined);
    }
  }

  // The stream can deliver the decision before the button has landed; the offer stays until it has.
  if (state !== 'pending' && !busy) {
    const note = state === 'declined' ? 'Declined'
      : status === 'working' ? `${agent.name} is working on it`
      : status === 'done' ? handoff.result || `${agent.name} finished without a written reply`
      : status === 'failed' ? handoff.error
      : 'Handed off';
    return <div className="lx-card" data-testid="handoff-card" data-state={state}>
      <div className="flex items-center gap-3">
        <AgentIcon agent={figure} size="md" working={status === 'working'} />
        <div className="min-w-0 flex-1 break-words">
          <p className="font-semibold text-[var(--ink)]">{handoff.title}</p>
          <p className="line-clamp-3 text-[var(--muted)]">{note}</p>
        </div>
        {(status === 'done' || status === 'failed') && <Status state={status} />}
        {state === 'accepted' && <Button size="sm" variant="quiet" onClick={() => onTask(id)}>Open task</Button>}
        {sessionId && <button data-ds-raw="text link" type="button" onClick={() => onOpen(sessionId)}
          className="inline-flex shrink-0 items-center gap-1 rounded-ds-xs font-medium text-[var(--accent)] underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]">
          Open session <ArrowRight size={14} aria-hidden />
        </button>}
      </div>
    </div>;
  }

  const [icon, label] = START[agent.placement];

  return <div className="lx-card" data-testid="handoff-card" data-state={state}>
    <div className="lx-card-head">
      <span className="lx-card-title">{handoff.title}</span>
      <Status state="needs" />
    </div>
    <div className="lx-card-body">
      {handoff.summary && <p className="text-[var(--ink-2)]">{handoff.summary}</p>}
      <div className="flex items-center gap-3 text-[var(--muted)]">
        <AgentIcon agent={figure} size="md" />
        <div className="min-w-0">
          <div><span className="font-medium text-[var(--ink)]">{agent.name}</span>{[agent.role, agent.engine_name, handoff.model_id].filter(Boolean).map((text) => ` · ${text}`)}</div>
          {handoff.reason && <p>{handoff.reason}</p>}
        </div>
      </div>
      {error && <p role="alert" className="form-error">{error}</p>}
    </div>
    <div className="lx-card-foot">
      <Button variant="accent" size="sm" icon={icon} busy={busy === 'accept'} disabled={busy === 'decline'} onClick={() => void act('accept')}>{label}</Button>
      <Button className="ml-auto" size="sm" icon="x" busy={busy === 'decline'} disabled={busy === 'accept'} onClick={() => void act('decline')}>Decline</Button>
    </div>
  </div>;
}
