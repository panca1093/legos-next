import { createContext, useContext } from 'react';

export type FigureMood = 'still' | 'idle' | 'wave' | 'work';
export type FigureOutfit = 'classic' | 'builder' | 'pilot' | 'night';

interface Outfit {
  id: FigureOutfit;
  label: string;
  top: 'hair' | 'hardhat' | 'helmet' | 'hood';
  topColor: string;
  torso: string;
  arms: string;
  legs: string;
  print: 'jacket' | 'vest' | 'harness' | 'hoodie';
}

const c = (name: string) => `var(--fig-${name})`;
export const FIGURE_OUTFITS: Outfit[] = [
  { id: 'classic', label: 'Classic', top: 'hair', topColor: c('brown'), torso: c('red'), arms: c('red'), legs: c('blue'), print: 'jacket' },
  { id: 'builder', label: 'Builder', top: 'hardhat', topColor: c('white'), torso: c('orange'), arms: c('grey'), legs: c('black'), print: 'vest' },
  { id: 'pilot', label: 'Pilot', top: 'helmet', topColor: c('white'), torso: c('blue'), arms: c('blue'), legs: c('blue'), print: 'harness' },
  { id: 'night', label: 'Night', top: 'hood', topColor: c('black'), torso: c('black'), arms: c('black'), legs: c('grey'), print: 'hoodie' },
];

/** Which outfit every AgentFigure below draws. */
export const FigureOutfitContext = createContext<FigureOutfit>('classic');

const SIZE = { sm: 'h-8', md: 'h-16', lg: 'h-36' };
const LINE = { stroke: c('line'), strokeWidth: 1, strokeLinejoin: 'round' as const };
const SHADE = { fill: c('black'), opacity: 0.14 };
const SHINE = { fill: c('white'), opacity: 0.3 };

function Arm({ side, color }: { side: 'l' | 'r'; color: string }) {
  const x = side === 'l' ? 18 : 51;
  const hx = x + 5.5;
  return (
    <g className={`fig-arm fig-arm-${side}`}>
      <g transform={side === 'l' ? 'rotate(10 27 51)' : 'rotate(-10 53 51)'}>
        <rect x={hx - 2} y="71" width="4" height="4" fill={c('yellow')} style={LINE} />
        <path d={`M${hx - 3.2} 79.5 A3.7 3.7 0 1 1 ${hx + 3.2} 79.5`} fill="none" stroke={c('yellow')} strokeWidth="3.2" strokeLinecap="round" />
        <rect x={x} y="48" width="11" height="25" rx="5.5" fill={color} style={LINE} />
      </g>
    </g>
  );
}

function Top({ outfit }: { outfit: Outfit }) {
  const fill = outfit.topColor;
  if (outfit.top === 'hair') {
    return <path d="M22 33 C19 15 28 7 41 7 C54 7 61 15 58 31 C56 24 52 20 45 19 C37 18 30 21 26 27 L23 35 Z" fill={fill} style={LINE} />;
  }
  if (outfit.top === 'hardhat') {
    return (
      <g>
        <path d="M23 21 C23 10 31 4.5 40 4.5 C49 4.5 57 10 57 21 Z" fill={fill} style={LINE} />
        <rect x="37" y="5" width="6" height="15.5" rx="2" style={SHADE} />
        <rect x="18" y="19.5" width="44" height="5" rx="2.5" fill={fill} style={LINE} />
      </g>
    );
  }
  const frame = outfit.top === 'hood' ? 49 : 42;
  return (
    <g>
      <path d={`M19 ${frame} V26 C19 11 29 5 40 5 C51 5 61 11 61 26 V${frame} H55.5 V28 C55.5 22 51.5 19 46 19 H34 C28.5 19 24.5 22 24.5 28 V${frame} Z`} fill={fill} style={LINE} />
      {outfit.top === 'helmet' ? <rect x="37" y="5.5" width="6" height="13" rx="1.5" fill={c('red')} /> : null}
    </g>
  );
}

function Print({ outfit }: { outfit: Outfit }) {
  const white = c('white');
  if (outfit.print === 'jacket') {
    return (
      <g>
        <path d="M34.5 48 L40 59 L45.5 48 Z" fill={white} />
        <path d="M40 59 V79 M25.5 68 H32.5 M47.5 68 H54.5" stroke={c('line')} strokeWidth="1.1" />
      </g>
    );
  }
  if (outfit.print === 'vest') {
    return (
      <g>
        <path d="M34 48 L40 57 L46 48 Z" fill={c('grey')} />
        <path d="M29.5 48.5 V79 M50.5 48.5 V79 M22.5 71 H57.5" stroke={white} strokeWidth="3" opacity="0.85" />
      </g>
    );
  }
  if (outfit.print === 'harness') {
    return (
      <g>
        <path d="M30 48.5 L36 79 M50 48.5 L44 79" stroke={white} strokeWidth="3" />
        <rect x="35" y="59" width="10" height="8" rx="1.5" fill={c('grey')} style={LINE} />
      </g>
    );
  }
  return (
    <g>
      <path d="M37 49 V57 M43 49 V57" stroke={white} strokeWidth="1.3" strokeLinecap="round" />
      <path d="M27.5 70 H52.5 L54.5 79 H25.5 Z" style={SHADE} />
    </g>
  );
}

/** The agent as a block figure: idle blinks and breathes, wave greets, work moves both arms. */
export function AgentFigure({ mood = 'idle', size = 'md', className = '' }: { mood?: FigureMood; size?: keyof typeof SIZE; className?: string }) {
  const outfit = FIGURE_OUTFITS.find((o) => o.id === useContext(FigureOutfitContext)) ?? FIGURE_OUTFITS[0];
  const ink = c('black');
  return (
    <svg viewBox="0 0 80 114" aria-hidden="true" className={`fig fig-${mood} w-auto shrink-0 ${SIZE[size]} ${className}`}>
      <g className="fig-body">
        <rect x="20" y="84" width="19" height="27" rx="1.5" fill={outfit.legs} style={LINE} />
        <rect x="41" y="84" width="19" height="27" rx="1.5" fill={outfit.legs} style={LINE} />
        <rect x="20" y="105" width="19" height="6" style={SHADE} />
        <rect x="41" y="105" width="19" height="6" style={SHADE} />
        <rect x="20" y="79" width="40" height="6.5" rx="1" fill={outfit.legs} style={LINE} />
        <rect x="37.5" y="85.5" width="5" height="4" fill={outfit.legs} style={LINE} />
        <Arm side="l" color={outfit.arms} />
        <Arm side="r" color={outfit.arms} />
        <path d="M27 48 H53 L60 79 H20 Z" fill={outfit.torso} style={LINE} />
        <Print outfit={outfit} />
        <path d="M48.5 48.5 H53 L59.5 78.5 H53 Z" style={SHADE} />
        <rect x="33" y="42" width="14" height="7" fill={c('yellow')} style={LINE} />
        <rect x="24" y="14" width="32" height="30" rx="7.5" fill={c('yellow')} style={LINE} />
        <ellipse cx="29.5" cy="23" rx="2.6" ry="5" style={SHINE} />
        <path d="M31 24.5 Q34 22.8 37 24.5 M43 24.5 Q46 22.8 49 24.5" fill="none" stroke={ink} strokeWidth="1.2" strokeLinecap="round" />
        <g className="fig-eyes">
          <ellipse cx="34" cy="29.5" rx="1.8" ry="2.4" fill={ink} />
          <ellipse cx="46" cy="29.5" rx="1.8" ry="2.4" fill={ink} />
        </g>
        <path d="M33 35.5 Q40 41.5 47 35.5" fill="none" stroke={ink} strokeWidth="1.6" strokeLinecap="round" />
        <Top outfit={outfit} />
      </g>
    </svg>
  );
}
