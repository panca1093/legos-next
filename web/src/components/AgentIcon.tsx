import { AgentCharacter } from 'virtual:legos-design-system';
import type { Schema } from '../lib/client';
import mechanic from '../../../design/system/assets/Agents/mechanic.png';
import mechanicAnim from '../../../design/system/assets/Agents/mechanic.webp';
import planner from '../../../design/system/assets/Agents/planner.png';
import plannerAnim from '../../../design/system/assets/Agents/planner.webp';
import flyer from '../../../design/system/assets/Agents/flyer.png';
import flyerAnim from '../../../design/system/assets/Agents/flyer.webp';
import maker from '../../../design/system/assets/Agents/maker.png';
import makerAnim from '../../../design/system/assets/Agents/maker.webp';

export const characters = [
  { id: 'mechanic', label: 'Mechanic', src: mechanic, anim: mechanicAnim },
  { id: 'planner', label: 'Planner', src: planner, anim: plannerAnim },
  { id: 'flyer', label: 'Flyer', src: flyer, anim: flyerAnim },
  { id: 'maker', label: 'Maker', src: maker, anim: makerAnim },
] as const;
export type CharacterId = typeof characters[number]['id'];

export function characterFor(agent: { character?: CharacterId | null; role?: string }) {
  const selected = characters.find(c => c.id === agent.character);
  if (selected) return selected;
  const role = agent.role || '';
  if (/lead|plan/i.test(role)) return characters[1];
  if (/review/i.test(role)) return characters[2];
  if (/writ|research/i.test(role)) return characters[3];
  return characters[0];
}

export function CharacterPicker({ value, onChange, className = '', darkSurface = false }: {
  value: CharacterId;
  onChange: (value: CharacterId) => void;
  className?: string;
  darkSurface?: boolean;
}) {
  return <div className={`flex gap-2 ${className}`} role="group" aria-label="Character">
    {characters.map(c => <button key={c.id} type="button" title={c.label} aria-label={c.label}
      aria-pressed={value === c.id} onClick={() => onChange(c.id)}
      className={`overflow-hidden rounded-full border-2 p-1 focus-visible:outline-2 focus-visible:outline-offset-2 ${darkSurface
        ? 'border-[var(--on-deep)]/20 bg-[var(--deep)] hover:border-[var(--deep-muted)] aria-pressed:border-[var(--deep-muted)] focus-visible:outline-[var(--deep-muted)]'
        : 'border-[var(--line)] hover:border-[var(--accent)] aria-pressed:border-[var(--accent)] focus-visible:outline-[var(--accent)]'}`}>
      <AgentCharacter src={c.src} still className="h-8 w-8" />
    </button>)}
  </div>;
}

const sizes = {
  xs: 'h-4 w-4 rounded-ds-xs',
  sm: 'h-5 w-5 rounded-ds-sm',
  md: 'h-7 w-7 rounded-ds-md',
  lg: 'h-10 w-10 rounded-ds-md',
  xl: 'h-24 w-24 rounded-full bg-[var(--accent-tint)]',
};

export function agentMarkProps(
  agent: Pick<Schema['Agent'], 'name' | 'role' | 'character'>,
  working = false,
) {
  const c = characterFor(agent);
  return {
    name: agent.name || 'Agent',
    character: { src: c.src, anim: c.anim },
    working,
  };
}

export function AgentIcon({ agent, size = 'sm', showTooltip = true, className = '', animate = false, working = false }: {
  agent: Pick<Schema['Agent'], 'name' | 'role' | 'character'>;
  size?: keyof typeof sizes;
  showTooltip?: boolean;
  className?: string;
  animate?: boolean;
  working?: boolean;
}) {
  const c = characterFor(agent);
  const icon = <span title={showTooltip ? `${agent.name} · ${agent.role || c.label}` : undefined} aria-hidden="true"
    className={`inline-flex shrink-0 overflow-hidden ${sizes[size]} ${className}`}>
    <AgentCharacter src={c.src} anim={c.anim} still={!animate} className="h-full w-full object-cover" />
  </span>;
  return working ? <span className="lx-agent-working">{icon}</span> : icon;
}
