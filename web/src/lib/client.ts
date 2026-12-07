import { invoke, isTauri } from '@tauri-apps/api/core';
import type { components } from './schema';

export type Schema = components['schemas'];
export type Pairing = { origin: string; token: string; deviceId: string };
export type Page<T> = { items?: T[]; next_cursor?: string | null };
export type Snapshot<T> = { data: T; seq: number; etag: string | null };

export function daemonUrl(input: string) {
  const url = new URL(input.includes('://') ? input : `http://${input}`);
  if (url.username || url.password || url.pathname !== '/' || url.search || url.hash) {
    throw new Error('Enter the daemon URL with its port');
  }
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && ['localhost', '127.0.0.1'].includes(url.hostname))) {
    throw new Error('Use HTTPS for a remote daemon');
  }
  return url.origin;
}

export class ApiError extends Error {
  constructor(readonly status: number, readonly problem: Schema['Problem']) {
    super(problem.detail || problem.title || `Daemon request failed (${status})`);
  }
}

export class Client {
  constructor(readonly origin: string, private readonly token?: string) {}

  async request<T>(path: string, method = 'GET', body?: unknown, headers?: HeadersInit): Promise<Snapshot<T>> {
    const options = new Headers(headers);
    if (this.token) options.set('authorization', `Bearer ${this.token}`);
    if (body !== undefined) options.set('content-type', 'application/json');
    const response = await fetch(`${this.origin}/api/v1${path}`, {
      method, headers: options, redirect: 'error',
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) {
      const problem = await response.json().catch(() => ({}));
      throw new ApiError(response.status, problem);
    }
    return {
      data: response.status === 204 ? undefined : await response.json(),
      seq: Number(response.headers.get('x-event-seq') || 0),
      etag: response.headers.get('etag'),
    };
  }
}

const PAIRING_KEY = 'legos.pairing';

export function attachRepository(api: Client, spaceId: string, path: string, name = '') {
  const root = path.trim();
  return api.request<Schema['Source']>(`/spaces/${spaceId}/sources`, 'POST', {
    kind: 'repo', path: root, name: name.trim() || root.split('/').filter(Boolean).at(-1) || root,
  });
}

export async function loadPairing(): Promise<Pairing | null> {
  const value = isTauri() ? await invoke<string | null>('load_pairing') : sessionStorage.getItem(PAIRING_KEY);
  if (!value) return null;
  const record = JSON.parse(value) as Pairing;
  return { ...record, origin: daemonUrl(record.origin) };
}

export async function savePairing(value: Pairing) {
  const serialized = JSON.stringify(value);
  if (isTauri()) await invoke('save_pairing', { value: serialized });
  else sessionStorage.setItem(PAIRING_KEY, serialized);
}

export async function clearPairing() {
  if (isTauri()) await invoke('clear_pairing');
  else sessionStorage.removeItem(PAIRING_KEY);
}

export function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
