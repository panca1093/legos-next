export type FigureMood = 'still' | 'idle' | 'wave' | 'work';
export type FigurePalette = 'classic' | 'builder' | 'astro' | 'night';
export const FIGURE_PALETTES: { id: FigurePalette; label: string }[] = [
  { id: 'classic', label: 'Classic' },
  { id: 'builder', label: 'Builder' },
  { id: 'astro', label: 'Astronaut' },
  { id: 'night', label: 'Night' },
];

const SIZE = { sm: 'h-7', md: 'h-14', lg: 'h-32' };

/** The agent as a block figure. Colours come from the figs-<palette> class on an ancestor (classic by default). */
export function AgentFigure({ mood = 'idle', size = 'md', className = '' }: { mood?: FigureMood; size?: keyof typeof SIZE; className?: string }) {
  const head = { fill: 'var(--fig-head-c, var(--fig-yellow))', stroke: 'var(--fig-line)', strokeWidth: 1 };
  const torso = { fill: 'var(--fig-torso-c, var(--fig-red))', stroke: 'var(--fig-line)', strokeWidth: 1 };
  const legs = { fill: 'var(--fig-legs-c, var(--fig-blue))', stroke: 'var(--fig-line)', strokeWidth: 1 };
  return (
    <svg viewBox="0 0 60 80" aria-hidden="true" className={`fig fig-${mood} w-auto shrink-0 ${SIZE[size]} ${className}`}>
      <g className="fig-body">
        <rect x="15" y="52" width="14" height="24" rx="1.5" style={legs} />
        <rect x="31" y="52" width="14" height="24" rx="1.5" style={legs} />
        <rect x="15" y="47" width="30" height="6" rx="1" style={legs} />
        <g className="fig-arm fig-arm-l">
          <g transform="rotate(14 18 28)">
            <rect x="10" y="26" width="9" height="17" rx="4.5" style={torso} />
            <circle cx="14.5" cy="45.5" r="3.6" style={head} />
          </g>
        </g>
        <g className="fig-arm fig-arm-r">
          <g transform="rotate(-14 42 28)">
            <rect x="41" y="26" width="9" height="17" rx="4.5" style={torso} />
            <circle cx="45.5" cy="45.5" r="3.6" style={head} />
          </g>
        </g>
        <path d="M19 25 H41 L45 47 H15 Z" strokeLinejoin="round" style={torso} />
        <rect x="26" y="22" width="8" height="4" style={head} />
        <rect x="24.5" y="1" width="11" height="4.5" rx="1.2" style={head} />
        <rect x="19" y="4" width="22" height="19" rx="5.5" style={head} />
        <g className="fig-eyes">
          <circle cx="26" cy="12" r="1.7" fill="var(--fig-black)" />
          <circle cx="34" cy="12" r="1.7" fill="var(--fig-black)" />
        </g>
        <path d="M25 16.5 Q30 20.5 35 16.5" fill="none" stroke="var(--fig-black)" strokeWidth="1.4" strokeLinecap="round" />
      </g>
    </svg>
  );
}
