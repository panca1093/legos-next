import { useState } from 'react';
import { ArrowRight, TriangleAlert } from 'lucide-react';
import type { Schema } from '../lib/client';

type Props = {
  handoff?: Schema['Handoff'];
  onAccept: (id: string) => Promise<void>;
  onDecline: (id: string) => Promise<void>;
};

export function HandoffCard({ handoff, onAccept, onDecline }: Props) {
  const [busy, setBusy] = useState(false);

  if (!handoff) {
    return <p className="permission-result">Loading handoff offer…</p>;
  }

  const target = handoff.model_id ? `${handoff.engine_name} · ${handoff.model_id}` : handoff.engine_name;

  async function act(fn: (id: string) => Promise<void>) {
    if (!handoff || busy) return;
    setBusy(true);
    try {
      await fn(handoff.id);
    } finally {
      setBusy(false);
    }
  }

  if (handoff.state !== 'pending') {
    const declined = handoff.state === 'declined';
    const blocked = handoff.issue_status === 'blocked';
    const label = declined
      ? `Declined · ${handoff.title}`
      : handoff.issue_status === 'done'
        ? `Completed on ${target} · ${handoff.title}`
        : blocked
          ? `Blocked on ${target} · ${handoff.reason || handoff.title}`
          : `Accepted · Running on ${target}`;
    return <div className="handoff-resolved" data-testid="handoff-card" data-state={handoff.state}>
      <p className="permission-result" data-rejected={declined || blocked}>{label}</p>
      {handoff.summary && <p className="handoff-result">{handoff.summary}</p>}
    </div>;
  }

  return <section className="permission-card" data-testid="handoff-card" data-state={handoff.state}>
    <div className="permission-head">
      <span className="flex items-center gap-2 font-semibold">
        <TriangleAlert size={16} aria-hidden /> Hand off to {target}?
      </span>
      <span className="handoff-target">{handoff.title}</span>
    </div>
    <div className="handoff-box">
      <ArrowRight size={14} aria-hidden />
      <span>{handoff.brief}</span>
    </div>
    <div className="flex flex-wrap items-center gap-2">
      <button className="primary-button" type="button" disabled={busy} onClick={() => void act(onAccept)}>Accept</button>
      <button className="ghost-button" type="button" disabled={busy} onClick={() => void act(onDecline)}>Decline</button>
    </div>
  </section>;
}
