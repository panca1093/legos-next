import type { Schema } from './client';

/** The platform and the name under which this app or browser is listed as a device. */
export function describeDevice(_userAgent: string, _platform: string, _app: boolean): { platform: Platform; name: string } {
  throw new Error('not built');
}

export type Platform = 'macos' | 'windows' | 'android' | 'ios' | 'cli';

/** When a device last used Studio, for its row in Settings. */
export function lastSeen(_device: Pick<Schema['Device'], 'last_seen_at'>): string {
  throw new Error('not built');
}
