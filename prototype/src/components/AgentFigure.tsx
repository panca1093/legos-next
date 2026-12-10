import { createContext, useContext } from 'react';
import type { FigureOutfit } from '../types/studio';
import flyerAnim from '../assets/agents/flyer.webp';
import flyer from '../assets/agents/flyer.png';
import makerAnim from '../assets/agents/maker.webp';
import maker from '../assets/agents/maker.png';
import mechanicAnim from '../assets/agents/mechanic.webp';
import mechanic from '../assets/agents/mechanic.png';
import plannerAnim from '../assets/agents/planner.webp';
import planner from '../assets/agents/planner.png';

export type { FigureOutfit };

/** Agent characters rendered by design/agent-lineup: `lineup.py icons` (still) and `lineup.py animate` (loop). */
export const FIGURE_OUTFITS: { id: FigureOutfit; label: string; src: string; anim: string }[] = [
  { id: 'mechanic', label: 'Mechanic', src: mechanic, anim: mechanicAnim },
  { id: 'planner', label: 'Planner', src: planner, anim: plannerAnim },
  { id: 'flyer', label: 'Flyer', src: flyer, anim: flyerAnim },
  { id: 'maker', label: 'Maker', src: maker, anim: makerAnim },
];

/** The orchestrator's character; every AgentFigure without its own `outfit` draws it. */
export const FigureOutfitContext = createContext<FigureOutfit>('planner');

const SIZE = { sm: 'h-8 w-8', md: 'h-16 w-16', lg: 'h-40 w-40' };

export function AgentFigure({ outfit, size, still = false, className = '' }: { outfit?: FigureOutfit; size?: keyof typeof SIZE; still?: boolean; className?: string }) {
  const current = useContext(FigureOutfitContext);
  const figure = FIGURE_OUTFITS.find((o) => o.id === (outfit ?? current)) ?? FIGURE_OUTFITS[0];
  return (
    <picture className="contents">
      {still ? null : <source srcSet={figure.anim} media="(prefers-reduced-motion: no-preference)" />}
      <img src={figure.src} alt="" draggable={false} className={`shrink-0 select-none ${size ? SIZE[size] : ''} ${className}`} />
    </picture>
  );
}
