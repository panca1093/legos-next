import type { Schema } from './client';

/** The platform and the name under which this app or browser is listed as a device. */
export function describeDevice(userAgent: string, platform: string, app: boolean): { platform: Platform; name: string } {
  const [os, label]: [Platform, string] = /iPhone|iPad/.test(userAgent) ? ['ios', /iPad/.test(userAgent) ? 'iPad' : 'iPhone']
    : /Android/.test(userAgent) ? ['android', 'Android']
      : /mac/i.test(platform) ? ['macos', 'Mac']
        : /win/i.test(platform) ? ['windows', 'Windows']
          : ['cli', /linux/i.test(platform) ? 'Linux' : ''];
  // Edge also says Chrome and Safari, and Chrome also says Safari, so the order matters.
  const browser = app ? 'Legos Studio' : /Edg(e|A|iOS)?\//.test(userAgent) ? 'Edge' : /Firefox|FxiOS/.test(userAgent) ? 'Firefox'
    : /Chrome|CriOS/.test(userAgent) ? 'Chrome' : /Safari/.test(userAgent) ? 'Safari' : 'Browser';
  return { platform: os, name: label ? `${browser} on ${label}` : browser };
}

export type Platform = 'macos' | 'windows' | 'android' | 'ios' | 'cli';

/** When a device last used Studio, for its row in Settings. */
export function lastSeen(device: Pick<Schema['Device'], 'last_seen_at'>): string {
  if (!device.last_seen_at) return 'Never seen';
  const at = new Date(device.last_seen_at);
  return `Last seen ${at.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })} at ${at.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`;
}
