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

const SIZE = { sm: 'h-8', md: 'h-16', lg: 'h-40' };
const EDGE = { stroke: c('line'), strokeWidth: 0.8, strokeLinejoin: 'round' as const };
const SIDE = { fill: c('black'), opacity: 0.3 };
const TOP = { fill: c('white'), opacity: 0.32 };
const SOFT = { fill: c('black'), opacity: 0.12 };

/** A face in its colour with an optional light or dark wash on top. */
function Face({ d, fill, wash }: { d: string; fill: string; wash?: { fill: string; opacity: number } | string }) {
  return (
    <>
      <path d={d} fill={fill} style={EDGE} />
      {wash ? <path d={d} style={typeof wash === 'string' ? { fill: wash } : wash} /> : null}
    </>
  );
}

/** A round tube drawn with strokes: outline, colour, highlight on the lit side, shade on the other. */
function Tube({ d, color, width }: { d: string; color: string; width: number }) {
  const cap = { fill: 'none', strokeLinecap: 'round' as const };
  return (
    <>
      <path d={d} {...cap} stroke={c('line')} strokeWidth={width + 1.6} />
      <path d={d} {...cap} stroke={color} strokeWidth={width} />
      <path d={d} {...cap} stroke={c('black')} strokeOpacity="0.22" strokeWidth={width * 0.3} transform={`translate(${width * 0.28} 0.4)`} />
      <path d={d} {...cap} stroke={c('white')} strokeOpacity="0.4" strokeWidth={width * 0.22} transform={`translate(${-width * 0.24} -0.4)`} />
    </>
  );
}

function Arm({ side, color }: { side: 'l' | 'r'; color: string }) {
  const arm = side === 'l' ? 'M31 56 Q22 62 21.5 76' : 'M65 55 Q72 62 72 75';
  const wx = side === 'l' ? 21 : 72;
  return (
    <g className={`fig-arm fig-arm-${side}`}>
      <Tube d={`M${wx} 77 V81`} color={c('yellow')} width={4.6} />
      <path d={`M${wx - 4} 86 A4.3 4.3 0 1 1 ${wx + 4} 86`} fill="none" stroke={c('line')} strokeWidth="5.4" strokeLinecap="round" />
      <path d={`M${wx - 4} 86 A4.3 4.3 0 1 1 ${wx + 4} 86`} fill="none" stroke={c('yellow')} strokeWidth="3.8" strokeLinecap="round" />
      <path d={`M${wx - 3.6} 84 A4.3 4.3 0 0 1 ${wx} 81.7`} fill="none" stroke={c('white')} strokeOpacity="0.45" strokeWidth="1.2" strokeLinecap="round" />
      <Tube d={arm} color={color} width={12.5} />
    </g>
  );
}

function Top({ outfit, round }: { outfit: Outfit; round: string }) {
  const fill = outfit.topColor;
  if (outfit.top === 'hair') {
    return (
      <g>
        <Face d="M27 35 C23 15 32 5 47 5 C61 5 69 12 67 30 L67 41 L62 43 L62 27 C60 21 55 18.5 49 18.5 C40 18.5 33 22 30 29 Z" fill={fill} wash={round} />
        <path d="M33 13 C38 9 46 8 53 10" fill="none" stroke={c('white')} strokeOpacity="0.3" strokeWidth="1.6" strokeLinecap="round" />
      </g>
    );
  }
  if (outfit.top === 'hardhat') {
    return (
      <g>
        <Face d="M18 22 C18 19 26 17.5 46 17.5 C66 17.5 75 19 75 22 C75 25 66 26.5 46 26.5 C26 26.5 18 25 18 22 Z" fill={fill} wash={round} />
        <Face d="M26 21 C26 9 35 3 46.5 3 C58 3 67 9 67 21 C60 23 33 23 26 21 Z" fill={fill} wash={round} />
        <path d="M44 3.3 H49 V21.8 H44 Z" style={SOFT} />
      </g>
    );
  }
  const f = outfit.top === 'hood' ? 54 : 45;
  return (
    <g>
      <Face d={`M24 ${f} V26 C24 10 34 3 46 3 C58 3 69 10 69 26 V${f} H62.5 V28 C62.5 22 58 18.5 52 18.5 H40 C34 18.5 29.5 22 29.5 28 V${f} Z`} fill={fill} wash={round} />
      {outfit.top === 'helmet' ? <path d="M43 3.3 H50 V17.5 H43 Z" fill={c('red')} /> : null}
      {outfit.top === 'hood' ? <path d="M62.5 30 L69 27 V52 L62.5 54 Z" style={SIDE} /> : null}
    </g>
  );
}

function Print({ outfit }: { outfit: Outfit }) {
  const white = c('white');
  if (outfit.print === 'jacket') {
    return (
      <g>
        <path d="M38 51 L44 62 L50 51 Z" fill={white} />
        <path d="M38 51 L41 60 M50 51 L47 60" stroke={c('line')} strokeWidth="1" />
        <path d="M44 62 V84 M28 72 H36 M52 72 H60" stroke={c('line')} strokeWidth="1.1" />
      </g>
    );
  }
  if (outfit.print === 'vest') {
    return (
      <g>
        <path d="M37 51 L44 60 L51 51 Z" fill={c('grey')} />
        <path d="M33 51.5 V84 M55 51.5 V84 M26 75 H62" stroke={white} strokeWidth="3" opacity="0.85" />
      </g>
    );
  }
  if (outfit.print === 'harness') {
    return (
      <g>
        <path d="M33 51.5 L40 84 M55 51.5 L48 84" stroke={white} strokeWidth="3" />
        <path d="M39 63 H49 V71 H39 Z" fill={c('grey')} style={EDGE} />
      </g>
    );
  }
  return (
    <g>
      <path d="M41 52 V61 M47 52 V61" stroke={white} strokeWidth="1.4" strokeLinecap="round" />
      <path d="M30 74 H58 L60 84 H28 Z" style={SOFT} />
    </g>
  );
}

/** The agent as a 2.5D block figure seen from the front left: lit from the top left, side faces in shade. */
export function AgentFigure({ mood = 'idle', size = 'md', className = '' }: { mood?: FigureMood; size?: keyof typeof SIZE; className?: string }) {
  const outfit = FIGURE_OUTFITS.find((o) => o.id === useContext(FigureOutfitContext)) ?? FIGURE_OUTFITS[0];
  const uid = useId().replace(/[^a-zA-Z0-9]/g, '');
  const round = `url(#rd${uid})`;
  const plane = `url(#pl${uid})`;
  const ink = c('black');
  const yellow = c('yellow');
  const torso = 'M30 51 H58 L64 84 H24 Z';
  return (
    <svg viewBox="0 0 96 130" aria-hidden="true" className={`fig fig-${mood} w-auto shrink-0 ${SIZE[size]} ${className}`}>
      <defs>
        <linearGradient id={`rd${uid}`} x1="0" x2="1" y1="0" y2="0">
          <stop offset="0" stopColor={c('white')} stopOpacity="0.5" />
          <stop offset="0.3" stopColor={c('white')} stopOpacity="0.05" />
          <stop offset="0.7" stopColor={c('black')} stopOpacity="0.05" />
          <stop offset="1" stopColor={c('black')} stopOpacity="0.35" />
        </linearGradient>
        <linearGradient id={`pl${uid}`} x1="0" x2="0.4" y1="0" y2="1">
          <stop offset="0" stopColor={c('white')} stopOpacity="0.18" />
          <stop offset="1" stopColor={c('black')} stopOpacity="0.16" />
        </linearGradient>
      </defs>
      <ellipse cx="49" cy="123" rx="30" ry="4" fill={ink} opacity="0.16" />
      <g className="fig-body">
        <Face d="M64 91 L71 88 V117 L64 120 Z" fill={outfit.legs} wash={SIDE} />
        <Face d="M24 91 H43 V120 H24 Z" fill={outfit.legs} wash={plane} />
        <Face d="M45 91 H64 V120 H45 Z" fill={outfit.legs} wash={plane} />
        <path d="M24 113 H43 V120 H24 Z M45 113 H64 V120 H45 Z" style={SOFT} />
        <path d="M24 113 H43 M45 113 H64" stroke={c('line')} strokeWidth="0.8" />
        <Face d="M64 84 L71 81 V88 L64 91 Z" fill={outfit.legs} wash={SIDE} />
        <Face d="M24 84 H64 V91 H24 Z" fill={outfit.legs} wash={plane} />
        <path d="M42 91 H46 V96 H42 Z" fill={outfit.legs} style={EDGE} />
        <Arm side="r" color={outfit.arms} />
        <Face d="M58 51 L65 48 L71 81 L64 84 Z" fill={outfit.torso} wash={SIDE} />
        <Face d="M30 51 L37 48 H65 L58 51 Z" fill={outfit.torso} wash={TOP} />
        <Face d={torso} fill={outfit.torso} />
        <Print outfit={outfit} />
        <path d={torso} style={{ fill: plane }} />
        <Arm side="l" color={outfit.arms} />
        <Face d="M40 45 H53 V50.5 C53 52 40 52 40 50.5 Z" fill={yellow} wash={round} />
        <Face d="M29 16 V40 Q29 46 35.5 46 H56.5 Q63 46 63 40 V16 Z" fill={yellow} wash={round} />
        <Face d="M29 16 C29 13.5 37 11.5 46 11.5 C55 11.5 63 13.5 63 16 C63 18.5 55 20.5 46 20.5 C37 20.5 29 18.5 29 16 Z" fill={yellow} wash={TOP} />
        <Face d="M39 9 V14 C39 15.6 53 15.6 53 14 V9 Z" fill={yellow} wash={round} />
        <Face d="M39 9 C39 7.6 53 7.6 53 9 C53 10.4 39 10.4 39 9 Z" fill={yellow} wash={TOP} />
        <ellipse cx="33.5" cy="27" rx="2.2" ry="6" style={TOP} />
        <path d="M35.5 27 Q38.5 25.3 41.5 27 M47 27 Q50 25.3 53 27" fill="none" stroke={ink} strokeWidth="1.3" strokeLinecap="round" />
        <g className="fig-eyes">
          <ellipse cx="38.5" cy="31.5" rx="2" ry="2.6" fill={ink} />
          <ellipse cx="50" cy="31.5" rx="2" ry="2.6" fill={ink} />
          <circle cx="39.1" cy="30.6" r="0.6" fill={c('white')} />
          <circle cx="50.6" cy="30.6" r="0.6" fill={c('white')} />
        </g>
        <path d="M36.5 37 Q44 43.5 51.5 37" fill="none" stroke={ink} strokeWidth="1.7" strokeLinecap="round" />
        <Top outfit={outfit} round={round} />
      </g>
    </svg>
  );
}
