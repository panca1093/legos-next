import {
  Compass,
  Feather,
  FlaskConical,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import type { Schema } from '../lib/client';

interface AgentIconProps {
  agent: Pick<Schema['Agent'], 'name' | 'role'>;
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
  const role = agent.role || '';
  const Icon = /lead|plan/i.test(role) ? Compass : /review/i.test(role) ? ShieldCheck
    : /build|engineer/i.test(role) ? Terminal : /writ|research/i.test(role) ? Feather : FlaskConical;

  const boxClass =
    size === 'xs'
      ? 'h-4 w-4 rounded-ds-xs'
      : size === 'sm'
        ? 'h-5 w-5 rounded-ds-sm'
        : 'h-7 w-7 rounded-ds-md';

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
        backgroundColor: "var(--accent-tint)",
        color: "var(--accent)",
      }}
    >
      <Icon className={iconClass} strokeWidth={2.1} />
    </span>
  );
}
