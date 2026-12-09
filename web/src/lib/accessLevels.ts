import type { Schema } from './client';

export type AccessLevel = Schema['AccessLevel'];

export const ACCESS_LEVELS: { id: AccessLevel; label: string; desc: string; icon: 'compass' | 'file' | 'zap' }[] = [
  { id: 'plan', label: 'Plan', desc: 'Reads and plans; edits nothing', icon: 'compass' },
  { id: 'accept-edits', label: 'Accept edits', desc: 'Edits freely; commands still ask', icon: 'file' },
  { id: 'full-access', label: 'Full access', desc: 'Runs everything without asking', icon: 'zap' },
];

export const accessLabel = (level: AccessLevel) => ACCESS_LEVELS.find((item) => item.id === level)?.label ?? level;
