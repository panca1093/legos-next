import { createContext, useContext, useId } from 'react';

export type FigureMood = 'still' | 'idle' | 'wave' | 'work';
export type FigureOutfit = 'builder' | 'scientist' | 'inspector' | 'captain';

interface Outfit {
  id: FigureOutfit;
  label: string;
  top: 'hardhat' | 'wildhair' | 'flatcap' | 'captainhat';
  topColor: string;
  torso: string;
  arms: string;
  legs: string;
  print: 'vest' | 'labcoat' | 'trench' | 'captain';
  glasses?: boolean;
}

const c = (name: string) => `var(--fig-${name})`;
export const FIGURE_OUTFITS: Outfit[] = [
  { id: 'builder', label: 'Builder', top: 'hardhat', topColor: c('white'), torso: c('orange'), arms: c('grey'), legs: c('black'), print: 'vest' },
  { id: 'scientist', label: 'Scientist', top: 'wildhair', topColor: c('grey'), torso: c('white'), arms: c('white'), legs: c('black'), print: 'labcoat', glasses: true },
  { id: 'inspector', label: 'Inspector', top: 'flatcap', topColor: c('brown'), torso: c('tan'), arms: c('tan'), legs: c('brown'), print: 'trench' },
  { id: 'captain', label: 'Captain', top: 'captainhat', topColor: c('white'), torso: c('blue'), arms: c('blue'), legs: c('black'), print: 'captain' },
];

/** Which outfit every AgentFigure below draws. */
export const FigureOutfitContext = createContext<FigureOutfit>('builder');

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
  if (outfit.top === 'hardhat') {
    return (
      <g>
        <Face d="M18 22 C18 19 26 17.5 46 17.5 C66 17.5 75 19 75 22 C75 25 66 26.5 46 26.5 C26 26.5 18 25 18 22 Z" fill={fill} wash={round} />
        <Face d="M26 21 C26 9 35 3 46.5 3 C58 3 67 9 67 21 C60 23 33 23 26 21 Z" fill={fill} wash={round} />
        <path d="M44 3.3 H49 V21.8 H44 Z" style={SOFT} />
      </g>
    );
  }
  if (outfit.top === 'wildhair') {
    return (
      <Face
        d="M27 33 L21 27 L27 24 L22 16 L31 16 L29 7 L38 11 L43 3 L48 10 L55 4 L57 12 L66 9 L64 17 L72 20 L66 25 L70 31 L64 32 L63 24 C60 20 54 18.5 46 18.5 C38 18.5 33 20 30 24 Z"
        fill={fill}
        wash={round}
      />
    );
  }
  if (outfit.top === 'flatcap') {
    return (
      <g>
        <Face d="M26 22 C25 11 34 5 47 5 C60 5 68 10 68 19 L67 23 C58 20 36 20 26 22 Z" fill={fill} wash={round} />
        <Face d="M24 23 Q44 16 66 21 L62 26 Q44 21.5 27 27.5 Z" fill={fill} wash={SIDE} />
        <path d="M36 8 C41 6 50 6 56 8" fill="none" stroke={c('line')} strokeWidth="0.9" />
      </g>
    );
  }
  return (
    <g>
      <Face d="M28 13 V20 C28 22.5 64 22.5 64 20 V13 Z" fill={c('black')} wash={round} />
      <Face d="M24 11 C24 6 34 2.5 46 2.5 C58 2.5 68 6 68 11 C68 14.5 58 16 46 16 C34 16 24 14.5 24 11 Z" fill={fill} wash={round} />
      <Face d="M28 20 Q46 26.5 64 20 L62 24.5 Q46 30.5 30 24.5 Z" fill={c('black')} wash={TOP} />
      <circle cx="46" cy="17.8" r="2.6" fill={c('yellow')} style={EDGE} />
    </g>
  );
}

function Glasses() {
  return (
    <g fill={c('white')} fillOpacity="0.25" stroke={c('black')} strokeWidth="1.3">
      <circle cx="38.5" cy="31.5" r="4.6" />
      <circle cx="50" cy="31.5" r="4.6" />
      <path d="M43.1 31 H45.4 M33.9 30.5 L30 29.5 M54.6 30.5 L62 29" fill="none" />
    </g>
  );
}

function Print({ outfit }: { outfit: Outfit }) {
  const white = c('white');
  const line = c('line');
  if (outfit.print === 'vest') {
    return (
      <g>
        <path d="M37 51 L44 60 L51 51 Z" fill={c('grey')} />
        <path d="M33 51.5 V84 M55 51.5 V84 M26 75 H62" stroke={white} strokeWidth="3" opacity="0.85" />
      </g>
    );
  }
  if (outfit.print === 'labcoat') {
    return (
      <g>
        <path d="M37.5 51 L44 68 L50.5 51 Z" fill={c('blue')} />
        <path d="M43 52 H45 L46.3 63 L44 66.5 L41.7 63 Z" fill={c('red')} />
        <path d="M37.5 51 L44 68 L50.5 51 M44 68 V84" fill="none" stroke={line} strokeWidth="1" />
        <path d="M50 69 H58 V76 H50 Z" fill="none" stroke={line} strokeWidth="1" />
        <path d="M52.5 69.5 V66 M55.5 69.5 V65.5" stroke={c('blue')} strokeWidth="1.5" strokeLinecap="round" />
      </g>
    );
  }
  if (outfit.print === 'trench') {
    return (
      <g>
        <path d="M38 51 L44 59 L50 51 Z" fill={white} />
        <path d="M33 51 L41.5 63 L38 51 Z M55 51 L46.5 63 L50 51 Z" style={SOFT} />
        <path d="M25.5 71 H62.5 V75.5 H25 Z" fill={c('brown')} />
        <path d="M42 70.5 H47 V76 H42 Z" fill="none" stroke={c('yellow')} strokeWidth="1.2" />
        {[37, 51].map((x) => [64, 80].map((y) => <circle key={`${x}${y}`} cx={x} cy={y} r="1.1" fill={c('brown')} />))}
      </g>
    );
  }
  return (
    <g>
      <path d="M39 51 L44 59 L49 51 Z" fill={white} />
      <path d="M43 52 H45 L45.6 58 L44 60 L42.4 58 Z" fill={c('black')} />
      <path d="M44 59 V84" stroke={line} strokeWidth="1" />
      {[38, 50].map((x) => [64, 70, 76].map((y) => <circle key={`${x}${y}`} cx={x} cy={y} r="1.3" fill={c('yellow')} style={EDGE} />))}
      <path d="M25.5 79 H62.5" stroke={c('yellow')} strokeWidth="1.6" />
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
        {outfit.glasses ? <Glasses /> : null}
        <Top outfit={outfit} round={round} />
      </g>
    </svg>
  );
}
