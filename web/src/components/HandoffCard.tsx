import { useState } from 'react';
import { AgentMark, Button, Status } from 'virtual:legos-design-system';
import type { Schema } from '../lib/client';

type Props = {
  handoff?: Schema['Handoff'];
  onAccept: (id: string) => Promise<void>;
  onDecline: (id: string) => Promise<void>;
};

export function HandoffCard({ handoff, onAccept, onDecline }: Props) {
  const [busy, setBusy] = useState(false);

  if (!handoff) {
    return <div className="lx-card"><div className="lx-card-body"><p className="handoff-brief">Loading handoff offer…</p></div></div>;
  }

  const pending = handoff.state === 'pending';
  const target = handoff.model_id ? `${handoff.engine_name} · ${handoff.model_id}` : handoff.engine_name;

  const statusNode = pending
    ? <Status state="needs" />
    : handoff.state === 'declined'
      ? <Status state="failed">Declined</Status>
      : handoff.issue_status === 'done'
        ? <Status state="done">Completed</Status>
        : handoff.issue_status === 'blocked'
          ? <Status state="failed">Blocked</Status>
          : <Status state="working">Running</Status>;

  async function act(fn: (id: string) => Promise<void>) {
    if (!handoff || busy) return;
    setBusy(true);
    try {
      await fn(handoff.id);
    } finally {
      setBusy(false);
    }
  }

  return <div className={`lx-card${pending ? ' lx-card-needs' : ''}`} data-testid="handoff-card" data-state={handoff.state}>
    <div className="lx-card-head">
      {statusNode}
      <span className="lx-card-title">{handoff.title}</span>
      <AgentMark name={handoff.engine_name} size="sm" />
    </div>
    <div className="lx-card-body">
      <div className="lx-cmd"><b>handoff </b>{target}</div>
      <div className="handoff-brief">{handoff.brief}</div>
      {handoff.summary && <div className="handoff-meta">{handoff.summary}</div>}
      {handoff.reason && <p className="form-error">{handoff.reason}</p>}
    </div>
    {pending && <div className="lx-card-foot">
      <Button variant="accent" size="sm" icon="check" disabled={busy} onClick={() => void act(onAccept)}>Accept</Button>
      <span className="flex-1" />
      <Button variant="danger" size="sm" disabled={busy} onClick={() => void act(onDecline)}>Decline</Button>
    </div>}
  </div>;
}
