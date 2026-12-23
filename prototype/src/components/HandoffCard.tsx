import { ArrowRight, X } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { BTN } from './OnboardingV3';
import { AgentLine, DecisionCard, StatusChip } from './OrchestratorChat';
import { ENGINES } from '../data/initialData';
import type { AgentProfile, HandoffOffer } from '../types/studio';

export function HandoffCard({ offer, agent, spaceName, onAccept, onDecline, onOpen }: {
  offer: HandoffOffer;
  agent: AgentProfile;
  spaceName: string;
  onAccept: () => void;
  onDecline: () => void;
  onOpen: () => void;
}) {
  if (offer.state !== 'open') {
    const note = { working: `${agent.name} is working on it`, done: offer.result, failed: offer.error, declined: 'Declined' }[offer.state];
    return (
      <div className="flex items-center gap-3 rounded-ds-md bg-[var(--surface-2)] px-4 py-3 text-body-sm">
        <AgentIcon agent={agent} size="md" working={offer.state === 'working'} />
        <span className="min-w-0 flex-1 font-semibold text-[var(--ink)]">
          {offer.title}
          <span className="block font-normal text-[var(--muted)]">{note}</span>
        </span>
        {offer.state === 'done' ? <StatusChip status="accepted" done="Done" other="" /> : null}
        {offer.state === 'failed' ? <span className="inline-flex shrink-0 items-center gap-2 text-label text-[var(--danger)]"><X className="h-3.5 w-3.5" /> Failed</span> : null}
        {offer.sessionId ? (
          <button type="button" className={`${BTN.link} inline-flex shrink-0 items-center gap-1`} onClick={onOpen}>
            Open session <ArrowRight className="h-3.5 w-3.5" />
          </button>
        ) : null}
      </div>
    );
  }
  const accept = offer.newAgent ? 'Create and start' : agent.spaces.includes(spaceName) ? 'Start' : 'Add to space and start';
  return (
    <DecisionCard
      title={offer.title}
      status="open"
      chip={<StatusChip status="open" done="" other="" />}
      foot={<>
        <button type="button" className={BTN.accentSm} onClick={onAccept}>{accept}</button>
        <button type="button" className={BTN.quietSm} onClick={onDecline}>Decline</button>
      </>}
    >
      <p className="text-[var(--ink-2)]">{offer.summary}</p>
      <AgentLine figure={<AgentIcon agent={agent} size="md" />} name={agent.name} detail={`${agent.role} · ${ENGINES[agent.engine].name}`} note={offer.reason} />
    </DecisionCard>
  );
}
