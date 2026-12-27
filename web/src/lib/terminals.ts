import type { Schema } from './client';

export type OpenTerminal = Schema['OpenTerminal'];
type Named = { id: string; label: string };

/** The terminal to go on with in this folder: the last one that was opened there and still runs. */
export function resumeIn(items: OpenTerminal[], folder: string | undefined): OpenTerminal | undefined {
  const here = items.filter((item) => item.state === 'running' && folder && (item.worktree_id === folder || item.source_id === folder));
  return here.sort((a, b) => b.created_at.localeCompare(a.created_at))[0];
}

export function openFor(since: string, now: number): string {
  const minutes = Math.max(0, Math.floor((now - Date.parse(since)) / 60_000));
  if (minutes < 1) return 'now';
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours} h` : `${Math.floor(hours / 24)} d`;
}

/** What the list says about a terminal. Another device is named, this one is not. */
export function describe(item: OpenTerminal, places: Named[], devices: Schema['Device'][], me: string, now: number) {
  const place = places.find(({ id }) => id === item.worktree_id || id === item.source_id)?.label;
  const other = item.device_id && item.device_id !== me ? devices.find(({ id }) => id === item.device_id)?.name : undefined;
  return {
    name: item.command || item.title,
    busy: Boolean(item.command),
    place: place || item.cwd.split('/').at(-1) || item.cwd,
    from: other,
    since: openFor(item.created_at, now),
  };
}
