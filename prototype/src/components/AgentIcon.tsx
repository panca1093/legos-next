import { AgentFigure } from './AgentFigure';
import type { AgentProfile } from '../types/studio';

interface AgentIconProps {
  agent: AgentProfile;
  size?: 'xs' | 'sm' | 'md';
  showTooltip?: boolean;
  working?: boolean;
  className?: string;
}

export function AgentIcon({
  agent,
  size = 'sm',
  showTooltip = true,
  working = false,
  className = '',
}: AgentIconProps) {
  const boxClass =
    size === 'xs'
      ? 'h-4 w-4 rounded-ds-xs'
      : size === 'sm'
        ? 'h-5 w-5 rounded-ds-sm'
        : 'h-7 w-7 rounded-ds-md';

  const icon = (
    <span
      title={showTooltip ? `${agent.name} · ${agent.role}${working ? ' · working' : ''}` : undefined}
      aria-hidden="true"
      className={`inline-flex shrink-0 overflow-hidden bg-[var(--surface-2)] ${boxClass} ${working ? '' : className}`}
    >
      <AgentFigure outfit={agent.character} still className="h-full w-full" />
    </span>
  );
  if (!working) return icon;
  return (
    <span className={`relative inline-flex shrink-0 ${className}`}>
      {icon}
      <span
        aria-hidden="true"
        className="pointer-events-none absolute -inset-[3px] animate-spin rounded-full border-2 border-[var(--accent)] border-r-transparent border-b-transparent motion-reduce:animate-none"
      />
    </span>
  );
}
