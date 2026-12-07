import {
  Compass,
  Feather,
  FlaskConical,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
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
  const Icon =
    agent.id === 'rhea'
      ? Compass
      : agent.id === 'kai'
        ? Terminal
        : agent.id === 'iris'
          ? ShieldCheck
          : agent.id === 'pip'
            ? Feather
            : /build|engineer/i.test(agent.role)
              ? Terminal
              : /writ/i.test(agent.role)
                ? Feather
                : FlaskConical;

  const boxClass =
    size === 'xs'
      ? 'h-4 w-4 rounded'
      : size === 'sm'
        ? 'h-5 w-5 rounded-md'
        : 'h-7 w-7 rounded-lg';

  const iconClass =
    size === 'xs'
      ? 'h-2.5 w-2.5'
      : size === 'sm'
        ? 'h-3 w-3'
        : 'h-3.5 w-3.5';

  return (
    <span
      title={showTooltip ? `${agent.name} · ${agent.role}` : undefined}
      aria-hidden="true"
      className={`inline-flex shrink-0 items-center justify-center ${boxClass} ${className}`}
      style={{
        backgroundColor: `${agent.color}1a`,
        color: agent.color,
      }}
    >
      <Icon className={iconClass} strokeWidth={2.1} />
    </span>
  );
}
