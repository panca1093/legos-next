import { createContext, useContext, useId } from 'react';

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
const LINE = { stroke: c('line'), strokeWidth: 0.9, strokeLinejoin: 'round' as const };
const DARK = { fill: c('black'), opacity: 0.28 };
const SOFT = { fill: c('black'), opacity: 0.14 };
const LIGHT = { fill: c('white'), opacity: 0.28 };

/** A shape drawn in its colour, then shaded by `paint` (a gradient or a flat light or dark overlay). */
function Part({ d, fill, paint }: { d: string; fill: string; paint?: string | { fill: string; opacity: number } }) {
  return (
    <>
      <path d={d} fill={fill} style={LINE} />
      {paint ? <path d={d} style={typeof paint === 'string' ? { fill: paint } : paint} /> : null}
    </>
  );
}

const rr = (x: number, y: number, w: number, h: number, r: number) =>
  `M${x + r} ${y} H${x + w - r} A${r} ${r} 0 0 1 ${x + w} ${y + r} V${y + h - r} A${r} ${r} 0 0 1 ${x + w - r} ${y + h} H${x + r} A${r} ${r} 0 0 1 ${x} ${y + h - r} V${y + r} A${r} ${r} 0 0 1 ${x + r} ${y} Z`;

function Arm({ side, color, cyl }: { side: 'l' | 'r'; color: string; cyl: string }) {
  const [x, px, py, deg] = side === 'l' ? [16, 26, 51, 10] : [52, 55, 50, -10];
  const hx = x + 5.5;
  return (
    <g className={`fig-arm fig-arm-${side}`}>
      <g transform={`rotate(${deg} ${px} ${py})`}>
        <Part d={rr(hx - 2.2, 71, 4.4, 6.5, 1)} fill={c('yellow')} paint={cyl} />
        <path d={`M${hx - 3.3} 80 A3.8 3.8 0 1 1 ${hx + 3.3} 80`} fill="none" stroke={c('yellow')} strokeWidth="3.4" strokeLinecap="round" />
        <path d={`M${hx - 3.3} 80 A3.8 3.8 0 1 1 ${hx + 3.3} 80`} fill="none" stroke={c('black')} strokeOpacity="0.12" strokeWidth="1.2" strokeLinecap="round" transform="translate(0.8 0.6)" />
        <Part d={rr(x, 47, 11, 26, 5.5)} fill={color} paint={cyl} />
        {side === 'r' ? <path d={rr(x, 47, 11, 26, 5.5)} style={SOFT} /> : null}
      </g>
    </g>
  );
}

function Top({ outfit, cyl }: { outfit: Outfit; cyl: string }) {
  const fill = outfit.topColor;
  if (outfit.top === 'hair') {
    return <Part d="M20 33 C17 14 27 6 40 6 C53 6 60 13 57 30 C55 23 51 19 44 18 C36 17 29 20 25 26 L21.5 35 Z" fill={fill} paint={cyl} />;
  }
  if (outfit.top === 'hardhat') {
    return (
      <g>
        <Part d="M21 20 C21 9 30 3.5 39 3.5 C48 3.5 56 9 56 20 Z" fill={fill} paint={cyl} />
        <path d="M36.5 4 H41.5 V19.5 H36.5 Z" style={SOFT} />
        <Part d={rr(15.5, 19, 46, 5.5, 2.7)} fill={fill} paint={cyl} />
        <path d="M17 19.6 H60 L58 18 H19 Z" style={LIGHT} />
      </g>
    );
  }
  const f = outfit.top === 'hood' ? 49 : 42;
  return (
    <g>
      <Part d={`M18 ${f} V25 C18 10 28 4 38.5 4 C49 4 59 10 59 25 V${f} H54 V27 C54 21 50 18 45 18 H32 C27 18 23 21 23 27 V${f} Z`} fill={fill} paint={cyl} />
      {outfit.top === 'helmet' ? <path d="M35.5 4.6 H41.5 V17.5 H35.5 Z" fill={c('red')} /> : null}
    </g>
  );
}

function Print({ outfit }: { outfit: Outfit }) {
  const white = c('white');
  if (outfit.print === 'jacket') {
    return (
      <g>
        <path d="M33 48 L38.5 58 L44 48 Z" fill={white} />
        <path d="M38.5 58 V79 M24 68 H31 M46 68 H53" stroke={c('line')} strokeWidth="1.1" />
      </g>
    );
  }
  if (outfit.print === 'vest') {
    return (
      <g>
        <path d="M32.5 48 L38.5 57 L44.5 48 Z" fill={c('grey')} />
        <path d="M28 48.5 V79 M49 48.5 V79 M21.5 71 H56.5" stroke={white} strokeWidth="3" opacity="0.85" />
      </g>
    );
  }
  if (outfit.print === 'harness') {
    return (
      <g>
        <path d="M29 48.5 L35 79 M48 48.5 L42 79" stroke={white} strokeWidth="3" />
        <path d={rr(33.5, 59, 10, 8, 1.5)} fill={c('grey')} style={LINE} />
      </g>
    );
  }
  return (
    <g>
      <path d="M35.5 49 V57 M41.5 49 V57" stroke={white} strokeWidth="1.3" strokeLinecap="round" />
      <path d="M26 70 H51 L53 79 H24 Z" style={SOFT} />
    </g>
  );
}

/** The agent as a 2.5D block figure, seen three-quarters: front, side and top faces, cylinder shading on head and arms. */
export function AgentFigure({ mood = 'idle', size = 'md', className = '' }: { mood?: FigureMood; size?: keyof typeof SIZE; className?: string }) {
  const outfit = FIGURE_OUTFITS.find((o) => o.id === useContext(FigureOutfitContext)) ?? FIGURE_OUTFITS[0];
  const uid = useId().replace(/[^a-zA-Z0-9]/g, '');
  const cyl = `url(#cyl${uid})`;
  const plane = `url(#pl${uid})`;
  const ink = c('black');
  const torsoFront = 'M26 48 H51 L58 79 H20 Z';
  return (
    <svg viewBox="0 0 84 116" aria-hidden="true" className={`fig fig-${mood} w-auto shrink-0 ${SIZE[size]} ${className}`}>
      <defs>
        <linearGradient id={`cyl${uid}`} x1="0" x2="1" y1="0" y2="0">
          <stop offset="0" stopColor={c('white')} stopOpacity="0.45" />
          <stop offset="0.35" stopColor={c('white')} stopOpacity="0" />
          <stop offset="0.68" stopColor={c('black')} stopOpacity="0" />
          <stop offset="1" stopColor={c('black')} stopOpacity="0.34" />
        </linearGradient>
        <linearGradient id={`pl${uid}`} x1="0" x2="0.3" y1="0" y2="1">
          <stop offset="0" stopColor={c('white')} stopOpacity="0.16" />
          <stop offset="1" stopColor={c('black')} stopOpacity="0.14" />
        </linearGradient>
      </defs>
      <ellipse cx="42" cy="111.5" rx="25" ry="3.2" fill={ink} opacity="0.16" />
      <g className="fig-body">
        <Part d={rr(20, 86, 18, 24, 1.5)} fill={outfit.legs} paint={plane} />
        <Part d="M58 86 L63 84 V108 L58 110 Z" fill={outfit.legs} paint={DARK} />
        <Part d={rr(40, 86, 18, 24, 1.5)} fill={outfit.legs} paint={plane} />
        <path d="M20 105.5 H38 V110 H20 Z M40 105.5 H58 V110 H40 Z" style={SOFT} />
        <Part d="M58 79 L63 77 V84 L58 86 Z" fill={outfit.legs} paint={DARK} />
        <Part d="M20 79 L25 77 H63 L58 79 Z" fill={outfit.legs} paint={LIGHT} />
        <Part d={rr(20, 79, 38, 7, 1)} fill={outfit.legs} paint={plane} />
        <Arm side="r" color={outfit.arms} cyl={cyl} />
        <Part d="M51 48 L56 46 L63 77 L58 79 Z" fill={outfit.torso} paint={DARK} />
        <Part d="M26 48 L31 46 H56 L51 48 Z" fill={outfit.torso} paint={LIGHT} />
        <Part d={torsoFront} fill={outfit.torso} />
        <Print outfit={outfit} />
        <path d={torsoFront} style={{ fill: plane }} />
        <Arm side="l" color={outfit.arms} cyl={cyl} />
        <Part d={rr(31.5, 41, 14, 8, 1)} fill={c('yellow')} paint={cyl} />
        <Part d={rr(22, 13, 33, 30, 8)} fill={c('yellow')} paint={cyl} />
        <ellipse cx="28" cy="22" rx="2.6" ry="5.5" style={LIGHT} />
        <path d="M29 23.5 Q32 21.8 35 23.5 M40.5 23.5 Q43.5 21.8 46.5 23.5" fill="none" stroke={ink} strokeWidth="1.2" strokeLinecap="round" />
        <g className="fig-eyes">
          <ellipse cx="32" cy="28.5" rx="1.8" ry="2.4" fill={ink} />
          <ellipse cx="43.5" cy="28.5" rx="1.8" ry="2.4" fill={ink} />
        </g>
        <path d="M30.5 34.5 Q37.5 40.5 44.5 34.5" fill="none" stroke={ink} strokeWidth="1.6" strokeLinecap="round" />
        <Top outfit={outfit} cyl={cyl} />
      </g>
    </svg>
  );
}
