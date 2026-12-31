import { invoke, isTauri } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import { describeDevice } from './device.ts';
import type { components } from './schema';

export type Schema = components['schemas'];
export type Pairing = { origin: string; token: string; deviceId: string; id?: string; name?: string; kind?: 'local' | 'remote' };
export type PairedNode = {
  id: string;
  name: string;
  kind: 'local' | 'remote';
  origin: string;
  token: string;
  deviceId: string;
};
export type NodeStore = {
  activeId: string;
  nodes: PairedNode[];
};
export type Page<T> = { items?: T[]; next_cursor?: string | null };
export type Snapshot<T> = { data: T; seq: number; etag: string | null };

function privateHost(host: string) {
  if (host === 'localhost' || host === '[::1]') return true;
  const [a, b, ...rest] = host.split('.').map(Number);
  if (rest.length !== 2 || [a, b, ...rest].some((part) => !Number.isInteger(part) || part < 0 || part > 255)) return false;
  return a === 127 || a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 100 && b >= 64 && b <= 127);
}

export function daemonUrl(input: string) {
  const url = new URL(input.includes('://') ? input : `http://${input}`);
  if (url.username || url.password || url.pathname !== '/' || url.search || url.hash) {
    throw new Error('Enter the daemon URL with its port');
  }
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && privateHost(url.hostname))) {
    throw new Error('Use HTTPS for a remote daemon');
  }
  return url.origin;
}

export class ApiError extends Error {
  readonly status: number;
  readonly problem: Schema['Problem'];

  constructor(status: number, problem: Schema['Problem']) {
    super(problem.detail || problem.title || `Daemon request failed (${status})`);
    this.status = status;
    this.problem = problem;
  }
}

export class Client {
  readonly origin: string;
  private readonly token?: string;

  constructor(origin: string, token?: string) {
    this.origin = origin;
    this.token = token;
  }

  /** A stored file, read with the login. */
  async file(path: string) {
    return (await this.answer(path)).blob();
  }

  async request<T>(path: string, method = 'GET', body?: unknown, headers?: HeadersInit, keepalive?: boolean): Promise<Snapshot<T>> {
    const response = await this.answer(path, method, body, headers, keepalive);
    const text = await response.text();
    return {
      data: text ? JSON.parse(text) : undefined,
      seq: Number(response.headers.get('x-event-seq') || 0),
      etag: response.headers.get('etag'),
    };
  }

  private async answer(path: string, method = 'GET', body?: unknown, headers?: HeadersInit, keepalive?: boolean) {
    const options = new Headers(headers);
    if (this.token) options.set('authorization', `Bearer ${this.token}`);
    if (body !== undefined) options.set('content-type', 'application/json');
    const response = await fetch(`${this.origin}/api/v1${path}`, {
      method, headers: options, redirect: 'error', keepalive,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) {
      const problem = await response.json().catch(() => ({}));
      throw new ApiError(response.status, problem);
    }
    return response;
  }
}

export function isMacDesktop() {
  return isTauri() && /Mac/.test(navigator.platform);
}

const PAIRING_KEY = 'legos.pairing';

export const chooseFolder = () => invoke<string | null>('plugin:dialog|open', { options: { directory: true, title: 'Choose the repo folder' } });

export function attachRepository(api: Client, spaceId: string, path: string, name = '') {
  const root = path.trim();
  return api.request<Schema['Source']>(`/spaces/${spaceId}/sources`, 'POST', {
    kind: 'repo', path: root, name: name.trim() || root.split('/').filter(Boolean).at(-1) || root,
  });
}

export function normalizeNode(raw: Pairing): PairedNode {
  const origin = daemonUrl(raw.origin);
  const host = new URL(origin).hostname;
  const kind: 'local' | 'remote' = raw.kind === 'remote' ? 'remote'
    : raw.kind === 'local' ? 'local'
      : ['127.0.0.1', 'localhost'].includes(host) ? 'local' : 'remote';
  const name = raw.name?.trim() || (kind === 'local' ? 'Local' : host);
  return {
    id: raw.id?.trim() || origin,
    name,
    kind,
    origin,
    token: raw.token,
    deviceId: raw.deviceId,
  };
}

export async function loadNodes(): Promise<NodeStore | null> {
  const value = isTauri() ? await invoke<string | null>('load_pairing') : localStorage.getItem(PAIRING_KEY);
  if (!value) return null;
  const parsed = JSON.parse(value) as NodeStore | Pairing;
  if ('nodes' in parsed && Array.isArray(parsed.nodes)) {
    const nodes = parsed.nodes.map((node) => normalizeNode(node));
    if (!nodes.length) return null;
    const activeId = nodes.some((node) => node.id === parsed.activeId) ? parsed.activeId : nodes[0].id;
    return { activeId, nodes };
  }
  const single = normalizeNode(parsed as Pairing);
  return { activeId: single.id, nodes: [single] };
}

export async function saveNodes(store: NodeStore) {
  const serialized = JSON.stringify(store);
  if (isTauri()) await invoke('save_pairing', { value: serialized });
  else localStorage.setItem(PAIRING_KEY, serialized);
}

function revokeOwnDevice({ origin, token, deviceId }: PairedNode) {
  if (deviceId) void new Client(origin, token).request(`/devices/${deviceId}`, 'DELETE', undefined, undefined, true).catch(() => {});
}

export async function upsertNode(node: PairedNode): Promise<NodeStore> {
  const current = await loadNodes();
  const normalized = normalizeNode(node);
  const others = (current?.nodes || []).filter((item) => item.id !== normalized.id && item.origin !== normalized.origin);
  const next: NodeStore = { activeId: normalized.id, nodes: [...others, normalized] };
  await saveNodes(next);
  for (const old of current?.nodes || []) {
    if (!others.includes(old) && old.token !== normalized.token) revokeOwnDevice(old);
  }
  return next;
}

/** Another tab may have changed the list since this one read it. */
export async function activateNode(nodeId: string): Promise<NodeStore | null> {
  const current = await loadNodes();
  if (!current?.nodes.some((item) => item.id === nodeId)) return current;
  const next = { ...current, activeId: nodeId };
  await saveNodes(next);
  return next;
}

export async function forgetNode(nodeId: string): Promise<NodeStore | null> {
  const kept = (await loadNodes())?.nodes.find((item) => item.id === nodeId);
  if (kept) revokeOwnDevice(kept);
  return removeNode(nodeId);
}

export async function removeNode(nodeId: string, token?: string): Promise<NodeStore | null> {
  const current = await loadNodes();
  if (!current) return null;
  const remaining = current.nodes.filter((item) => item.id !== nodeId || (token && item.token !== token));
  if (!remaining.length) {
    await clearPairing();
    return null;
  }
  const next: NodeStore = {
    activeId: remaining.some((item) => item.id === current.activeId) ? current.activeId : remaining[0].id,
    nodes: remaining,
  };
  await saveNodes(next);
  return next;
}

const thisDevice = () => describeDevice(navigator.userAgent, navigator.platform, isTauri());

export class LocalTokenError extends Error {}

export async function pairNode(address: string, code: string): Promise<PairedNode> {
  const origin = daemonUrl(address);
  const { data } = await new Client(origin).request<{ token: string; device: { id: string } }>('/pair', 'POST', {
    code: code.trim().toUpperCase(),
    device_name: thisDevice().name,
    platform: thisDevice().platform,
  });
  const api = new Client(origin, data.token);
  const nodeInfo = await api.request<Schema['Node']>('/node').then((res) => res.data).catch(() => undefined);
  return normalizeNode({
    id: nodeInfo?.id,
    name: nodeInfo?.name,
    kind: nodeInfo?.kind,
    origin,
    token: data.token,
    deviceId: data.device.id,
  });
}

export async function pairByApproval(address: string, onCode: (code: string) => void, signal: AbortSignal): Promise<PairedNode> {
  const origin = daemonUrl(address);
  const anon = new Client(origin);
  const { data: request } = await anon.request<{ id: string; secret: string; code: string; expires_at: string }>('/pair-requests', 'POST', {
    device_name: thisDevice().name,
    platform: thisDevice().platform,
  });
  onCode(request.code);
  let failures = 0;
  for (;;) {
    await new Promise((resolve) => setTimeout(resolve, 2000));
    if (signal.aborted) throw new DOMException('Cancelled', 'AbortError');
    let data: { state: string; token?: string; device?: { id?: string } };
    try {
      ({ data } = await anon.request<{ state: string; token?: string; device?: { id?: string } }>(
        `/pair-requests/${request.id}`, 'GET', undefined, { 'X-Pair-Secret': request.secret }));
      failures = 0;
    } catch (reason) {
      if (reason instanceof ApiError && reason.status < 500) throw reason;
      if (++failures < 3) continue;
      throw new Error('Lost connection while waiting for approval. The request may already have been approved: check the other device and revoke this device there, or ask again.');
    }
    if (data.state === 'denied') throw new Error('The request was denied on the other device.');
    if (data.state === 'expired' || data.state === 'consumed') throw new Error('The request expired. Try again.');
    if (data.state !== 'approved' || !data.token) continue;
    const nodeInfo = await new Client(origin, data.token).request<Schema['Node']>('/node').then((res) => res.data).catch(() => undefined);
    return normalizeNode({ id: nodeInfo?.id, name: nodeInfo?.name, kind: nodeInfo?.kind, origin, token: data.token, deviceId: data.device?.id || '' });
  }
}

export async function pairLocal(address: string): Promise<PairedNode> {
  const origin = daemonUrl(address);
  const token = await invoke<string>('read_local_token').catch((reason) => { throw new LocalTokenError(String(reason)); });
  const { data } = await new Client(origin).request<{ token: string; device: { id: string } }>('/pair/local', 'POST', {
    token,
    device_name: thisDevice().name,
    platform: thisDevice().platform,
  });
  const nodeInfo = await new Client(origin, data.token).request<Schema['Node']>('/node').then((res) => res.data).catch(() => undefined);
  return normalizeNode({ id: nodeInfo?.id, name: nodeInfo?.name, kind: nodeInfo?.kind, origin, token: data.token, deviceId: data.device.id });
}

export async function loadPairing(): Promise<Pairing | null> {
  const store = await loadNodes();
  return store?.nodes.find((node) => node.id === store.activeId) || null;
}

export async function savePairing(value: Pairing) {
  await upsertNode(normalizeNode(value));
}

export async function clearPairing() {
  if (isTauri()) await invoke('clear_pairing');
  else localStorage.removeItem(PAIRING_KEY);
}

/** Holds a decision button's spinner long enough to see before the request goes out. */
export const morphed = () => new Promise<void>((done) => setTimeout(done, 240));

export function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export type MoveOutcome = { kind: 'moved' | 'partial'; detail?: string } | { kind: 'conflict'; message: string };

export const copyCapability = (api: Client, sourceId: string) =>
  api.request<Schema['ManagedCapabilityRef']>('/harness/found/copy', 'POST', { source_id: sourceId });

export async function moveCapability(api: Client, sourceId: string, confirmation: string): Promise<MoveOutcome> {
  try {
    const { data: result } = await api.request<Schema['HarnessMoveResult']>('/harness/found/move', 'POST', { source_id: sourceId, confirmation });
    return { kind: result.status, detail: result.detail };
  } catch (error) {
    if (error instanceof ApiError && [403, 404, 409].includes(error.status)) return { kind: 'conflict', message: errorText(error) };
    throw error;
  }
}

export async function patchMcpServer(api: Client, id: string, patch: Schema['McpServerInput'], reviewed?: Schema['McpServer']) {
  const fresh = await api.request<Schema['McpServer']>(`/mcp-servers/${id}`);
  if (reviewed) {
    const changed = (['name', 'endpoint', 'enabled', 'scope', 'tools_allowed'] as const)
      .find((key) => key in patch && JSON.stringify(fresh.data[key]) !== JSON.stringify(reviewed[key]));
    if (changed) throw new Error(`The saved ${changed === 'tools_allowed' ? 'tool policy' : changed} changed. Reopen the connection to review it before saving.`);
  }
  return api.request<Schema['McpServer']>(`/mcp-servers/${id}`, 'PATCH', patch, fresh.etag ? { 'If-Match': fresh.etag } : undefined);
}

export type ToolPolicy = NonNullable<Schema['McpServer']['tools_allowed']>[string];
export const toolPolicyConflict = 'The connection or tool policy changed. Cancel any open edit and review the latest settings.';

export function sameToolPolicy(a: ToolPolicy | undefined, b: ToolPolicy | undefined) {
  return JSON.stringify(a ?? 'all') === JSON.stringify(b ?? 'all');
}

export async function setAgentTools(api: Client, serverId: string, agentId: string, next: ToolPolicy, reviewed: ToolPolicy | undefined) {
  const path = `/mcp-servers/${serverId}`;
  const { data, etag } = await api.request<Schema['McpServer']>(path);
  if (!sameToolPolicy(data.tools_allowed?.[agentId], reviewed)) throw new Error(toolPolicyConflict);
  if (!etag) throw new Error('The daemon did not return a version for the tool policy.');
  try {
    await api.request<Schema['McpServer']>(path, 'PATCH', {
      tools_allowed: { ...data.tools_allowed, [agentId]: next },
    }, { 'If-Match': etag });
  } catch (error) {
    if (error instanceof ApiError && error.status === 412) throw new Error(toolPolicyConflict);
    throw error;
  }
}

export async function setAgentAccess(api: Client, server: Schema['McpServer'], agentId: string, allowed: boolean) {
  const path = `/mcp-servers/${server.id}`;
  const fresh = await api.request<Schema['McpServer']>(path);
  const scope = fresh.data.scope ?? { harnesses: 'all' as const, agents: {} };
  const agents = { ...scope.agents, [agentId]: allowed ? 'include' : 'exclude' } as const;
  return api.request<Schema['McpServer']>(path, 'PATCH', { scope: { ...scope, agents } }, fresh.etag ? { 'If-Match': fresh.etag } : undefined);
}

export const CONNECTOR_CATEGORIES: { id: Schema['ConnectorCategory']; label: string }[] = [
  { id: 'coding', label: 'Coding' }, { id: 'chat', label: 'Chat' }, { id: 'monitoring', label: 'Monitoring' }, { id: 'docs', label: 'Docs' },
  { id: 'mail', label: 'Mail' }, { id: 'sales', label: 'Sales' }, { id: 'design', label: 'Design' },
];

export function openAuthorization(url: string) {
  if (!/^https:\/\//.test(url)) return;
  if (isTauri()) void openUrl(url);
  else window.open(url, '_blank', 'noopener');
}

export function scopeGrantsAgent(scope: Schema['CapabilityScope'] | undefined, agent: Pick<Schema['Agent'], 'id' | 'engine_id'>) {
  const override = agent.id && scope?.agents?.[agent.id];
  if (override) return override === 'include';
  return !scope || scope.harnesses === 'all' || scope.harnesses.some((id) => id === agent.engine_id?.replace(/^eng_/, ''));
}

export function connectionHealth(server: Schema['McpServer']) {
  if (server.transport === 'stdio' && !server.confirmed) return 'Unconfirmed';
  if (!server.enabled) return 'Paused';
  if (server.sign_in === 'sign_in_again') return 'Sign in again';
  if (server.sign_in === 'needs_sign_in') return 'Sign in required';
  if (server.sign_in === 'waiting') return 'Waiting for sign-in';
  if (server.sign_in === 'unreachable') return 'Sign-in unavailable';
  if (server.sign_in === 'unsupported') return 'Sign-in unsupported';
  if (server.status === 'error') return 'Test failed';
  return server.latency_ms == null ? 'Untested' : `Connected · ${server.latency_ms} ms`;
}
