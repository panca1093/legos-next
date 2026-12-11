import { AgentFigure } from './AgentFigure';
import type { AgentProfile } from '../types/studio';

interface AgentIconProps {
  agent: AgentProfile;
  size?: 'xs' | 'sm' | 'md';
  showTooltip?: boolean;
  className?: string;
}

export function AgentIcon({
  agent,
  size = 'sm',
  showTooltip = true,
  className = '',
}: AgentIconProps) {
  const boxClass =
    size === 'xs'
      ? 'h-4 w-4 rounded-ds-xs'
      : size === 'sm'
        ? 'h-5 w-5 rounded-ds-sm'
        : 'h-7 w-7 rounded-ds-md';

  return (
    <span
      title={showTooltip ? `${agent.name} · ${agent.role}` : undefined}
      aria-hidden="true"
      className={`inline-flex shrink-0 overflow-hidden bg-[var(--surface-2)] ${boxClass} ${className}`}
    >
      <AgentFigure outfit={agent.character} still className="h-full w-full" />
    </span>
  );
}
