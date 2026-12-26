import { useCallback, useMemo, useRef, useState } from 'react';
import { type Tree } from './WorkspaceSidebar';
import { Client, errorText, type Page, type PairedNode, type Schema } from '../../lib/client';
function applyConfirmedHistory(tree: Tree, flags: ReadonlyMap<string, boolean>): Tree {
  const apply = (session: Schema['SessionSummary']) => {
    const flag = flags.get(session.id);
    return flag === undefined ? session : { ...session, in_history: flag };
  };
  return {
    ...tree,
    loose_sessions: tree.loose_sessions?.map(apply),
    repos: tree.repos?.map((repo) => ({
      ...repo,
      worktrees: repo.worktrees?.map((worktree) => ({
        ...worktree,
        sessions: worktree.sessions?.map(apply),
      })),
    })),
  };
}

export type WorktreeEntry = ReturnType<typeof useWorkspace>['worktrees'][number];

export function useWorkspace(api: Client, node: PairedNode, setError: (message: string) => void) {
  const [trees, setTrees] = useState<Tree[]>([]);
  const [agents, setAgents] = useState<Schema['Agent'][]>([]);
  const [engines, setEngines] = useState<Schema['Engine'][]>([]);
  const deferredCloseKey = `legos.deferred-close.${JSON.stringify([node.id, node.deviceId])}`;
  const [deferredClose] = useState(() => {
    try {
      const saved: unknown = JSON.parse(localStorage.getItem(deferredCloseKey) || '[]');
      return new Set<string>(Array.isArray(saved) ? saved.filter((id) => typeof id === 'string') : []);
    } catch {
      return new Set<string>();
    }
  });
  const rememberDeferredClose = useCallback((id: string, pending: boolean) => {
    if (deferredClose.has(id) === pending) return;
    if (pending) deferredClose.add(id);
    else deferredClose.delete(id);
    try {
      if (deferredClose.size) localStorage.setItem(deferredCloseKey, JSON.stringify([...deferredClose]));
      else localStorage.removeItem(deferredCloseKey);
    } catch { /* Keep the intent for this mount if local storage is unavailable. */ }
  }, [deferredClose, deferredCloseKey]);
  const workspaceRequest = useRef(0);
  const confirmedHistory = useRef(new Map<string, { flag: boolean; through: number }>());
  const loadWorkspace = useCallback(async () => {
    const request = ++workspaceRequest.current;
    const [spaceSnapshot, agentSnapshot, engineSnapshot] = await Promise.all([
      api.request<Page<Schema['Space']>>('/spaces'), api.request<Page<Schema['Agent']>>('/agents'),
      api.request<Page<Schema['Engine']>>('/engines'),
    ]);
    const trees = await Promise.all((spaceSnapshot.data.items || []).filter((space) => space.id).map(async (space) =>
      api.request<Tree>(`/spaces/${space.id}/tree`)));
    if (request === workspaceRequest.current) {
      const flags = new Map<string, boolean>();
      for (const [id, confirmed] of confirmedHistory.current) {
        if (request <= confirmed.through) flags.set(id, confirmed.flag);
        else confirmedHistory.current.delete(id);
      }
      setTrees(trees.map(({ data }) => flags.size ? applyConfirmedHistory(data, flags) : data));
      const live = new Set(trees.flatMap(({ data }) => [
        ...(data.loose_sessions || []),
        ...(data.repos || []).flatMap((repo) => (repo.worktrees || []).flatMap((worktree) => worktree.sessions || [])),
      ].flatMap((item) => item.id ? [item.id] : [])));
      for (const id of [...deferredClose]) if (!live.has(id)) rememberDeferredClose(id, false);
      setAgents(agentSnapshot.data.items || []);
      setEngines(engineSnapshot.data.items || []);
    }
    return { seq: Math.min(spaceSnapshot.seq, agentSnapshot.seq, ...trees.map(({ seq }) => seq)), agents: agentSnapshot.data.items || [] };
  }, [api, deferredClose, rememberDeferredClose]);
  const sessions = useMemo(() => trees.flatMap((tree) => [
    ...(tree.loose_sessions || []),
    ...(tree.repos || []).flatMap((repo) => (repo.worktrees || []).flatMap((worktree) => worktree.sessions || [])),
  ]), [trees]);
  const worktrees = useMemo(() => trees.flatMap(({ space, repos }) => (repos || []).flatMap(({ source, worktrees }) =>
    (worktrees || []).flatMap((tree) => tree.id && tree.state === 'active' ? [{
      worktree: { id: tree.id, repo: source?.name || 'Repository', branch: tree.branch || undefined, path: tree.path, external: tree.external },
      spaceId: space?.id, sourceId: source?.id, sessions: tree.sessions,
    }] : []))), [trees]);
  const historyWrites = useRef(new Map<string, { flag: boolean; done: Promise<boolean> }>());
  const setSessionInHistory = useCallback((sessionId: string, flag: boolean) => {
    const writes = historyWrites.current;
    const previous = writes.get(sessionId);
    if (previous?.flag === flag) return previous.done;

    const operation = { flag, done: (previous?.done ?? Promise.resolve()).then(async () => {
      if (writes.get(sessionId) !== operation) return false;
      try {
        const { data } = await api.request<Schema['SessionSummary']>(`/sessions/${sessionId}`, 'PATCH', { in_history: flag });
        const confirmed = Boolean(data.in_history);
        // A tree load already in flight could have captured the old flag.
        confirmedHistory.current.set(sessionId, { flag: confirmed, through: workspaceRequest.current });
        const flags = new Map([[sessionId, confirmed]]);
        setTrees((trees) => trees.map((tree) => applyConfirmedHistory(tree, flags)));
        if (writes.get(sessionId) !== operation) return false;
        if (confirmed === flag && flag) rememberDeferredClose(sessionId, false);
        return confirmed === flag;
      } catch (reason) {
        if (writes.get(sessionId) === operation) {
          rememberDeferredClose(sessionId, false);
          setError(errorText(reason));
          void loadWorkspace().catch(() => undefined);
        }
        return false;
      } finally {
        if (writes.get(sessionId) === operation) writes.delete(sessionId);
      }
    }) };
    writes.set(sessionId, operation);
    return operation.done;
  }, [api, loadWorkspace, rememberDeferredClose]);
  return { trees, agents, engines, loadWorkspace, sessions, worktrees, deferredClose, rememberDeferredClose, historyWrites, setSessionInHistory };
}
