import { createContext, useContext } from 'react';
import flyer from '../assets/agents/flyer.png';
import maker from '../assets/agents/maker.png';
import mechanic from '../assets/agents/mechanic.png';
import planner from '../assets/agents/planner.png';

export type FigureOutfit = 'mechanic' | 'planner' | 'flyer' | 'maker';

/** Agent characters rendered by design/agent-lineup (`lineup.py icons`). */
export const FIGURE_OUTFITS: { id: FigureOutfit; label: string; src: string }[] = [
  { id: 'mechanic', label: 'Mechanic', src: mechanic },
  { id: 'planner', label: 'Planner', src: planner },
  { id: 'flyer', label: 'Flyer', src: flyer },
  { id: 'maker', label: 'Maker', src: maker },
];

/** The orchestrator's character; every AgentFigure without its own `outfit` draws it. */
export const FigureOutfitContext = createContext<FigureOutfit>('mechanic');

const SIZE = { sm: 'h-8 w-8', md: 'h-16 w-16', lg: 'h-40 w-40' };

export function AgentFigure({ outfit, size = 'md', className = '' }: { outfit?: FigureOutfit; size?: keyof typeof SIZE; className?: string }) {
  const current = useContext(FigureOutfitContext);
  const figure = FIGURE_OUTFITS.find((o) => o.id === (outfit ?? current)) ?? FIGURE_OUTFITS[0];
  return <img src={figure.src} alt="" draggable={false} className={`shrink-0 select-none ${SIZE[size]} ${className}`} />;
}
