import { type Schema } from '../../lib/client';

export type Agent = Schema['Agent'];
export type AgentStats = Schema['AgentStats'];
export type Engine = Schema['Engine'];
export type Space = Schema['Space'];
export type Packet = Schema['Packet'];
export type PacketType = NonNullable<Packet['type']>;
export type Skill = Schema['SkillVersion'];
export type MemoryNote = Schema['MemoryNote'];

const AVATAR_TONES = [
  'bg-[var(--accent)] text-[var(--on-accent)]',
  'bg-[var(--deep)] text-[var(--on-deep)]',
  'bg-[var(--primary)] text-[var(--on-primary)]',
  'bg-[var(--accent-soft)] text-[var(--accent)]',
];

export function hasBudgetCap(value: number | string | null | undefined): boolean {
  if (value === null || value === undefined || value === '') return false;
  const parsed = typeof value === 'number' ? value : Number.parseFloat(value);
  return Number.isFinite(parsed);
}

export function usdAmount(value: number | string | null | undefined): number {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string') {
    const parsed = Number.parseFloat(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  return 0;
}

export function shortPacketId(id?: string): string {
  if (!id) return '';
  return id.length > 12 ? `pkt_…${id.slice(-6)}` : id;
}

export function shortTokens(tokens?: number | null): string {
  if (!tokens) return '';
  return tokens >= 1000 ? `${Math.round(tokens / 1000)}k tokens` : `${tokens} tokens`;
}

export function formatMs(ms: number | null | undefined): string {
  if (ms == null) return '—';
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${Math.round(ms)}ms`;
}

export function avatarTone(agents: Agent[], agent: Agent) {
  const idx = Math.max(
    0,
    agents.findIndex((a) => a.id === agent.id)
  );
  return AVATAR_TONES[idx % AVATAR_TONES.length];
}

export function getRuntimeStatus(ag: Agent) {
  if (ag.status === 'working') {
    return {
      label: 'Working',
      doing: ag.doing || 'Processing turn',
      tone: 'text-[var(--accent)]',
      spin: true,
    };
  }
  if (ag.status === 'waiting') {
    return {
      label: 'Needs approval',
      doing: ag.doing || 'Waiting for approval',
      tone: 'text-[var(--warn)]',
      spin: false,
    };
  }
  if (ag.ready === false) {
    return {
      label: 'Unverified',
      doing: 'Test engine in Settings',
      tone: 'text-[var(--ink-muted)]',
      spin: false,
    };
  }
  return {
    label: 'Idle',
    doing: 'Awaiting delegation',
    tone: 'text-[var(--ink-muted)]',
    spin: false,
  };
}
