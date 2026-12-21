import { createContext, useContext } from 'react';
import { ArrowLeft, ArrowRight } from 'lucide-react';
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

/** The ← character → carousel shared by first-run setup, the Hire drawer and the agent's own profile. */
export function CharacterCarousel({ value, onChange, size = 'md' }: { value: FigureOutfit; onChange: (value: FigureOutfit) => void; size?: 'sm' | 'md' }) {
  const position = Math.max(0, FIGURE_OUTFITS.findIndex((f) => f.id === value));
  const at = (by: number) => FIGURE_OUTFITS[(position + by + FIGURE_OUTFITS.length) % FIGURE_OUTFITS.length];
  const side = (by: number) => (
    <button type="button" aria-label={by < 0 ? 'Previous character' : 'Next character'} onClick={() => onChange(at(by).id)}
      className={`flex items-center gap-2 rounded-ds-md text-[var(--muted)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)] ${by > 0 ? 'flex-row-reverse' : ''}`}>
      {by < 0 ? <ArrowLeft className="h-4 w-4" /> : <ArrowRight className="h-4 w-4" />}
      <AgentFigure outfit={at(by).id} still className={`${size === 'sm' ? 'h-14 w-14' : 'h-20 w-20'} opacity-50 transition-opacity hover:opacity-100`} />
    </button>
  );
  return (
    <div className="flex flex-col items-center gap-2">
      <div role="group" aria-label="Character" className="flex items-center justify-center gap-2"
        onKeyDown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); onChange(at(e.key === 'ArrowLeft' ? -1 : 1).id); } }}>
        {side(-1)}
        <AgentFigure key={value} outfit={value} className={size === 'sm' ? 'h-28 w-28' : 'h-44 w-44'} />
        {side(1)}
      </div>
      <p aria-live="polite" className="text-label text-[var(--muted)]">{FIGURE_OUTFITS[position].label} · {position + 1} of {FIGURE_OUTFITS.length}</p>
    </div>
  );
}
