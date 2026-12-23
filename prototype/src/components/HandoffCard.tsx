import { ArrowRight, Play, Plus, UserPlus, X } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { MorphButton } from './MorphButton';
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
      <div className="flex w-full max-w-[480px] items-center gap-3 rounded-ds-md wrap-anywhere bg-[var(--surface-2)] px-4 py-3 text-body-sm">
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
  const [label, icon] = offer.newAgent ? ['Create and start', Plus] as const
    : agent.spaces.includes(spaceName) ? ['Start', Play] as const : ['Add to space and start', UserPlus] as const;
  return (
    <DecisionCard
      title={offer.title}
      status="open"
      chip={<StatusChip status="open" done="" other="" />}
      foot={<>
        <MorphButton tone="accentSm" icon={icon} label={label} onClick={onAccept} />
        <MorphButton className="ml-auto" icon={X} label="Decline" onClick={onDecline} />
      </>}
    >
      <p className="text-[var(--ink-2)]">{offer.summary}</p>
      <AgentLine figure={<AgentIcon agent={agent} size="md" />} name={agent.name} detail={[agent.role, ENGINES[agent.engine].name, offer.model].filter(Boolean).join(' · ')} note={offer.reason} />
    </DecisionCard>
  );
}
