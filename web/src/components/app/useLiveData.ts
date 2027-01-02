import { useCallback, useEffect, useRef, useState } from 'react';
import { type Tree } from './WorkspaceSidebar';
import { ApiError, Client, errorText, type Page, type PairedNode, type Schema } from '../../lib/client';
import { applyDelta, mergeMessage, type Message } from '../../lib/conversations';
import { upsert, type Goal } from '../../lib/goals';
import { StreamClient, type StreamEvent } from '../../lib/stream';
import { useWorkspace } from './useWorkspace';

/** What an open page listens to beside the workspace. `reload` runs when events may have been missed. */
export type Watcher = { topics: string[]; event: (frame: StreamEvent) => void; reload: () => void };
export type Watch = (watcher: Watcher) => () => void;

type Deps = {
  api: Client;
  node: PairedNode;
  trees: Tree[];
  loadWorkspace: ReturnType<typeof useWorkspace>['loadWorkspace'];
  channel: string | undefined;
  path: string | undefined;
  setError: (message: string) => void;
  onStart: (agents: Schema['Agent'][], home: Schema['Home'] | undefined) => void;
};

export function useLiveData({ api, node, trees, loadWorkspace, channel, path, setError, onStart }: Deps) {
  const [usage, setUsage] = useState<Schema['Usage'][]>([]);
  const [budgetCards, setBudgetCards] = useState<Schema['BudgetQuestion'][]>([]);
  const [packetQuestions, setPacketQuestions] = useState<Schema['PacketQuestion'][]>([]);
  const [homeTick, setHomeTick] = useState(0);
  const [permissions, setPermissions] = useState<Schema['PermissionRequest'][]>();
  const [goals, setGoals] = useState<Goal[]>([]);
  const [handoffs, setHandoffs] = useState<Schema['Handoff'][]>([]);
  const [packets, setPackets] = useState<Schema['Packet'][]>([]);
  const [packetsCursor, setPacketsCursor] = useState<string | null>(null);
  const packetSeqRef = useRef(0);
  const [home, setHome] = useState<Schema['Home']>();
  const [drafts, setDrafts] = useState<Schema['Draft'][]>([]);
  const [showWork, setShowWork] = useState(false);
  const [messages, setMessages] = useState<Message[]>([]);
  const [connection, setConnection] = useState<'connecting' | 'connected' | 'offline'>('connecting');
  const [busy, setBusy] = useState(false);
  const [pairTick, setPairTick] = useState(0);
  const [terminalAccess, setTerminalAccess] = useState<{ enabled: boolean; devices: Schema['Device'][] }>();
  const [terminalTick, setTerminalTick] = useState(0);
  const terminalRequest = useRef(0);
  const refreshTerminal = useCallback(async () => {
    const request = ++terminalRequest.current;
    try {
      const [settings, devices] = await Promise.all([
        api.request<Schema['NodeSettings']>('/node/settings'),
        api.request<Page<Schema['Device']>>('/devices'),
      ]);
      if (request === terminalRequest.current) setTerminalAccess({
        enabled: settings.data.terminal.enabled, devices: devices.data.items || [],
      });
      return Math.min(settings.seq, devices.seq);
    } catch (error) {
      if (request === terminalRequest.current && error instanceof ApiError && error.status === 401) {
        setTerminalAccess({ enabled: false, devices: [] });
      }
      return 0;
    }
  }, [api]);
  const terminalAllowed = terminalAccess?.devices.some((device) => device.id === node.deviceId
    && !device.revoked_at && device.permissions?.includes('terminal')) || false;
  const terminalAvailable = Boolean(terminalAccess?.enabled && terminalAllowed);
  const [settingsRevision, setSettingsRevision] = useState(0);
  const [memoryTick, setMemoryTick] = useState(0);
  const [codeTick, setCodeTick] = useState(0);
  const goalsRef = useRef(goals);
  goalsRef.current = goals;
  const refreshHome = useCallback(async () => {
    const { data } = await api.request<Schema['Home']>('/home');
    const { data: page } = await api.request<Page<Schema['Draft']>>(`/drafts?chat_id=${encodeURIComponent(data.chat_id)}`);
    setHome(data);
    setDrafts(page.items || []);
    return data;
  }, [api]);
  const homeTopic = useRef('');
  homeTopic.current = home ? `agent:${home.agent_id}` : '';
  const spaceTopics = [...trees.flatMap(({ space }) => space?.id ? [`space:${space.id}`] : []),
    ...goals.filter((goal) => goal.status && ['proposed', 'running', 'review'].includes(goal.status)).map((goal) => `goal:${goal.id}`)].join(',');
  const workspaceTopics = useRef(spaceTopics);
  const streamRef = useRef<StreamClient | undefined>(undefined);
  const loadFailed = useRef(false);
  const refreshGoalRef = useRef<(id: string) => void>(() => undefined);

  // Before the stream effect, so that its load is the later one and is the one kept.
  useEffect(() => {
    let alive = true;
    Promise.all([loadWorkspace(), refreshHome().catch(() => undefined)]).then(([{ agents }, current]) => {
      if (alive) onStart(agents, current);
    }).catch((error) => { if (alive) setError(errorText(error)); });
    return () => { alive = false; };
  }, [loadWorkspace, refreshHome]);
  useEffect(() => {
    const refresh = () => setCodeTick((value) => value + 1);
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  }, []);
  const watching = useRef<Watcher | undefined>(undefined);
  const streamTopics = useCallback(() => [...new Set(['node', 'needs', ...(channel ? [channel] : []), ...(watching.current?.topics || []),
    ...workspaceTopics.current.split(',').filter(Boolean)])].slice(0, 128), [channel]);
  const topicsRef = useRef(streamTopics);
  topicsRef.current = streamTopics;
  // A topic added later starts now, so what a goal did before is read over REST.
  const retopic = useCallback(() => {
    for (const added of streamRef.current?.setTopics(topicsRef.current()) ?? []) {
      if (added.startsWith('goal:')) refreshGoalRef.current(added.slice('goal:'.length));
    }
  }, []);
  /** One page at a time: it listens on the one stream of the app until it calls what it got back. */
  const watch = useCallback<Watch>((watcher) => {
    watching.current = watcher;
    retopic();
    return () => {
      if (watching.current !== watcher) return;
      watching.current = undefined;
      retopic();
    };
  }, [retopic]);
  useEffect(() => {
    workspaceTopics.current = spaceTopics;
    retopic();
  }, [spaceTopics, streamTopics, retopic]);
  useEffect(() => {
    let alive = true;
    let permissionFloor = 0;
    let messageFloor = 0;
    let workspaceFloor = 0;
    let usageFloor = 0;
    let budgetFloor = 0;
    let budgetRequest = 0;
    setMessages([]);
    setBusy(false);
    const goalRequests = new Map<string, number>();
    const refreshGoal = (id: string) => {
      const request = (goalRequests.get(id) || 0) + 1;
      goalRequests.set(id, request);
      api.request<Goal>(`/goals/${id}`).then(({ data }) => {
        if (alive && goalRequests.get(id) === request) setGoals((items) => upsert(items, data));
      }).catch(() => undefined);
    };
    refreshGoalRef.current = refreshGoal;
    function loadQuestions() {
      const request = ++budgetRequest;
      return api.request<Page<Schema['Question'] | Schema['BudgetQuestion'] | Schema['PacketQuestion']>>('/questions').then(({ data, seq }) => {
        if (alive && request === budgetRequest) {
          const all = data.items || [];
          setBudgetCards(all.filter((item): item is Schema['BudgetQuestion'] => 'kind' in item && item.kind === 'budget'));
          setPacketQuestions(all.filter((item): item is Schema['PacketQuestion'] => 'kind' in item && item.kind === 'packet'));
          budgetFloor = seq;
        }
        return seq;
      });
    }
    const reload = async () => {
      void refreshHome().catch(() => undefined);
      const [needs, current, workspace, board, handoffSnapshot, usageSnapshot, budgetSeq, packetSnapshot, terminalSeq] = await Promise.all([
        api.request<Page<Schema['PermissionRequest']>>('/permissions?state=all'),
        path ? api.request<Page<Message>>(`${path}?limit=200&latest=true`) : undefined,
        loadWorkspace(),
        api.request<Page<Goal>>('/goals'),
        api.request<Schema['HandoffList']>('/handoffs').catch(() => undefined),
        api.request<Schema['UsagePage']>('/usage').catch(() => undefined),
        loadQuestions(),
        api.request<Page<Schema['Packet']>>('/packets?limit=200').catch(() => undefined),
        refreshTerminal(),
      ]);
      if (!alive) return 0;
      setGoals(board.data.items || []);
      setPermissions(needs.data.items || []);
      setHandoffs(handoffSnapshot?.data.items || []);
      setMessages(current?.data.items || []);
      setBusy(current?.data.items?.some((message) => message.state === 'streaming') || false);
      if (usageSnapshot) setUsage(usageSnapshot.data.items || []);
      if (packetSnapshot && packetSnapshot.seq >= packetSeqRef.current) {
        packetSeqRef.current = packetSnapshot.seq;
        setPackets(packetSnapshot.data.items || []);
        setPacketsCursor(packetSnapshot.data.next_cursor ?? null);
      }
      permissionFloor = needs.seq;
      messageFloor = current?.seq ?? needs.seq;
      workspaceFloor = Math.min(workspace.seq, board.seq);
      usageFloor = usageSnapshot?.seq ?? needs.seq;
      setHomeTick((value) => value + 1);
      setMemoryTick(value => value + 1);
      return Math.min(permissionFloor, messageFloor, workspaceFloor, usageFloor, budgetSeq, packetSnapshot?.seq ?? needs.seq, terminalSeq);
    };
    function event(frame: StreamEvent) {
      if (watching.current?.topics.includes(frame.topic)) watching.current.event(frame);
      if (frame.topic === 'node' && (frame.type === 'pair_request.created' || frame.type === 'pair_request.resolved')) setPairTick((value) => value + 1);
      if (frame.topic === 'node' && ['node.settings_changed', 'terminal.permission_changed', 'device.revoked'].includes(frame.type)) {
        void refreshTerminal();
      }
      if (/^terminal\.(created|exited|closed)$/.test(frame.type)) setTerminalTick((value) => value + 1);
      if (frame.topic === 'node' && frame.seq > usageFloor && frame.type === 'usage.updated') {
        const next = frame.data as Schema['Usage'];
        setUsage((items) => items.some((item) => item.engine_id === next.engine_id)
          ? items.map((item) => item.engine_id === next.engine_id ? next : item)
          : [...items, next]);
      }
      if ((frame.topic === 'needs' && frame.seq > budgetFloor && (frame.type.startsWith('budget.') || frame.type.startsWith('packet.')))
        || (frame.topic === 'node' && frame.type === 'metrics.tick')) {
        void loadQuestions().catch(() => undefined);
      }
      if (frame.topic === 'node' && /^(metrics\.tick|workspace\.settings_changed|budget\.|space\.|agent\.|packet\.|mcp_server\.|skill\.)/.test(frame.type)) {
        setHomeTick((value) => value + 1);
      }
      if (frame.topic === 'node' && frame.seq > packetSeqRef.current && (frame.type === 'packet.created' || frame.type === 'packet.updated')) {
        const next = frame.data as Schema['Packet'];
        if (next.id) {
          packetSeqRef.current = frame.seq;
          setPackets((items) => {
            const exists = items.some((item) => item.id === next.id);
            return exists ? items.map((item) => item.id === next.id ? next : item) : [next, ...items];
          });
        }
      }
      if (frame.topic === 'needs' && frame.seq > permissionFloor) {
        if (frame.type === 'permission.requested') {
          const next = frame.data as Schema['PermissionRequest'];
          setPermissions((items) => [...(items || []).filter((value) => value.id !== next.id), next]);
        }
        if (frame.type === 'permission.resolved') {
          const update = frame.data as { permission_id: string; outcome: Schema['PermissionRequest']['outcome']; option_id: string; by: string };
          setPermissions((items) => (items || []).map((item) => item.id === update.permission_id ?
            { ...item, state: 'resolved', outcome: update.outcome, selected_option_id: update.option_id, answered_by: update.by } : item));
        }
      }
      if (frame.type === 'handoff.created' || frame.type === 'handoff.updated') {
        const next = frame.data as Schema['Handoff'];
        if (next.id) {
          setHandoffs((items) => items.some((item) => item.id === next.id)
            ? items.map((item) => item.id === next.id ? next : item)
            : [...items, next]);
        }
      }
      if (frame.topic === channel && frame.seq > messageFloor) {
        if (frame.type === 'message.created' || frame.type === 'message.completed') {
          const message = frame.data as Message;
          setMessages((items) => mergeMessage(items, message));
          if (frame.type === 'message.completed' || message.parts.some((part) => part.type === 'card')) {
            if (channel === homeTopic.current) void refreshHome().catch(() => undefined);
          }
          if (message.state === 'streaming') setBusy(true);
        }
        if (frame.type === 'message.delta') setMessages((items) => applyDelta(items, frame.data as Parameters<typeof applyDelta>[1]));
        if (frame.type === 'session.typing') setBusy(Boolean((frame.data as { on: boolean }).on));
      }
      if (frame.seq > workspaceFloor) {
        const data = (frame.data || {}) as { goal_id?: string; issue_id?: string; check_id?: string };
        if (frame.type === 'goal.proposed') setGoals((items) => upsert(items, frame.data as Goal));
        else if (/^(goal\.(status_changed|delivery_updated)|issue\.(created|state_changed|repair_changed)|check\.updated)$/.test(frame.type)) {
          const id = data.goal_id || goalsRef.current.find((goal) => goal.issues?.some((issue) => issue.id === data.issue_id)
            || goal.looks?.some((look) => look.id === data.issue_id) || goal.checks?.some((check) => check.id === data.check_id))?.id;
          if (id) refreshGoal(id);
        }
      }
      if (frame.type.startsWith('instruction_proposal.')) setHomeTick(value => value + 1);
      if (frame.type === 'memory.settlement_failed') {
        const { goal_id } = frame.data as { goal_id: string };
        const title = goalsRef.current.find(goal => goal.id === goal_id)?.title || goal_id;
        setError(`Could not finalize memory for “${title}”. The goal result is unchanged. Check pending notes.`);
      }
      if (frame.type.startsWith('memory.')) setMemoryTick((value) => value + 1);
      if (['worktree.updated', 'goal.status_changed', 'message.completed'].includes(frame.type)) {
        setCodeTick((value) => value + 1);
      }
      if (frame.seq > workspaceFloor && (['worktree.updated', 'goal.status_changed', 'goal.delivery_updated', 'chat.model_changed'].includes(frame.type)
        || /^(agent|space|session|source)\.(created|updated|archived|deleted|attached|detached|status)$/.test(frame.type))) {
        void loadWorkspace().catch((error) => { if (alive) setError(errorText(error)); });
        // A new agent may be able to review what waits for a reviewer.
        if (/^(agent|space)\./.test(frame.type)) for (const { id, blockers } of goalsRef.current) if (id && blockers?.some(({ cause }) => cause === 'no_reviewer')) refreshGoal(id);
      }
      if (frame.topic === 'node' && /^(mcp_server|skill|workspace)\./.test(frame.type)) {
        setSettingsRevision((value) => value + 1);
      }
    }
    const load = async () => {
      try {
        const seq = await reload();
        if (alive) {
          watching.current?.reload();
          if (loadFailed.current) setError('');
          loadFailed.current = false;
        }
        return seq;
      } catch (error) {
        if (alive) {
          if (!loadFailed.current) setError(errorText(error));
          loadFailed.current = true;
        }
        throw error;
      }
    };
    const connected = (state: 'connecting' | 'connected' | 'offline') => {
      setConnection(state);
      if (state === 'connected') watching.current?.reload();
    };
    const stream = new StreamClient(api, streamTopics(), undefined, event, connected, load);
    streamRef.current = stream;
    void stream.connect();
    return () => { alive = false; stream.close(); streamRef.current = undefined; };
  }, [api, channel, path, loadWorkspace, streamTopics, refreshTerminal, refreshHome]);

  async function answer(id: string, option: string, remember?: boolean) {
    try {
      const { data } = await api.request<Schema['PermissionRequest']>(`/permissions/${id}/answer`, 'POST', { option_id: option, remember });
      setPermissions((items) => (items || []).map((item) => item.id === id ? data : item));
      setError('');
    } catch (error) { setError(errorText(error)); }
  }

  async function refreshUsage(): Promise<string | null> {
    try {
      const { data } = await api.request<Schema['UsagePage']>('/usage/refresh', 'POST');
      setUsage(data.items || []);
      return null;
    } catch (error) {
      return errorText(error);
    }
  }

  async function packetsChanged(updated?: Schema['Packet']) {
    if (updated?.id) {
      setPackets((items) => items.some((i) => i.id === updated.id)
        ? items.map((i) => i.id === updated.id ? updated : i)
        : [updated, ...items]);
    }
    const [pktSnap, qSnap] = await Promise.all([
      api.request<Page<Schema['Packet']>>('/packets?limit=200'),
      api.request<Page<Schema['Question'] | Schema['BudgetQuestion'] | Schema['PacketQuestion']>>('/questions'),
    ]);
    if (pktSnap.seq >= packetSeqRef.current) {
      packetSeqRef.current = pktSnap.seq;
      setPackets(pktSnap.data.items || []);
      setPacketsCursor(pktSnap.data.next_cursor ?? null);
    }
    setPacketQuestions((qSnap.data.items || []).filter((item): item is Schema['PacketQuestion'] => 'kind' in item && item.kind === 'packet'));
  }
  async function loadMorePackets() {
    if (!packetsCursor) return;
    const { data } = await api.request<Page<Schema['Packet']>>(`/packets?limit=200&cursor=${encodeURIComponent(packetsCursor)}`);
    const more = data.items || [];
    setPackets((items) => {
      const seen = new Set(items.map((i) => i.id));
      return [...items, ...more.filter((i) => i.id && !seen.has(i.id))];
    });
    setPacketsCursor(data.next_cursor ?? null);
  }
  return {
    usage, budgetCards, packetQuestions, homeTick, setHomeTick, permissions, goals, setGoals, handoffs, setHandoffs,
    packets, packetsCursor, home, setHome, drafts, setDrafts, showWork, setShowWork, messages, setMessages, connection, busy,
    pairTick, settingsRevision, setSettingsRevision, memoryTick, codeTick, terminalTick, terminalAccess, terminalAllowed, terminalAvailable, refreshTerminal,
    refreshHome, answer, refreshUsage, packetsChanged, loadMorePackets, watch,
  };
}
