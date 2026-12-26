import { lazy, Suspense, useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { ArrowLeft, ChevronLeft, CircleAlert, CircleCheck, Compass, MessagesSquare, Moon, PanelLeft, Settings, Sun, X } from 'lucide-react';
import { Icon } from 'virtual:legos-design-system';
import { AppUpdateCard, useAppUpdate, type AppUpdate } from './components/app/AppUpdate';
import { AddSpaceModal } from './components/spaces/AddSpaceModal';
import { AgentApps } from './components/agents/AgentApps';
import { AgentDocument, type AgentDocumentName, type AgentFileTab } from './components/agents/AgentFiles';
import { ConnectorCatalog } from './components/connections/ConnectorCatalog';
import { AgentInspector, AgentSettingsPanel } from './components/agents/AgentInspector';
import type { AgentSettingsTarget, AgentTransition } from './components/agents/AgentSettings';
import { AgentsView } from './components/agents/AgentsView';
import { MemoryPanel, type MemorySource, type MemoryScope } from './components/agents/MemoryPanel';
import { NewSessionView } from './components/chat/NewSessionView';
import { Onboarding } from './components/onboarding/Onboarding';
import { ChatThread, PermissionCard } from './components/chat/ChatThread';
import { AccessPicker } from './components/chat/AccessPicker';
import { ChatAgentPicker, ChatEffortPicker } from './components/chat/ChatAgentPicker';
import { BudgetEditor, usd, workspaceBudget, type BudgetTarget } from './components/settings/BudgetEditor';
import { HistoryPanel, HomeDashboard, type HistoryTarget } from './components/app/HomeDashboard';
import { SessionHistoryPanel } from './components/chat/SessionHistoryPanel';
import type { ReviewNote } from './components/work/CodeEditor';
import { Explorer } from './components/work/Explorer';
import { BoardView } from './components/work/BoardView';
import type { GoalAction } from './components/work/GoalCard';
import type { Draft, DraftAction, HomeContext } from './components/chat/HomeCards';
import { StudioTour } from './components/app/StudioTour';
import { NavRail, type View } from './components/app/NavRail';
import { ResizeHandle } from './components/ui/ResizeHandle';
import { SettingsView, type SettingsTab } from './components/settings/SettingsView';
import { usePendingPairRequests } from './components/app/PairRequestPrompt';
import { StatusBar } from './components/app/StatusBar';
import type { TerminalTarget } from './components/work/TerminalWorkspace';
import { isTauri } from '@tauri-apps/api/core';
import { WorkbenchBar, type InspectorTab } from './components/app/WorkbenchBar';
import { agentTab, sessionTab, WorkspaceSidebar, type Tree } from './components/app/WorkspaceSidebar';
import {
  ApiError,
  chooseFolder,
  Client,
  errorText,
  loadNodes,
  normalizeNode,
  removeNode,
  saveNodes,
  upsertNode,
  type NodeStore,
  type Page,
  type PairedNode,
  type Schema,
} from './lib/client';
import { applyDelta, endpoint, isCodeTab, isCustomAgent, isVisibleAgent, isConversationTab, mergeMessage, topic, type Message, type SessionTarget, type Tab } from './lib/conversations';
import { locateFile, type FileLink } from './lib/fileLinks';
import { FileOpener } from './components/ui/Markdown';
import { previewUrl, usePreview, type Worktree, type WorktreeDiff } from './lib/code';
import { column, needsText, continueLimit, upsert, type Goal } from './lib/goals';
import { isPhone, usePhone } from './lib/pwa';
import { StreamClient, type StreamEvent } from './lib/stream';

const TerminalWorkspace = lazy(() => import('./components/work/TerminalWorkspace').then((module) => ({ default: module.TerminalWorkspace })));
type StudioTab = Tab | AgentFileTab;
const terminalTab = { kind: 'terminal', id: 'terminal', key: 'terminal', label: 'Terminal' } as const;
function newSessionTab(target: SessionTarget): Extract<Tab, { kind: 'new' }> {
  return { kind: 'new', id: 'new', key: `new:${crypto.randomUUID()}`, label: 'New session', target };
}
const CodeViewer = lazy(() => import('./components/work/CodeViewer').then((module) => ({ default: module.CodeViewer })));
const ChangesCard = lazy(() => import('./components/work/CodeViewer').then((module) => ({ default: module.ChangesCard })));
const CandidateDiff = lazy(() => import('./components/work/CodeViewer').then((module) => ({ default: module.CandidateDiff })));

function hasSetup(agent: Schema['Agent']) {
  return Boolean(agent.ready || agent.character);
}

export default function App() {
  const [nodeStore, setNodeStore] = useState<NodeStore | null>(null);
  const [starting, setStarting] = useState(true);
  const [wizard, setWizard] = useState(true);
  const [dark, setDark] = useState(() => localStorage.getItem('legos.theme') === 'dark');
  const [error, setError] = useState('');
  const nodeGen = useRef(0);
  const update = useAppUpdate();

  const activeNode = nodeStore?.nodes.find((node) => node.id === nodeStore.activeId) || null;

  useEffect(() => {
    if (!starting) return;
    let alive = true;
    let stored: NodeStore | null = null;
    loadNodes().then(async (loaded) => {
      if (!loaded || !alive) return;
      stored = loaded;
      const active = loaded.nodes.find((node) => node.id === loaded.activeId) || loaded.nodes[0];
      const api = new Client(active.origin, active.token);
      const { data } = await api.request<Page<Schema['Agent']>>('/agents');
      if (!alive) return;
      let nextStore = loaded;
      if (active.id === active.origin) {
        const info = await api.request<Schema['Node']>('/node').then((res) => res.data).catch(() => undefined);
        if (info?.id && alive) {
          const upgraded = normalizeNode({ ...active, id: info.id, name: info.name, kind: info.kind });
          nextStore = await upsertNode(upgraded);
        }
      }
      if (!alive) return;
      setNodeStore(nextStore);
      setWizard(!data.items?.some(hasSetup));
    }).catch(async (reason) => {
      if (!alive) return;
      if (reason instanceof ApiError && reason.status === 401 && stored) {
        const remaining = await removeNode(stored.activeId);
        if (!alive) return;
        setNodeStore(remaining);
        setWizard(!remaining);
      } else if (stored) {
        setNodeStore(stored);
        setWizard(false);
      }
      setError(errorText(reason));
    }).finally(() => { if (alive) setStarting(false); });
    return () => { alive = false; };
  }, [starting]);

  useLayoutEffect(() => {
    document.documentElement.classList.toggle('dark', dark);
    localStorage.setItem('legos.theme', dark ? 'dark' : 'light');
  }, [dark]);

  async function switchNode(nodeId: string) {
    if (!nodeStore || nodeStore.activeId === nodeId) return;
    const target = nodeStore.nodes.find((node) => node.id === nodeId);
    if (!target) return;
    const gen = ++nodeGen.current;
    const next = { ...nodeStore, activeId: nodeId };
    let nextWizard = wizard;
    let nextError = '';
    if (wizard) {
      try {
        const { data } = await new Client(target.origin, target.token).request<Page<Schema['Agent']>>('/agents');
        nextWizard = !data.items?.some(hasSetup);
      } catch (reason) {
        nextWizard = false;
        nextError = errorText(reason);
      }
      if (gen !== nodeGen.current) return;
    }
    await saveNodes(next);
    if (gen !== nodeGen.current) return;
    setNodeStore(next);
    setWizard(nextWizard);
    setError(nextError);
  }

  async function addNode(node: PairedNode) {
    const gen = ++nodeGen.current;
    const next = await upsertNode(node);
    if (gen !== nodeGen.current) return;
    setNodeStore(next);
    setWizard(false);
    setError('');
  }

  if (starting) return <main className="startup" role="status">Connecting to Legos</main>;
  if (wizard || !activeNode || !nodeStore) return <>
    {error && <p className="startup-error" role="alert">{error}</p>}
    <Onboarding
      key={activeNode?.id || 'new'}
      dark={dark}
      onToggleDark={() => setDark(!dark)}
      initial={activeNode}
      onPaired={() => setStarting(true)}
      nodes={nodeStore?.nodes}
      onSwitchNode={(id) => void switchNode(id)}
      onAddNode={addNode}
      onFinish={async (value) => {
        const gen = ++nodeGen.current;
        const next = await upsertNode(normalizeNode(value));
        if (gen !== nodeGen.current) return;
        setNodeStore(next);
        setWizard(false);
        setError('');
      }}
    />
    <AppUpdateCard u={update} />
  </>;
  return <>
    <Workbench key={JSON.stringify([activeNode.id, activeNode.deviceId])} node={activeNode} nodes={nodeStore.nodes} dark={dark}
      update={update}
      toggleTheme={() => setDark(!dark)} onSwitchNode={(id) => void switchNode(id)} onAddNode={addNode}
      disconnect={async () => {
        const gen = ++nodeGen.current;
        const remaining = await removeNode(activeNode.id);
        if (gen !== nodeGen.current) return;
        setNodeStore(remaining);
        setError('');
        if (!remaining) setWizard(true);
      }} />
    <AppUpdateCard u={update} />
  </>;
}

type WorkbenchProps = {
  node: PairedNode;
  nodes: PairedNode[];
  dark: boolean;
  update: AppUpdate;
  toggleTheme: () => void;
  onSwitchNode: (nodeId: string) => void;
  onAddNode: (node: PairedNode) => Promise<void>;
  disconnect: () => Promise<void>;
};
type SpaceModal = { defaultSpaceId?: string };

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

const FINISHED_LABELS: Record<string, string> = { 'goal.accepted': 'Accepted', 'goal.pr_opened': 'PR opened', 'goal.branch_ready': 'Branch ready' };

function Workbench({ node, nodes, dark, update, toggleTheme, onSwitchNode, onAddNode, disconnect }: WorkbenchProps) {
  const api = useMemo(() => new Client(node.origin, node.token), [node.origin, node.token]);
  const [trees, setTrees] = useState<Tree[]>([]);
  const [agents, setAgents] = useState<Schema['Agent'][]>([]);
  const [engines, setEngines] = useState<Schema['Engine'][]>([]);
  const [usage, setUsage] = useState<Schema['Usage'][]>([]);
  const [budgetCards, setBudgetCards] = useState<Schema['BudgetQuestion'][]>([]);
  const [packetQuestions, setPacketQuestions] = useState<Schema['PacketQuestion'][]>([]);
  const [budgetEditor, setBudgetEditor] = useState<BudgetTarget>();
  const [homeTick, setHomeTick] = useState(0);
  const [historyTarget, setHistoryTarget] = useState<HistoryTarget>();
  const [permissions, setPermissions] = useState<Schema['PermissionRequest'][]>();
  const [goals, setGoals] = useState<Goal[]>([]);
  const [handoffs, setHandoffs] = useState<Schema['Handoff'][]>([]);
  const [packets, setPackets] = useState<Schema['Packet'][]>([]);
  const [packetsCursor, setPacketsCursor] = useState<string | null>(null);
  const [focusPacketId, setFocusPacketId] = useState<string | undefined>();
  const packetSeqRef = useRef(0);
  const [view, setView] = useState<Exclude<View, 'settings'>>(() => isPhone() ? 'home' : 'sessions');
  const [home, setHome] = useState<Schema['Home']>();
  const [drafts, setDrafts] = useState<Schema['Draft'][]>([]);
  const [showWork, setShowWork] = useState(false);
  const [tour, setTour] = useState<{ view: typeof view; active: string; left: boolean; right: boolean }>();
  const [messages, setMessages] = useState<Message[]>([]);
  const [tabs, setTabs] = useState<StudioTab[]>([]);
  const [active, setActive] = useState('');
  const [tabScope, setTabScope] = useState('direct');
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
  const [connection, setConnection] = useState<'connecting' | 'connected' | 'offline'>('connecting');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const phone = usePhone();
  const [activity, setActivity] = useState(false);
  const [feed, setFeed] = useState<{ items: Schema['ActivityRow'][]; error: boolean }>();
  const [feedTick, setFeedTick] = useState(0);
  useEffect(() => {
    if (!activity) return;
    let alive = true;
    api.request<Page<Schema['ActivityRow']>>('/activity?latest=true&limit=50')
      .then(({ data }) => { if (alive) setFeed({ items: data.items || [], error: false }); })
      .catch(() => { if (alive) setFeed({ items: [], error: true }); });
    return () => { alive = false; };
  }, [activity, api, feedTick, goals]);
  const [left, setLeft] = useState(true);
  const [pairTick, setPairTick] = useState(0);
  const desktopPanels = useRef<[boolean, boolean] | null>(null);
  const [right, setRight] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>(() => {
    const query = new URLSearchParams(window.location.search);
    if (query.get('view') !== 'settings') return 'general';
    if (query.has('app')) return 'mcp';
    const section = query.get('section');
    return section === 'mcp' || section === 'skills' ? section : 'general';
  });
  type Resource = Schema['ManagedCapabilityRef'];
  type Panel = { agent: Schema['Agent']; target: AgentSettingsTarget; trigger?: HTMLElement; resource?: Resource };
  const [settingsEntry, setSettingsEntry] = useState<{
    openCatalog?: boolean; initialServerId?: string; returnToOrganization?: boolean;
    initialSkillSlug?: string; initialAgentId?: string; caller?: Panel;
  } | undefined>(() => {
    const query = new URLSearchParams(window.location.search);
    if (query.get('view') !== 'settings') return undefined;
    const app = query.get('app');
    return app === 'add' ? { openCatalog: true } : { initialServerId: app || undefined };
  });
  const settingsTrigger = useRef<HTMLElement | null>(null);
  const [organizationCaller, setOrganizationCaller] = useState<{ view: typeof view; trigger: HTMLElement | null }>();
  const settingsOpen = Boolean(settingsEntry);

  function viewOrganization() {
    const trigger = settingsTrigger.current;
    navigateRail('agents');
    setOrganizationCaller({ view, trigger });
  }

  function backToSettings() {
    if (!organizationCaller) return;
    setView(organizationCaller.view);
    setOrganizationCaller(undefined);
    settingsTrigger.current = organizationCaller.trigger;
    setSettingsTab('general');
    setSettingsEntry({ returnToOrganization: true });
  }

  useLayoutEffect(() => {
    if (settingsOpen || !settingsTrigger.current) return;
    settingsTrigger.current.focus({ preventScroll: true });
    settingsTrigger.current = null;
  }, [settingsOpen]);

  function openSettings(tab: SettingsTab, trigger?: HTMLElement, openCatalog = false) {
    if (settingsOpen) return;
    settingsTrigger.current = trigger ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    setSettingsTab(tab);
    setSettingsEntry({ openCatalog });
  }

  function navigateRail(next: View, trigger?: HTMLButtonElement) {
    if (next === 'settings') {
      openSettings(settingsTab, trigger);
      return;
    }
    settingsTrigger.current = null;
    setOrganizationCaller(undefined);
    setSettingsEntry(undefined);
    setProfile(undefined);
    if (!phone) {
      setActivity(false);
      if (next === 'sessions') setLeft(true);
    }
    setView(next);
  }
  const [terminalAccess, setTerminalAccess] = useState<{ enabled: boolean; devices: Schema['Device'][] }>();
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
  const pair = usePendingPairRequests(api, terminalAllowed, pairTick);
  const terminalAvailable = Boolean(terminalAccess?.enabled && terminalAllowed);
  const lastNonTerminal = useRef('');
  const [terminalEntryId, setTerminalEntryId] = useState<string>();
  const [settingsRevision, setSettingsRevision] = useState(0);
  const [account, setAccount] = useState(false);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('explorer');
  const [agentHeader, setAgentHeader] = useState<HTMLDivElement | null>(null);
  const [organizationAgent, setOrganizationAgent] = useState<Schema['Agent']>();
  const [panel, setPanel] = useState<Panel>();
  const [addingApp, setAddingApp] = useState(false);
  const panelAgent = panel && (agents.find(item => item.id === panel.agent.id) ?? panel.agent);

  function manageResource(resource: Resource) {
    if (!panel) return;
    closePanel();
    if (settingsOpen && panel.resource?.id === resource.id && panel.resource.kind === resource.kind) return;
    setSettingsTab(resource.kind === 'server' ? 'mcp' : 'skills');
    setSettingsEntry({
      initialServerId: resource.kind === 'server' ? resource.id : undefined,
      initialSkillSlug: resource.kind === 'skill' ? resource.id : undefined,
      initialAgentId: panel.agent.id,
      caller: settingsOpen ? settingsEntry?.caller : { ...panel, target: 'tools', resource },
    });
  }

  const panelTrigger = useRef<HTMLElement | undefined>(undefined);
  useLayoutEffect(() => {
    if (panel) panelTrigger.current = panel.trigger;
    else {
      panelTrigger.current?.focus({ preventScroll: true });
      panelTrigger.current = undefined;
    }
  }, [panel]);

  function closePanel() {
    setPanel(undefined);
  }

  const [profile, setProfile] = useState<{ agent: Schema['Agent'] }>();
  const [memoryLink, setMemoryLink] = useState<{scope: string; id: string}>();
  const [memoryTick, setMemoryTick] = useState(0);
  const [codeTick, setCodeTick] = useState(0);
  const [explorerChoice, setExplorerChoice] = useState<Record<string, string>>({});
  const [width, setWidth] = useState<number | undefined>(() => Number(localStorage.getItem('legos.sidebar')) || undefined);
  const [inspectorWidth, setInspectorWidth] = useState<number | undefined>(() => Number(localStorage.getItem('legos.inspector')) || undefined);
  const [spaceModal, setSpaceModal] = useState<SpaceModal>();
  const [back, setBack] = useState<string[]>([]);
  const [forward, setForward] = useState<string[]>([]);
  const activeTab = tabs.find((item) => item.key === active);
  const fileTab = activeTab?.kind === 'agentfile' ? activeTab : undefined;
  const tab = activeTab?.kind === 'agentfile' ? undefined : activeTab;
  const [draftTarget, setDraftTarget] = useState<SessionTarget | null>();
  const sessionTarget = tab?.kind === 'new' ? draftTarget : undefined;
  const terminalOpen = tabs.some(({ key }) => key === terminalTab.key) && terminalAvailable;
  const fullTerminal = tab?.kind === 'terminal' && terminalAvailable;
  if (active && active !== terminalTab.key) lastNonTerminal.current = active;

  useEffect(() => {
    if (terminalAccess && !terminalAvailable) {
      setTabs((items) => items.filter(({ key }) => key !== terminalTab.key));
      setActive((key) => key === terminalTab.key ? lastNonTerminal.current : key);
    }
  }, [terminalAccess, terminalAvailable]);
  const goalsRef = useRef(goals);
  goalsRef.current = goals;
  const tabRef = useRef<StudioTab | undefined>(activeTab);
  tabRef.current = activeTab;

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
  const refreshGoalRef = useRef<(id: string) => void>(() => undefined);

  useEffect(() => {
    let alive = true;
    Promise.all([loadWorkspace(), refreshHome().catch(() => undefined)]).then(([{ agents }, current]) => {
      if (!alive || tabRef.current) return;
      const first = agents.find((agent) => agent.id === current?.agent_id) || (current ? undefined : agents[0]);
      const direct = first && agentTab(first);
      if (direct) { setTabs([direct]); setActive(direct.key); if (current?.state === 'intro') setView('sessions'); if (current?.state === 'work') setShowWork(true); }
    }).catch((error) => { if (alive) setError(errorText(error)); });
    return () => { alive = false; };
  }, [loadWorkspace, refreshHome]);

  function toggleTerminal() {
    if (!terminalAvailable) return;
    if (!settingsOpen && view === 'sessions' && fullTerminal) {
      if (lastNonTerminal.current) {
        setActive(lastNonTerminal.current);
      } else {
        setTabs((items) => items.filter(({ key }) => key !== terminalTab.key));
        setActive('');
      }
      return;
    }
    if (!terminalOpen && terminalBlocked) return;
    settingsTrigger.current = null;
    setOrganizationCaller(undefined);
    setSettingsEntry(undefined);
    setView('sessions');
    setTabs((items) => items.some((item) => item.key === terminalTab.key) ? items : [...items, terminalTab]);
    setActive(terminalTab.key);
  }
  const toggleFromShortcut = useEffectEvent(toggleTerminal);
  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      if (!event.metaKey && (!event.ctrlKey || (event.target instanceof Element && event.target.closest('.xterm')))) return;
      if (event.key.toLowerCase() === 'b') { event.preventDefault(); setLeft((value) => !value); }
      if (event.key.toLowerCase() === 'i') { event.preventDefault(); setRight((value) => !value); }
      if (event.key.toLowerCase() === 'j' && terminalAvailable) { event.preventDefault(); toggleFromShortcut(); }
    };
    window.addEventListener('keydown', shortcut, true);
    return () => window.removeEventListener('keydown', shortcut, true);
  }, [terminalAvailable]);

  const origin = isCodeTab(tab) ? tabs.find((item): item is Tab => item.kind !== 'agentfile' && item.key === tab.origin) : undefined;
  // A file tab keeps its agent's conversation, so the inspector and stream stay on that agent.
  const fileAgent = fileTab && (agents.find(({ id }) => id === fileTab.id) ?? (profile?.agent.id === fileTab.id ? profile.agent : undefined));
  const activeConversation = fileAgent ? agentTab(fileAgent) ?? undefined : origin ?? tab;
  const conversation = isConversationTab(activeConversation) ? activeConversation : undefined;
  const channel = conversation && topic(conversation);
  const path = conversation && endpoint(conversation);
  useEffect(() => {
    const refresh = () => setCodeTick((value) => value + 1);
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  }, []);
  const streamTopics = useCallback(() => [...new Set(['node', 'needs', ...(channel ? [channel] : []),
    ...workspaceTopics.current.split(',').filter(Boolean)])].slice(0, 128), [channel]);
  useEffect(() => {
    workspaceTopics.current = spaceTopics;
    // A topic added later starts now, so what the goal did before is read over REST.
    for (const added of streamRef.current?.setTopics(streamTopics()) ?? []) {
      if (added.startsWith('goal:')) refreshGoalRef.current(added.slice('goal:'.length));
    }
  }, [spaceTopics, streamTopics]);
  useEffect(() => {
    let alive = true;
    let stream: StreamClient | undefined;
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
      if (frame.topic === 'node' && (frame.type === 'pair_request.created' || frame.type === 'pair_request.resolved')) setPairTick((value) => value + 1);
      if (frame.topic === 'node' && ['node.settings_changed', 'terminal.permission_changed', 'device.revoked'].includes(frame.type)) {
        void refreshTerminal();
      }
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
        else if (/^(goal\.(status_changed|delivery_updated)|issue\.(created|state_changed)|check\.updated)$/.test(frame.type)) {
          const id = data.goal_id || goalsRef.current.find((goal) => goal.issues?.some((issue) => issue.id === data.issue_id)
            || goal.checks?.some((check) => check.id === data.check_id))?.id;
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
      if (frame.seq > workspaceFloor && (['worktree.updated', 'goal.status_changed', 'goal.delivery_updated'].includes(frame.type)
        || /^(agent|space|session|source)\.(created|updated|archived|deleted|attached|detached|status)$/.test(frame.type))) {
        void loadWorkspace().catch((error) => { if (alive) setError(errorText(error)); });
      }
      if (frame.topic === 'node' && /^(mcp_server|skill|workspace)\./.test(frame.type)) {
        setSettingsRevision((value) => value + 1);
      }
    }
    reload().then((seq) => {
      if (!alive) return;
      stream = new StreamClient(api, streamTopics(), seq, event, setConnection, reload);
      streamRef.current = stream;
      void stream.connect();
    }).catch((error) => { if (alive) { setError(errorText(error)); setConnection('offline'); } });
    return () => { alive = false; stream?.close(); streamRef.current = undefined; };
  }, [api, channel, path, loadWorkspace, streamTopics, refreshTerminal, refreshHome]);

  useEffect(() => {
    if (phone && active) {
      desktopPanels.current ??= [left, right];
      setLeft(false); setRight(false);
    } else if (!phone && desktopPanels.current) {
      setLeft(desktopPanels.current[0]); setRight(desktopPanels.current[1]);
      desktopPanels.current = null;
    }
  }, [phone, active]);

  const sessions = useMemo(() => trees.flatMap((tree) => [
    ...(tree.loose_sessions || []),
    ...(tree.repos || []).flatMap((repo) => (repo.worktrees || []).flatMap((worktree) => worktree.sessions || [])),
  ]), [trees]);
  const worktrees = useMemo(() => trees.flatMap(({ space, repos }) => (repos || []).flatMap(({ source, worktrees }) =>
    (worktrees || []).flatMap((tree) => tree.id && tree.state === 'active' ? [{
      worktree: { id: tree.id, repo: source?.name || 'Repository', branch: tree.branch || undefined, path: tree.path, external: tree.external },
      spaceId: space?.id, sourceId: source?.id, sessions: tree.sessions,
    }] : []))), [trees]);
  const scopeOf = useCallback((item: StudioTab): string | null => {
    if (item.kind === 'terminal') return null;
    if (item.kind === 'new') return item.target.spaceId;
    if (item.kind === 'agent' || item.kind === 'agentfile') return 'direct';
    if (item.kind === 'session') return item.spaceId || sessions.find((s) => s.id === item.id)?.space_id || null;
    return item.spaceId || worktrees.find((w) => w.worktree.id === item.id)?.spaceId || null;
  }, [sessions, worktrees]);
  const activeTabScope = activeTab ? scopeOf(activeTab) : null;
  useEffect(() => {
    if (activeTabScope) setTabScope(activeTabScope);
  }, [activeTabScope]);
  const visibleTabs = useMemo(() => tabs.filter((item) => {
    const scope = scopeOf(item);
    return scope === null || scope === (activeTabScope || tabScope);
  }), [tabs, scopeOf, tabScope, activeTabScope]);

  const forking = useRef(false);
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

  function openNewSession(target: SessionTarget) {
    setView('sessions');
    const existing = tabs.find((item) => item.kind === 'new' && item.target.spaceId === target.spaceId
      && item.target.sourceId === target.sourceId && item.target.branch === target.branch && item.target.worktreeId === target.worktreeId && item.target.agentId === target.agentId);
    open(existing ?? newSessionTab(target));
  }

  function open(next: StudioTab | null) {
    if (!next) return;
    setActivity(false);
    if (next.kind === 'session') {
      const targetSession = sessions.find((s) => s.id === next.id);
      if (targetSession?.worktree_id && !worktrees.some((w) => w.worktree.id === targetSession.worktree_id)) return;
      rememberDeferredClose(next.id, false);
      if (targetSession?.in_history) {
        const selected = tabRef.current?.key;
        void setSessionInHistory(next.id, false).then((confirmed) => {
          if (confirmed && selected === tabRef.current?.key) activate(next);
        });
        return;
      }
      if (historyWrites.current.get(next.id)?.flag) void setSessionInHistory(next.id, false);
    }
    activate(next);
  }

  function activate(next: StudioTab) {
    const scope = scopeOf(next);
    if (scope) setTabScope(scope);
    if (next.key === active) return;
    setTabs((items) => items.some((item) => item.key === next.key) ? next.kind === 'file' ? items.map((item) => item.key === next.key ? next : item) : items : [...items, next]);
    if (active) setBack((items) => [...items, active]);
    setForward([]);
    setActive(next.key);
  }

  function handleSessionCreated(draftKey: string, next: Tab) {
    setTabs((items) => {
      const withoutDraft = items.filter((item) => item.key !== draftKey);
      return withoutDraft.some((item) => item.key === next.key) ? withoutDraft : [...withoutDraft, next];
    });
    setActive((key) => key === draftKey ? next.key : key);
  }

  function navigate(direction: 'back' | 'forward') {
    const [stack, setStack, setOther] = direction === 'back' ? [back, setBack, setForward] as const : [forward, setForward, setBack] as const;
    const available = stack.filter((key) => tabs.some((item) => item.key === key));
    const target = available.pop();
    setStack(available);
    if (!target) return;
    if (active) setOther((items) => [...items, active]);
    setActivity(false);
    setActive(target);
  }

  function close(key: string) {
    const closing = tabs.find((item) => item.key === key);
    if (closing?.kind === 'session') {
      const sess = sessions.find((s) => s.id === closing.id);
      const live = Boolean(sess?.busy || needsSessions.has(closing.id) || (conversation?.key === closing.key && busy));
      if (live) {
        rememberDeferredClose(closing.id, true);
      } else {
        void setSessionInHistory(closing.id, true);
      }
    }
    const scope = closing ? scopeOf(closing) : null;
    const next = tabs.filter((item) => item.key !== key);
    if (key === lastNonTerminal.current) lastNonTerminal.current = next.filter((item) => item.kind !== 'terminal').at(-1)?.key || '';
    const previous = closing?.kind === 'agentfile' && key === active
      ? [...back].reverse().find((item) => next.some((entry) => entry.key === item)) : undefined;
    if (previous) {
      setTabs(next);
      setActive(previous);
      return;
    }
    if (key !== active) {
      setTabs(next);
      return;
    }
    const sameScope = next.filter((item) => scopeOf(item) === scope).at(-1);
    if (sameScope) {
      setTabs(next);
      setActive(sameScope.key);
      return;
    }
    const spaceScope = scope && scope !== 'direct' ? scope : undefined;
    const spaceId = spaceScope || trees[0]?.space?.id;
    const fallback = (!spaceScope && next.filter((item) => scopeOf(item) === null).at(-1))
      || (spaceId && (next.find((item) => item.kind === 'new' && item.target.spaceId === spaceId)
        ?? newSessionTab({ spaceId })));
    setTabs(fallback && !next.includes(fallback) ? [...next, fallback] : next);
    setActive(fallback ? fallback.key : '');
  }

  async function send(
    text: string,
    key: string,
    files: NonNullable<Schema['ChatInput']['attachments']>,
    options?: {
      delivery?: Schema['ChatInput']['delivery'];
      quotes?: NonNullable<Schema['ChatInput']['quotes']>;
    },
  ) {
    if (!conversation) return false;
    setError('');
    const current = conversation.key;
    const body: Schema['ChatInput'] = {
      ...(text.trim() ? { text } : {}),
      ...(files.length ? { attachments: files } : {}),
      ...(options?.delivery ? { delivery: options.delivery } : {}),
      ...(options?.quotes?.length ? { quotes: options.quotes } : {}),
    };
    try {
      const { data } = await api.request<{ message: Message }>(endpoint(conversation), 'POST', body, { 'Idempotency-Key': key });
      if (tabRef.current?.key === current) {
        setMessages((items) => items.some((item) => item.id === data.message.id) ? items : mergeMessage(items, data.message));
      }
      if (home && conversation.kind === 'agent' && conversation.id === home.agent_id) {
        setShowWork(false);
        if (home.state === 'entries' && home.mode === 'none') setHome({ ...home, mode: 'task' });
        void refreshHome().catch(() => undefined);
      }
      return data.message.id;
    } catch (error) { setError(errorText(error)); return false; }
  }

  async function cancelQueued(messageId: string) {
    if (!conversation) return false;
    const current = conversation.key;
    const queuePath = conversation.kind === 'agent'
      ? `/agents/${conversation.id}/chat/queue/${messageId}`
      : `/sessions/${conversation.id}/queue/${messageId}`;
    try {
      const { data } = await api.request<Message>(queuePath, 'DELETE');
      if (tabRef.current?.key === current) {
        setMessages((items) => mergeMessage(items, data));
      }
      setError('');
      return true;
    } catch (error) { setError(errorText(error)); return false; }
  }

  async function forkSession(sessionId: string, messageId: string) {
    if (forking.current) return;
    forking.current = true;
    try {
      const { data } = await api.request<Schema['Session']>(`/sessions/${sessionId}/fork`, 'POST', { message_id: messageId });
      await loadWorkspace();
      open(sessionTab(data));
      setError('');
    } catch (error) { setError(errorText(error)); }
    finally { forking.current = false; }
  }

  async function askSideQuestion(input: Schema['SideQuestionInput']): Promise<{ answer: string }> {
    if (!conversation) {
      throw new Error('Side questions are only available in sessions and direct chats.');
    }
    const sidePath = conversation.kind === 'agent'
      ? `/agents/${conversation.id}/chat/side-question`
      : `/sessions/${conversation.id}/side-question`;
    const { data } = await api.request<Schema['SideQuestionResponse']>(sidePath, 'POST', input);
    return { answer: data.answer };
  }

  async function goalAction(id: string, action: GoalAction) {
    try {
      const goal = goals.find((item) => item.id === id);
      const more = action === 'limits' && goal ? continueLimit(goal) : undefined;
      if (action === 'limits' && !more) return;
      const { data } = await api.request<Goal>(`/goals/${id}/${action}`, 'POST', more?.body,
        action === 'accept' || action === 'publish' ? { 'Idempotency-Key': crypto.randomUUID() } : undefined);
      setGoals((items) => upsert(items, data));
      setError('');
    } catch (error) { setError(errorText(error)); }
  }

  function openStudio({ goal, sessionId, spaceId }: Parameters<HomeContext['onStudio']>[0]) {
    const id = goal?.session_id || sessionId;
    const space = goal?.space_id || spaceId;
    if (id) {
      const known = sessions.find((session) => session.id === id);
      setView('sessions');
      open((known && sessionTab(known)) || { key: `session:${id}`, id, kind: 'session', label: goal?.title || 'Session', agentId: goal?.proposed_by, spaceId: space || undefined });
    } else if (space) {
      setView('sessions');
      openNewSession({ spaceId: space, sourceId: goal?.candidate?.source_id || undefined, branch: goal?.candidate?.branch || undefined });
    }
  }
  const openGoal = (goal: Goal) => openStudio({ goal });
  async function openSession(id: string) {
    try {
      const session = sessions.find((item) => item.id === id) || (await api.request<Schema['Session']>(`/sessions/${id}`)).data;
      const tab = sessionTab(session);
      if (tab) { setView('sessions'); open(tab); }
    } catch (error) { setError(errorText(error)); }
  }

  async function saveName(name: string) {
    const { data } = await api.request<Schema['Home']>('/home/name', 'PUT', { name });
    setHome(data);
  }

  async function chooseEntry(entry: 'plan' | 'task' | 'brainstorm') {
    const { data } = await api.request<Schema['Home']>('/home/entry', 'POST', { entry });
    setHome(data);
    setShowWork(false);
  }

  async function remoteCheck(path: string) {
    const { data } = await api.request<Schema['DoctorReport']>(`/node/doctor?repo_path=${encodeURIComponent(path)}`);
    const check = data.checks?.find((item) => item.id === 'remote:candidate');
    return check ? { ok: check.status === 'ok', message: check.message || '' } : undefined;
  }

  async function draftAction(draft: Draft, action: DraftAction, value?: string) {
    const path = `/drafts/${draft.id}/${action}`;
    try {
      const { data } = await api.request<Draft>(path, 'POST',
        action === 'accept' ? { revision: draft.revision, repo_path: value || undefined } : action === 'revise' ? { reason: value } : undefined);
      setDrafts((items) => items.some((item) => item.id === data.id) ? items.map((item) => item.id === data.id ? data : item) : [...items, data]);
      if (action === 'accept' || action === 'continue') {
        const board = await api.request<Page<Goal>>('/goals');
        setGoals(board.data.items || []);
        void loadWorkspace().catch((reason) => setError(errorText(reason)));
      }
      setShowWork(false);
    } catch (reason) {
      if (action === 'accept' && reason instanceof ApiError && reason.status === 409) {
        await refreshHome().catch(() => undefined);
        throw new Error('This proposal changed, so nothing was created. Review the current revision.');
      }
      throw reason;
    }
  }

  function startTour() {
    const direct = agents.find((agent) => agent.id === home?.agent_id);
    const homeTab = direct && agentTab(direct);
    setTour({ view, active, left, right });
    setAccount(false);
    setView('sessions');
    if (homeTab) {
      setTabs((items) => items.some((item) => item.key === homeTab.key) ? items : [...items, homeTab]);
      setActive(homeTab.key);
    }
    setLeft(true);
    setRight(false);
  }

  function endTour() {
    if (tour) { setView(tour.view); setActive(tour.active); setLeft(tour.left); setRight(tour.right); }
    setTour(undefined);
  }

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

  const needs = (permissions || []).filter((item) => item.state === 'pending');
  const pendingHandoffs = handoffs.filter((item) => item.state === 'pending');
  const packetGoalIds = new Set(packetQuestions.map((pkt) => pkt.goal_id));
  const goalNeeds = goals.filter((goal) => column(goal) === 'needs' && !(goal.status === 'running' && goal.id && packetGoalIds.has(goal.id)));
  const needsTotal = needs.length + goalNeeds.length + budgetCards.length + packetQuestions.length + pendingHandoffs.length;
  const openNeeds = () => {
    settingsTrigger.current = null;
    setOrganizationCaller(undefined);
    setSettingsEntry(undefined);
    if (phone || (view !== 'home' && view !== 'board')) setView('sessions');
    if (phone) {
      setRight(true);
      setInspectorTab('now');
    } else {
      setActivity(true);
      setLeft(true);
    }
  };
  const openHistory = (target: HistoryTarget) => {
    setHistoryTarget(target); setView('sessions'); setRight(true); setInspectorTab('history');
  };
  const refreshBudgets = () => {
    setHomeTick((value) => value + 1);
    void loadWorkspace().catch((error) => setError(errorText(error)));
  };
  function newHomeSession(spaceId: string | undefined) {
    const target = spaceId || trees[0]?.space?.id;
    if (!target) { setSpaceModal({}); return; }
    setView('sessions');
    openNewSession({ spaceId: target });
  }
  const needsSessions = useMemo(() => new Set(needs.flatMap((item) => item.session_id ? [item.session_id] : [])), [needs]);
  useEffect(() => {
    if (!permissions) return;
    for (const id of deferredClose) {
      const key = `session:${id}`;
      const sess = sessions.find((s) => s.id === id);
      if (!sess) continue;
      if (sess.in_history || tabs.some((item) => item.key === key)) {
        rememberDeferredClose(id, false);
        continue;
      }
      const live = sess.busy || needsSessions.has(id) || (conversation?.key === key && busy);
      if (!live) void setSessionInHistory(id, true);
    }
  }, [permissions, deferredClose, sessions, needsSessions, tabs, conversation?.key, busy, rememberDeferredClose, setSessionInHistory]);
  const defaultWidth = (token: string) => Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(token));
  function openHomeSpace(spaceId: string) {
    setView('sessions');
    const latest = sessions.filter((session) => session.space_id === spaceId && !session.in_history).sort((a, b) =>
      (b.updated_at || '').localeCompare(a.updated_at || ''))[0];
    if (latest) {
      open(sessionTab(latest));
    } else {
      openNewSession({ spaceId });
    }
  }
  const tabLabel = (item: StudioTab) => {
    if (item.kind === 'session') return sessions.find((session) => session.id === item.id)?.title || item.label;
    if (item.kind !== 'new') return item.label;
    const { spaceId, sourceId, branch, agentId } = item.target;
    const repo = trees.find(({ space }) => space?.id === spaceId)?.repos.find(({ source }) => source?.id === sourceId)?.source;
    const agent = agents.find((item) => item.id === agentId);
    return [item.label, repo?.name, branch, agent?.name].filter(Boolean).join(' · ');
  };
  const memoryTarget: MemoryScope | undefined = conversation?.kind === 'agent' ? { scope: 'agent', id: conversation.id, label: 'Agent memory' }
    : conversation?.kind === 'session' ? trees.flatMap((tree) => tree.space?.id ? [tree] : [])
      .filter((tree) => tree.loose_sessions?.some((item) => item.id === conversation.id) || tree.repos?.some((repo) => repo.worktrees?.some((worktree) => worktree.sessions?.some((item) => item.id === conversation.id))))
      .map((tree) => ({ scope: 'space' as const, id: tree.space?.id || '', label: 'Space memory' }))[0] : undefined;
  const homeCtx: HomeContext | undefined = home && conversation?.kind === 'agent' && conversation.id === home.agent_id
    ? { api, home, drafts, showWork, onApps: (trigger) => openSettings('mcp', trigger, true), onName: saveName, onEntry: chooseEntry, onTour: startTour, onWork: () => setShowWork(true), onDraft: draftAction, onStudio: openStudio,
        chooseFolder: isTauri() && node.kind === 'local' ? chooseFolder : undefined, onRemote: remoteCheck }
    : undefined;
  const customAgents = agents.filter(isCustomAgent);
  const activeSession = conversation?.kind === 'session' ? sessions.find((session) => session.id === conversation.id) : undefined;
  const activeSpaceId = activeSession?.space_id
    || (tabScope !== 'direct' ? tabScope : undefined)
    || (memoryTarget?.scope === 'space' ? memoryTarget.id : undefined)
    || trees[0]?.space?.id;
  const activeAgentId = conversation?.kind === 'session'
    ? (activeSession?.lead_agent_id || conversation.agentId)
    : conversation?.id;
  const lead = agents.find((agent) => agent.id === activeAgentId);
  const engine = engines.find((engine) => engine.id === lead?.engine_id);
  const selectChatAgent = async (agentId: string) => {
    if (!conversation) return;
    await api.request(`/sessions/${conversation.id}`, 'PATCH', { lead_agent_id: agentId });
    await loadWorkspace();
  };
  const acceptHandoff = async (id: string) => {
    const { data } = await api.request<Schema['Handoff']>(`/handoffs/${id}/accept`, 'POST');
    setHandoffs((items) => items.map((item) => item.id === data.id && item.state === 'pending' ? data : item));
  };
  const declineHandoff = async (id: string) => {
    const { data } = await api.request<Schema['Handoff']>(`/handoffs/${id}/decline`, 'POST');
    setHandoffs((items) => items.map((item) => item.id === data.id && item.state === 'pending' ? data : item));
  };
  const activeCheckout = conversation?.kind === 'session'
    ? worktrees.find(({ sessions }) => sessions?.some(({ id }) => id === conversation.id))?.worktree : undefined;
  const choices = !isCodeTab(tab) && conversation?.kind === 'session' && activeSpaceId
    ? worktrees.filter(({ spaceId }) => spaceId === activeSpaceId).map(({ worktree }) => worktree)
    : [];
  const worktree = isCodeTab(tab)
    ? worktrees.find(({ worktree }) => worktree.id === tab.id)?.worktree || tab.worktree
    : choices.find(({ id }) => id === explorerChoice[conversation?.id || '']) || activeCheckout || choices[0];
  const terminalTargets: TerminalTarget[] = [
    ...worktrees.map(({ worktree, spaceId }): TerminalTarget => ({
      id: worktree.id, label: [worktree.repo, worktree.branch].filter(Boolean).join(' · '), kind: 'worktree_id', spaceId,
    })),
    ...trees.flatMap(({ space, repos, other_sources }) => [
      ...(repos || []).flatMap(({ source }) => source ? [source] : []),
      ...(other_sources || []).filter(({ kind }) => kind === 'folder'),
    ].flatMap((source): TerminalTarget[] => source.id && source.path ? [{
      id: source.id, label: source.name || source.path, kind: 'source_id', spaceId: space?.id,
    }] : [])),
  ];
  const terminalScope = sessionTarget?.spaceId || activeSession?.space_id || activeTabScope || tabScope;
  const scopedTerminalTargets = terminalScope === 'direct' ? terminalTargets : terminalTargets.filter(({ spaceId }) => spaceId === terminalScope);
  const draftTargetId = sessionTarget?.worktreeId || sessionTarget?.sourceId;
  const preferredTerminal = sessionTarget === null ? undefined : draftTargetId
    ? scopedTerminalTargets.find(({ id }) => id === draftTargetId)
    : scopedTerminalTargets.find(({ id }) => id === worktree?.id) || scopedTerminalTargets[0];

  const terminalBlocked = sessionTarget === null || (!!draftTargetId && !preferredTerminal);
  useLayoutEffect(() => {
    if (!fullTerminal) setTerminalEntryId(preferredTerminal?.id);
  }, [fullTerminal, preferredTerminal?.id]);
  const terminalEntryTarget = terminalTargets.find(({ id }) => id === terminalEntryId);

  const explorerEntry = worktrees.find((entry) => entry.worktree.id === worktree?.id);
  const explorerSpace = trees.find(({ space }) => space?.id === explorerEntry?.spaceId);
  const otherSources = explorerSpace ? [
    ...(explorerSpace.other_sources || []),
    ...(explorerSpace.repos || []).flatMap(({ source }) => source && source.id !== explorerEntry?.sourceId ? [source] : []),
  ] : [];
  const codeGoal = isCodeTab(tab) && tab.kind === 'diff' ? goals.find(({ id }) => id === tab.goalId) : undefined;
  const diff = usePreview<WorktreeDiff>(api,
    worktree && (inspectorTab === 'explorer' && right || isCodeTab(tab)) ? previewUrl(worktree.id, 'diff', tab?.kind === 'diff' ? { candidate: 'true' } : undefined) : undefined,
    `${codeTick}:${codeGoal?.candidate?.sha || ''}`);

  function openFile(path: string, target = worktree, line?: number) {
    if (!target) return;
    open({ kind: 'file', id: target.id, key: `file:${target.id}:${path}`,
      path, line, label: path.split('/').at(-1) || path, worktree: target, spaceId: worktrees.find((entry) => entry.worktree.id === target.id)?.spaceId || activeSpaceId, origin: isCodeTab(tab) ? tab.origin : tab?.key });
  }

  function fileOpener(file: FileLink) {
    const found = locateFile(file.path, worktrees.map(({ worktree }) => worktree));
    return found && (() => openFile(found.path, found.root, file.line));
  }

  function openDiff(goal: Goal) {
    const id = goal.candidate?.worktree_id;
    if (!goal.id || !id) return;
    const checkout = worktrees.find(({ worktree }) => worktree.id === id)?.worktree;
    const source = trees.flatMap(({ repos }) => repos || []).find(({ source }) => source?.id === goal.candidate?.source_id)?.source;
    open({ kind: 'diff', id, key: `diff:${id}`, goalId: goal.id, label: 'Diff', spaceId: goal.space_id || activeSpaceId, origin: tab?.key,
      worktree: checkout || { id, repo: source?.name || 'Repository', branch: goal.candidate?.branch } });
  }

  const reviewGoal = tab?.kind === 'file' ? goals.find(({ candidate }) => candidate?.worktree_id === tab.id) : undefined;
  const reviewPath = tab?.kind === 'file' ? tab.path : undefined;
  const fixReviewNote = useCallback(async (goalId: string, noteId: string, agentId: string) => {
    try {
      await api.request(`/goals/${goalId}/review-notes/${noteId}/resolve`, 'POST', { action: 'fix', agent_id: agentId });
      const { data } = await api.request<Goal>(`/goals/${goalId}`);
      setGoals((items) => upsert(items, data));
      return true;
    } catch (reason) {
      setError(errorText(reason));
      return false;
    }
  }, [api]);
  const reviewNotes = useMemo((): ReviewNote[] | undefined => {
    if (!reviewGoal?.id) return undefined;
    const goalId = reviewGoal.id;
    const editor = reviewGoal.issues?.slice().reverse().find(({ kind, status }) => kind === 'edit' && status === 'done')?.agent_id;
    const fixer = agents.find(({ id }) => id === editor)?.name;
    return reviewGoal.issues?.flatMap((issue) => {
      const author = agents.find(({ id }) => id === issue.agent_id)?.name || 'Reviewer';
      return (issue.review_notes || []).flatMap(({ id, file, line, text, state }) => {
        if (!id || file !== reviewPath || !line || !text || state !== 'open') return [];
        return [{ id, line, text, author, fixer, onFix: editor && reviewGoal.status === 'review'
          ? () => fixReviewNote(goalId, id, editor) : undefined }];
      });
    });
  }, [reviewGoal, reviewPath, agents, fixReviewNote]);

  const spaces = trees.flatMap(({ space }) => space ? [space] : []);
  function showAgent(agent: Schema['Agent']) {
    setProfile({ agent });
    setView('sessions');
    setRight(true);
    const chat = agentTab(agent);
    open(chat);
  }
  const inspectedAgent = conversation?.kind === 'agent'
    ? agents.find((item) => item.id === conversation.id) ?? (profile?.agent.id === conversation.id ? profile.agent : undefined) : undefined;
  const workspaceInspectorTab = !phone && inspectorTab === 'now' ? 'explorer' : inspectorTab;
  const showAgentInspector = Boolean(inspectedAgent) && !(inspectorTab === 'history' && Boolean(historyTarget)) && !(phone && inspectorTab === 'now');
  async function transition(agent: Schema['Agent'], action: AgentTransition) {
    if (action === 'delete') await api.request(`/agents/${agent.id}?confirm=true`, 'DELETE');
    else await api.request(`/agents/${agent.id}/${action}`, 'POST');
    setProfile(undefined);
    if (action !== 'restore') {
      const key = agentTab(agent)?.key;
      setTabs(items => items.filter(item => item.key !== key && !(item.kind === 'agentfile' && item.id === agent.id)));
      if (active === key || fileTab?.id === agent.id) setActive('');
    }
    await loadWorkspace();
  }

  function showMemory(scope: string, id: string) {
    setMemoryLink({ scope, id });
    const owner = agents.find(a => scope === 'agent:' + a.id);
    if (owner) showAgent(owner);
    else if (scope === 'space:' + memoryTarget?.id) {
      setView('sessions');
      setRight(true);
      setInspectorTab('memory');
    }
  }

  function showSource(source: MemorySource) {
    const goal = goals.find(g => g.id === source.goal_id);
    const direct = agents.find(a => a.id === source.agent_id);
    const session = sessions.find(s => s.id === source.chat_id);
    if (goal) openGoal(goal);
    else if (source.chat_kind === 'agent' && direct) { setView('sessions'); open(agentTab(direct)); }
    else if (session) { setView('sessions'); open(sessionTab(session)); }
    else setError('The source is no longer available.');
  }

  // A sent message is no reply yet: a diff asked for then could already hold what the agent writes.
  const lastReply = messages.filter((message) => message.author.kind === 'agent').at(-1);
  const chatAgents = inspectedAgent?.archived ? [...agents, inspectedAgent] : agents;
  const chatThread = conversation && <ChatThread archived={inspectedAgent?.archived} onOpenMemory={showMemory} key={conversation.key} home={homeCtx} label={conversation.kind === 'agent' ? 'Home Chat' : tabLabel(conversation)}
                  kind={conversation.kind} spaceName={conversation.kind === 'session' ? spaces.find(space => space.id === activeSpaceId)?.name : undefined} lead={lead ?? inspectedAgent} repo={activeCheckout?.repo} branch={activeCheckout?.branch}
                  messages={messages} agents={chatAgents} permissions={permissions || []} goals={goals} handoffs={handoffs}
                  busy={busy}
                  accessControl={<AccessPicker iconOnly key={`${conversation.key}:${engine?.id || ''}`} api={api} activeEngine={engine}
                    accessPath={conversation.kind === 'agent'
                      ? `/agents/${conversation.id}/chat/access`
                      : `/sessions/${conversation.id}/access`} />}
                  changes={activeCheckout && <Suspense fallback={null}><ChangesCard api={api} worktreeId={activeCheckout.id} busy={busy} turn={lastReply?.id} refresh={`${lastReply?.id}:${lastReply?.state}:${busy}`} /></Suspense>}
                  onSend={send} onCancelQueued={cancelQueued}
                  onFork={conversation.kind === 'session' ? (messageId) => void forkSession(conversation.id, messageId) : undefined}
                  onSideQuestion={askSideQuestion}
                  onAnswer={answer} onGoal={goalAction} onDiff={openDiff}
                  onAcceptHandoff={acceptHandoff} onDeclineHandoff={declineHandoff}
                  onOpenSession={openSession}
                  agentControl={conversation.kind === 'session' && <ChatAgentPicker key={conversation.key}
                    agents={agents} engines={engines} value={activeAgentId || ''} busy={busy}
                    disabled={inspectedAgent?.archived} onChange={selectChatAgent} />}
                  effortControl={<ChatEffortPicker key={`${conversation.key}:${activeAgentId || ''}`} api={api} disabled={busy || inspectedAgent?.archived}
                    modelPath={conversation.kind === 'agent' ? `/agents/${conversation.id}/chat/model` : `/sessions/${conversation.id}/model`} />}
                  onStop={() => void api.request(conversation.kind === 'agent' ? `/agents/${conversation.id}/chat/stop` : `/sessions/${conversation.id}/stop`, 'POST').catch((error) => setError(errorText(error)))} />;
  const profileNeeds = inspectedAgent ? [
    ...needs.filter(item => item.agent_id === inspectedAgent.id).map(item =>
      <PermissionCard key={item.id} value={item} agents={agents} onAnswer={answer} />),
    ...goalNeeds.filter(goal => goal.proposed_by === inspectedAgent.id).map(goal =>
      <button key={goal.id} type="button" className="inspector-approval" onClick={() => openGoal(goal)}>{goal.title} · {needsText(goal)}</button>),
  ] : [];

  const isStudioPage = view === 'home' || view === 'board';
  const showPageLibrary = isStudioPage && !phone && left;
  const resizeSidebar = (value: number) => { setWidth(value); localStorage.setItem('legos.sidebar', String(value)); };
  const library = <WorkspaceSidebar api={api} trees={trees} agents={agents} active={view === 'sessions' ? conversation?.key ?? active : undefined} width={width} needs={needsSessions} visible={!settingsOpen && (view === 'sessions' || showPageLibrary)}
                page={isStudioPage ? view : undefined} onDashboard={() => setView('home')} onBoard={() => setView('board')}
                onOpen={(next) => { setView('sessions'); open(next); if (!phone && next?.kind === 'agent') setRight(true); if (phone) setLeft(false); }} onNew={(target) => { openNewSession(target); if (phone) setLeft(false); }}
                onSpace={(defaultSpaceId) => setSpaceModal({ defaultSpaceId })}
                onRefresh={() => { void loadWorkspace().catch((error) => setError(errorText(error))); }} />;
  const recent = activity ? sessions.filter(item => !item.in_history && item.id)
    .sort((a, b) => (b.updated_at || '').localeCompare(a.updated_at || '')).slice(0, 10) : [];
  const finishedWork = (feed?.items || []).filter((row) => FINISHED_LABELS[row.action || ''])
    .reverse().slice(0, 10);
  const pendingWork = <>
    <div className="inspector-section-heading"><h3>Needs you</h3><span>{needsTotal}</span></div>
    {!needsTotal && <p>Nothing needs you right now.</p>}
    {goalNeeds.map((goal) => <button type="button" className="inspector-approval" key={goal.id} onClick={() => openGoal(goal)}>
      <CircleAlert size={14} aria-hidden />
      <span><strong>{goal.title}</strong><small>{needsText(goal)}</small></span>
    </button>)}
    {packetQuestions.map((pkt) => <button type="button" className="inspector-approval" key={pkt.id} onClick={() => { setFocusPacketId(pkt.packet_id); setView('agents'); }}>
      <CircleAlert size={14} aria-hidden />
      <span><strong>{pkt.packet_type}</strong><small>{pkt.summary}</small></span>
    </button>)}
    {budgetCards.map((card) => <button type="button" className="inspector-approval" key={card.id} onClick={() => setBudgetEditor(card)}>
      <Icon name="alert" size={14} />
      <span><strong>{card.name} budget exhausted</strong>
        <small>{card.unit === 'usd' ? `${usd(card.spent)} / ${usd(card.limit)}` : `${card.spent.toLocaleString()} / ${card.limit.toLocaleString()} tokens`} · Edit budget</small></span>
    </button>)}
    {pendingHandoffs.map((item) => <button type="button" className="inspector-approval" key={item.id} onClick={() => {
      if (item.chat_kind === 'agent') {
        const target = agents.find((a) => a.id === item.chat_external_id);
        if (target) open(agentTab(target));
      } else {
        const target = sessions.find((s) => s.id === item.chat_external_id);
        if (target) open(sessionTab(target));
      }
    }}>
      <CircleAlert size={14} aria-hidden />
      <span><strong>Handoff: {item.title}</strong><small>To {item.agent.name}{item.model_id ? ` · ${item.model_id}` : ''}</small></span>
    </button>)}
    {needs.map((item) => {
      const session = sessions.find((session) => session.id === item.session_id);
      const command = item.tool_call?.title;
      return <details className="inspector-approval" key={item.id}>
        <summary>
          <CircleAlert size={14} aria-hidden />
          <span>
            <strong>{session?.title || 'Permission requested'}</strong>
            {typeof command === 'string' && <small>{command}</small>}
          </span>
        </summary>
        <PermissionCard value={item} agents={agents} onAnswer={answer} />
      </details>;
    })}
  </>;

  const leftPanel = activity && !phone ? <aside className="workspace-sidebar activity-library" style={{ width }} aria-label="Activity">
    <button type="button" className="tree-row activity-back" onClick={() => setActivity(false)}><ChevronLeft size={15} aria-hidden />Workspace</button>
    {pendingWork}
    <div className="inspector-section-heading"><h3>Activity</h3></div>
    {feed?.error && <p role="alert">Activity unavailable. <button type="button" className="account-action" onClick={() => setFeedTick((value) => value + 1)}>Retry</button></p>}
    {finishedWork.map((row) => {
      const goal = goals.find((item) => item.id === row.entity_id);
      return <button key={row.id} type="button" className="inspector-approval" data-tone="done" disabled={!goal} onClick={() => goal && openGoal(goal)}>
        <CircleCheck size={14} aria-hidden /><span><strong>{goal?.title || 'Goal'}</strong>
        <small>{[FINISHED_LABELS[row.action || ''], spaces.find(space => space.id === row.space_id)?.name, new Date(row.at || '').toLocaleString()].filter(Boolean).join(' · ')}</small></span>
      </button>;
    })}
    {feed && !feed.error && !finishedWork.length && <p>No completed work yet.</p>}
    <div className="inspector-section-heading"><h3>Recent sessions</h3></div>
    {recent.map(item => <button key={item.id} type="button" className="inspector-approval" onClick={() => openStudio({ sessionId: item.id })}>
      <MessagesSquare size={14}/><span><strong>{item.title}</strong>
      <small>{spaces.find(space => space.id === item.space_id)?.name} · {item.busy ? 'Working' : item.snippet || 'New session'}</small></span>
    </button>)}
    {!recent.length && <p>No recent sessions.</p>}
  </aside> : library;

  return <main className="studio-frame">
    <div className="workbench">
      <div className="workbench-body">
        {!phone && <NavRail view={settingsOpen ? 'settings' : view}
          activityOpen={!settingsOpen && activity && left && (isStudioPage || view === 'sessions')} onActivity={openNeeds} needsCount={needsTotal} pairPending={pair.items.length} accountOpen={account}
          onChangeView={navigateRail} onToggleAccount={() => setAccount(!account)} />}
        {account && !phone && <div className="account-menu" onKeyDown={(event) => { if (event.key === 'Escape') setAccount(false); }}>
          <button className="account-action" type="button" onClick={(event) => {
            const avatar = event.currentTarget.closest('.workbench-body')?.querySelector<HTMLButtonElement>('.account-avatar');
            openSettings(settingsTab, avatar ?? undefined);
            setAccount(false);
          }}>
            <Settings size={15} aria-hidden />
            Settings, MCP &amp; skills
            {pair.items.length > 0 && <span className="nav-badge" aria-label={`${pair.items.length} pending device approval`}>{pair.items.length}</span>}
          </button>
          <button className="account-action" type="button" disabled={!home} onClick={startTour}>
            <Compass size={15} aria-hidden />
            Show me around
          </button>
          <button className="account-action" type="button" onClick={() => { toggleTheme(); setAccount(false); }}>
            {dark ? <Sun size={15} aria-hidden /> : <Moon size={15} aria-hidden />}
            {dark ? 'Light theme' : 'Dark theme'}
          </button>
          <button className="account-action" type="button" onClick={() => { setBudgetEditor(workspaceBudget); setAccount(false); }}>
            Workspace budget
          </button>
          <button className="account-action" type="button" onClick={() => void disconnect().catch((error) => setError(errorText(error)))}>
            Forget paired node
          </button>
        </div>}
        {(settingsOpen || (view !== 'sessions' && !isStudioPage)) && <div className="view-drag" data-tauri-drag-region />}
        {showPageLibrary && <div className={settingsOpen ? 'hidden' : 'contents'}>
          <div className="page-library">
            <header className="studio-page-bar">
              <span className="text-body font-semibold tracking-tight">{activity ? 'Activity' : 'Legos Studio'}</span>
              <button type="button" className="icon-button panel-toggle" aria-label="Toggle sidebar" aria-expanded={left}
                title="Toggle sidebar (⌘B)" onClick={() => setLeft(false)}><PanelLeft size={14} aria-hidden /></button>
            </header>
            {leftPanel}
          </div>
          <ResizeHandle orientation="vertical" value={width || defaultWidth('--sidebar-width')} min={180} max={360}
            defaultValue={defaultWidth('--sidebar-width')} label="Resize page sidebar" onChange={resizeSidebar} />
        </div>}
        {isStudioPage && <div className="studio-page" style={{ display: settingsOpen ? 'none' : undefined }}>
          <header className="studio-page-bar" data-tauri-drag-region>
            {!showPageLibrary && !phone && <button type="button" className="icon-button panel-toggle" aria-label="Toggle sidebar"
              aria-expanded={false} title="Toggle sidebar (⌘B)" onClick={() => setLeft(true)}><PanelLeft size={14} aria-hidden /></button>}
            <button className="account-action" type="button" onClick={() => setView('sessions')}><ArrowLeft size={14} aria-hidden />Back to chat</button>
          </header>
          {view === 'home' ? <HomeDashboard api={api} refresh={homeTick} agents={customAgents} allAgents={agents} engines={engines} trees={trees}
          needs={needsTotal} pendingSessions={needsSessions} onNeeds={openNeeds}
          onAddSpace={(defaultSpaceId) => setSpaceModal({ defaultSpaceId })} onNewSession={newHomeSession} onOpenSpace={openHomeSpace} onBudget={setBudgetEditor} onHistory={openHistory} onReload={refreshBudgets} />
          : <BoardView goals={goals} spaces={trees.flatMap(({ space }) => space ? [space] : [])} agents={agents} onOpen={openGoal} />}
        </div>}
        {view === 'agents' && <div className={settingsOpen ? 'hidden' : 'contents'}>
          <AgentsView
            onBackToSettings={organizationCaller ? backToSettings : undefined}
            api={api}
            agents={agents.filter(isVisibleAgent)}
            engines={engines}
            spaces={trees.flatMap(({ space }) => space ? [space] : [])}
            goals={goals}
            packets={packets}
            hasMorePackets={Boolean(packetsCursor)}
            focusPacketId={focusPacketId}
            onClearFocusPacket={() => setFocusPacketId(undefined)}
            onOpenAgent={(agent, target, _archived, trigger) => target ? setPanel({ agent, target, trigger }) : showAgent(agent)}
            organizationAgent={organizationAgent} onOrganizationHandled={() => setOrganizationAgent(undefined)}
            refresh={homeTick}
            onReload={async () => { await loadWorkspace(); }}
            onPacketsChanged={async (updated?: Schema['Packet']) => {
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
            }}
            onLoadMorePackets={async () => {
              if (!packetsCursor) return;
              const { data } = await api.request<Page<Schema['Packet']>>(`/packets?limit=200&cursor=${encodeURIComponent(packetsCursor)}`);
              const more = data.items || [];
              setPackets((items) => {
                const seen = new Set(items.map((i) => i.id));
                return [...items, ...more.filter((i) => i.id && !seen.has(i.id))];
              });
              setPacketsCursor(data.next_cursor ?? null);
            }}
          />
        </div>}
        {settingsEntry && (
          <SettingsView key={JSON.stringify([settingsEntry.initialServerId, settingsEntry.initialSkillSlug])}
            initialAgentId={settingsEntry.initialAgentId} initialSkillSlug={settingsEntry.initialSkillSlug}
            onViewAgent={(agent, resource, trigger) => setPanel({ agent, resource, target: 'tools', trigger })}
            onBack={() => { setPanel(settingsEntry.caller); setSettingsEntry(undefined); }}
            openCatalog={settingsEntry.openCatalog}
            initialServerId={settingsEntry.initialServerId}
            returnToOrganization={settingsEntry.returnToOrganization}
            onOrganization={viewOrganization}
            daemonConnection={connection}
            api={api}
            daemonOrigin={node.origin}
            update={update}
            activeTab={settingsTab}
            onChangeTab={setSettingsTab}
            dark={dark}
            onToggleDark={toggleTheme}
            agents={agents}
            onAgentsChanged={async () => { await loadWorkspace(); }}
            revision={settingsRevision}
            terminalSettings={terminalAccess && {
              ...terminalAccess, remote: node.kind === 'remote', canGrant: terminalAllowed, currentDeviceId: node.deviceId,
            }}
            onTerminalChanged={refreshTerminal}
            pairRequests={pair}
          />
        )}
        <div className="workbench-main" hidden={settingsOpen || view !== 'sessions'}>
          <WorkbenchBar
            sidebarTitle={activity && !phone ? 'Activity' : 'Legos Studio'}
            onNewSession={() => {
              if (tab?.kind === 'new') return;
              if (!activeSpaceId) { setSpaceModal({}); return; }
              const checkout = worktrees.find(entry => entry.worktree.id === activeCheckout?.id);
              openNewSession({ spaceId: activeSpaceId, sourceId: checkout?.sourceId, branch: checkout?.worktree.branch });
            }}
            onTerminal={terminalAvailable && preferredTerminal ? () => { if (!fullTerminal) toggleTerminal(); } : undefined}
            agents={chatAgents} engines={engines} tabs={visibleTabs} active={active} sidebarOpen={left} inspectorOpen={right}
            needsSessions={needsSessions} sidebarWidth={width} inspectorWidth={inspectorWidth}
            canBack={back.some((key) => tabs.some((item) => item.key === key))}
            canForward={forward.some((key) => tabs.some((item) => item.key === key))}
            inspectorTab={workspaceInspectorTab} agentInspector={showAgentInspector ? setAgentHeader : undefined} onInspectorTab={(section) => { setInspectorTab(section); if (section === 'history') setHistoryTarget(undefined); }}
            label={tabLabel} onToggleSidebar={() => setLeft(!left)} onToggleInspector={() => setRight(!right)}
            onNavigate={navigate} onOpen={open} onClose={close} />
          <div className="workbench-body">
            {left && !showPageLibrary && <>
              {leftPanel}
              <ResizeHandle orientation="vertical" value={width || defaultWidth('--sidebar-width')} min={180} max={360}
                defaultValue={defaultWidth('--sidebar-width')} label="Resize sidebar"
                onChange={resizeSidebar} />
            </>}
            <div className="conversation">
              {error && <div role="alert" className="error-banner"><span>{error}</span><button aria-label="Dismiss error" className="icon-button" onClick={() => setError('')}><X size={15} /></button></div>}
              {tabs.map((item) => item.kind === 'new' && <NewSessionView key={item.key} api={api} trees={trees} agents={agents} engines={engines}
                visible={!settingsOpen && view === 'sessions' && tab?.key === item.key} target={item.target} onTerminalTarget={setDraftTarget} onAddSpace={() => setSpaceModal({})}
                onClose={() => close(item.key)} onCreated={(next) => handleSessionCreated(item.key, next)} />)}
              {isCodeTab(tab) && worktree && <Suspense fallback={<p className="code-preview-state code-view-message" role="status">Loading preview…</p>}>
                {tab.kind === 'file' ? <CodeViewer key={tab.key} api={api} worktree={worktree} path={tab.path} at={tab.line}
                  refresh={codeTick} diff={diff?.data} notes={reviewNotes} onBack={origin && (() => open(origin))} />
                : <CandidateDiff key={tab.key} title={codeGoal?.title || 'Candidate diff'} worktree={worktree}
                  diff={diff?.data} error={diff?.error} onBack={origin && (() => open(origin))} />}
              </Suspense>}
              {fileTab && fileAgent && <div className="min-h-0 flex-1 overflow-y-auto p-5">
                <div className="mx-auto max-w-3xl space-y-2">
                  <h2 className="text-title font-semibold">{fileTab.label.split(' · ').slice(1).join(' · ')}</h2>
                  <AgentDocument api={api} agentId={fileTab.id} name={fileTab.name} archived={Boolean(fileAgent.archived)} refresh={homeTick}
                    onSaved={async () => { await loadWorkspace(); }} />
                </div>
              </div>}
              {fileTab && !fileAgent && agents.length > 0 && <div className="startup" role="status">This agent is no longer available.</div>}
              {conversation && <div className="conversation" hidden={isCodeTab(tab) || Boolean(fileTab)}>
                <FileOpener value={fileOpener}>{chatThread}</FileOpener>
              </div>}
              {!activeTab && <div className="startup">Open a conversation from the workspace tree.</div>}
              {terminalOpen && <div className="terminal-layout" hidden={!fullTerminal}>
                <Suspense fallback={<p role="status">Opening terminal…</p>}>
                  <TerminalWorkspace api={api} targets={terminalTargets} preferred={terminalEntryTarget}
                    visible={!settingsOpen && view === 'sessions' && fullTerminal} dark={dark} />
                </Suspense>
              </div>}
            </div>
            {right && <>
              <ResizeHandle orientation="vertical" value={inspectorWidth || defaultWidth('--inspector-width')} min={220} max={Math.max(220, Math.floor(window.innerWidth * 0.54))}
                defaultValue={defaultWidth('--inspector-width')} label="Resize inspector" invert
                onChange={(value) => { setInspectorWidth(value); localStorage.setItem('legos.inspector', String(value)); }} />
              <aside className="inspector" data-section={showAgentInspector ? undefined : workspaceInspectorTab} style={{ width: inspectorWidth }} aria-label="Workspace inspector">
                <header className="inspector-header" hidden={showAgentInspector}>
                  <h2>{workspaceInspectorTab === 'history' ? historyTarget?.label || 'Session history' : workspaceInspectorTab === 'memory' ? memoryTarget?.label.replace('memory', 'Memory') || 'Memory' : workspaceInspectorTab === 'explorer' ? spaces.find(space => space.id === activeSpaceId)?.name || 'Explorer' : 'Needs you'}</h2>
                  {phone && workspaceInspectorTab === 'now' && needsTotal > 0 && <span className="text-[var(--warn)]">{needsTotal} need you</span>}
                </header>
                <div className="inspector-content" hidden={showAgentInspector}>
                  {workspaceInspectorTab === 'history' ? (historyTarget
                    ? <HistoryPanel api={api} refresh={homeTick} target={historyTarget} />
                    : <SessionHistoryPanel api={api} sessions={sessions} trees={trees} agents={agents} engines={engines}
                      activeSession={activeSession}
                      activeSpaceId={activeSession?.space_id || (tabScope !== 'direct' ? tabScope : undefined)}
                      onOpen={(session) => open(sessionTab(session))} onSettings={() => openSettings('general')} />)
                  : workspaceInspectorTab === 'explorer' ? worktree ? <Explorer key={worktree.id} api={api} worktree={worktree} diff={diff?.data}
                    refresh={codeTick} selected={reviewPath} choices={choices} otherSources={otherSources} onOpen={(path) => openFile(path)}
                    onChoose={(id) => conversation && setExplorerChoice((old) => ({ ...old, [conversation.id]: id }))} />
                    : <p>{activeSession?.worktree_id ? 'This session’s worktree was removed outside Studio. Start a new session on its branch from the sidebar to browse files.' : 'Open a repository session to browse its files.'}</p>
                  : workspaceInspectorTab === 'memory' ? memoryTarget ? <MemoryPanel api={api} target={memoryTarget} agents={agents}
                    refresh={memoryTick} onError={setError} spaces={spaces} onSource={showSource}
                    selectedNoteId={memoryLink?.scope === memoryTarget.scope + ':' + memoryTarget.id ? memoryLink.id : undefined} /> : <p>Open a conversation to see its memory.</p>
                  : pendingWork}
                </div>
                {showAgentInspector && inspectedAgent && <AgentInspector chatKind={homeCtx ? 'home' : 'agent_chat'} header={agentHeader} lastRequest={messages.slice().reverse().find(message => message.author.kind === 'user')?.parts.find(part => part.text)?.text} key={inspectedAgent.id} api={api} agent={inspectedAgent} agents={agents}
                  spaces={spaces} sessions={sessions} refresh={homeTick + settingsRevision} memoryRefresh={memoryTick} local={isTauri() && node.kind === 'local'}
                  archived={Boolean(inspectedAgent.archived)}
                  onOpenAgentSettings={(target = 'overview', trigger) => setPanel({ agent: inspectedAgent, target, trigger })}
                  activeFile={fileTab?.name}
                  onOpenFile={(name: AgentDocumentName, label: string) => open({ kind: 'agentfile', id: inspectedAgent.id!,
                    key: `agentfile:${inspectedAgent.id}:${name}`, label: `${inspectedAgent.name} · ${label}`, name })}
                  selectedMemoryNote={memoryLink?.scope === 'agent:' + inspectedAgent.id ? memoryLink.id : undefined}
                  needs={profileNeeds}
                  onReload={async () => { await loadWorkspace(); }}
                  onSettings={openSettings}
                  onHomeChat={() => open(agentTab(inspectedAgent))}
                  onSession={session => open(sessionTab(session))}
                  onRun={run => showSource({ chat_id: run.session_id || '', chat_kind: run.session_id ? 'session' : 'agent',
                    agent_id: inspectedAgent.id, turn_id: run.id || '', goal_id: run.goal_id })}
                  onMemorySource={showSource} onError={setError} />}
              </aside>
            </>}
          </div>
        </div>
      </div>
      <StatusBar
        usage={usage}
        engines={engines}
        onRefreshUsage={refreshUsage}
        nodes={nodes}
        activeNode={node}
        connection={connection}
        onSwitchNode={onSwitchNode}
        onAddNode={onAddNode}
        needsCount={needsTotal}
        onOpenNeeds={openNeeds}
        terminalOpen={!settingsOpen && fullTerminal && view === 'sessions'}
        onToggleTerminal={terminalAvailable ? toggleTerminal : undefined}
      />
      {phone && <NavRail phone view={settingsOpen ? 'settings' : view} needsCount={needsTotal} pairPending={pair.items.length} accountOpen={false} onChangeView={navigateRail} onToggleAccount={() => undefined} />}
    </div>
    {addingApp && panelAgent && <ConnectorCatalog api={api} agents={agents} agent={panelAgent}
      onChanged={() => setSettingsRevision(value => value + 1)} onClose={() => setAddingApp(false)} />}
    {panel && panelAgent && !addingApp && !budgetEditor && <AgentSettingsPanel key={panelAgent.id}
      api={api} agent={panelAgent} agents={agents} engines={engines} spaces={spaces}
      refresh={homeTick} memoryRefresh={memoryTick} initialTarget={panel.target}
      archived={Boolean(panelAgent.archived)} protectedAgent={Boolean(panelAgent.implicit_engine || panelAgent.id === home?.agent_id)}
      selectedMemoryNote={memoryLink?.scope === 'agent:' + panelAgent.id ? memoryLink.id : undefined}
      onReload={async () => { await loadWorkspace(); }}
      onTransition={async action => { await transition(panelAgent, action); closePanel(); }}
      onCloseSettings={closePanel} onError={setError}
      onMemorySource={source => { closePanel(); setSettingsEntry(undefined); showSource(source); }}
      onOpenOrganization={() => { closePanel(); setSettingsEntry(undefined); setView('agents'); setOrganizationAgent(panelAgent); }}
      onOpenBudget={() => setBudgetEditor({ scope: 'agent', scope_id: panelAgent.id!, name: panelAgent.name! })}
      appsAndSkills={<AgentApps api={api} agent={panelAgent} refresh={settingsRevision} resource={panel.resource}
        chatKind={panelAgent.id === home?.agent_id ? 'home' : 'agent_chat'} onManage={manageResource}
        onAdd={() => { setPanel({ ...panel, target: 'tools' }); setAddingApp(true); }} />} />}
    {tour && <StudioTour onDone={endTour} />}
    {budgetEditor && <BudgetEditor key={budgetEditor.scope_id} api={api} target={budgetEditor}
      onClose={() => setBudgetEditor(undefined)} onSaved={refreshBudgets} />}
    {spaceModal && <AddSpaceModal api={api} trees={trees} agents={customAgents} defaultSpaceId={spaceModal.defaultSpaceId}
      chooseFolder={isTauri() && node.kind === 'local' ? chooseFolder : undefined}
      onClose={() => setSpaceModal(undefined)} onSaved={() => void loadWorkspace().catch((error) => setError(errorText(error)))} />}
  </main>;
}
