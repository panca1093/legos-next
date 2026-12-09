export type FigureMood = 'still' | 'idle' | 'wave' | 'work';

const SIZE = { sm: 'h-7', md: 'h-12', lg: 'h-28' };

/** The agent as a block figure: idle blinks, wave greets, work moves the arms. */
export function AgentFigure({ mood = 'idle', size = 'md', className = '' }: { mood?: FigureMood; size?: keyof typeof SIZE; className?: string }) {
  const line = 'var(--line-strong)';
  return (
    <svg viewBox="0 0 48 64" aria-hidden="true" className={`fig fig-${mood} w-auto shrink-0 ${SIZE[size]} ${className}`}>
      <g className="fig-body">
        <rect x="19" y="2" width="10" height="4" rx="1.5" fill="var(--surface-3)" stroke={line} strokeWidth="1.2" />
        <rect x="13" y="5" width="22" height="17" rx="5" fill="var(--surface-3)" stroke={line} strokeWidth="1.2" />
        <g className="fig-eyes">
          <circle cx="20" cy="12.5" r="1.6" fill="var(--ink)" />
          <circle cx="28" cy="12.5" r="1.6" fill="var(--ink)" />
        </g>
        <path d="M20 16.5 Q24 19.5 28 16.5" fill="none" stroke="var(--ink)" strokeWidth="1.3" strokeLinecap="round" />
        <rect x="21" y="22" width="6" height="3" fill="var(--surface-3)" stroke={line} strokeWidth="1.2" />
        <path d="M14 25 H34 L37 44 H11 Z" fill="var(--accent)" stroke={line} strokeWidth="1.2" strokeLinejoin="round" />
        <g className="fig-arm fig-arm-l">
          <rect x="6" y="26" width="7" height="14" rx="3" fill="var(--accent)" stroke={line} strokeWidth="1.2" />
          <circle cx="9.5" cy="42" r="2.6" fill="var(--surface-3)" stroke={line} strokeWidth="1.2" />
        </g>
        <g className="fig-arm fig-arm-r">
          <rect x="35" y="26" width="7" height="14" rx="3" fill="var(--accent)" stroke={line} strokeWidth="1.2" />
          <circle cx="38.5" cy="42" r="2.6" fill="var(--surface-3)" stroke={line} strokeWidth="1.2" />
        </g>
        <rect x="11" y="44" width="26" height="4" fill="var(--primary)" />
        <rect x="12" y="48" width="11" height="14" rx="1.5" fill="var(--primary)" />
        <rect x="25" y="48" width="11" height="14" rx="1.5" fill="var(--primary)" />
      </g>
    </svg>
  );
}
