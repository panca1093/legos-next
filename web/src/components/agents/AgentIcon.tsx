import { AgentCharacter, Icon } from 'virtual:legos-design-system';
import type { Schema } from '../../lib/client';
import mechanic from '../../../../docs/design-system/assets/Agents/mechanic.png';
import mechanicAnim from '../../../../docs/design-system/assets/Agents/mechanic.webp';
import planner from '../../../../docs/design-system/assets/Agents/planner.png';
import plannerAnim from '../../../../docs/design-system/assets/Agents/planner.webp';
import flyer from '../../../../docs/design-system/assets/Agents/flyer.png';
import flyerAnim from '../../../../docs/design-system/assets/Agents/flyer.webp';
import maker from '../../../../docs/design-system/assets/Agents/maker.png';
import makerAnim from '../../../../docs/design-system/assets/Agents/maker.webp';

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

export function CharacterPicker({ value, onChange, size = 'md' }: {
  value: CharacterId;
  onChange: (value: CharacterId) => void;
  size?: 'sm' | 'md';
}) {
  const position = Math.max(0, characters.findIndex(c => c.id === value));
  const picked = characters[position];
  const turn = (by: number) => onChange(characters[(position + by + characters.length) % characters.length].id);
  const side = (by: number) => {
    const next = characters[(position + by + characters.length) % characters.length];
    return <button type="button" aria-label={by < 0 ? 'Previous character' : 'Next character'} onClick={() => turn(by)}
      className={`flex items-center gap-2 rounded-ds-md text-[var(--ink-muted)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)] ${by > 0 ? 'flex-row-reverse' : ''}`}>
      <Icon name={by < 0 ? 'arrowLeft' : 'arrowRight'} size={16} />
      <AgentCharacter src={next.src} still className={`${size === 'sm' ? 'h-14 w-14' : 'h-20 w-20'} opacity-50 transition-opacity hover:opacity-100`} />
    </button>;
  };
  return <div className="flex flex-col items-center gap-2">
    <div role="group" aria-label="Character" className="flex items-center justify-center gap-2"
      onKeyDown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); turn(e.key === 'ArrowLeft' ? -1 : 1); } }}>
      {side(-1)}
      <AgentCharacter key={value} src={picked.src} anim={picked.anim} className={size === 'sm' ? 'h-28 w-28' : 'h-44 w-44'} alt={picked.label} />
      {side(1)}
    </div>
    <p aria-live="polite" className="text-label text-[var(--ink-muted)]">{picked.label} · {position + 1} of {characters.length}</p>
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
