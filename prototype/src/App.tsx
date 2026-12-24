import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Brain,
  ChevronRight,
  Columns2,
  FileCode2,
  FolderPlus,
  FolderTree,
  History,
  Loader2,
  PanelLeft,
  MessagesSquare,
  Moon,
  PanelRight,
  RotateCcw,
  SquareTerminal,
  Sun,
  Plus,
  Search,
  Settings,
  SlidersHorizontal,
  X,
} from 'lucide-react';
import { AddSpaceModal } from './components/AddSpaceModal';
import { SpaceSettingsDialog } from './components/SpaceSettingsDialog';
import { AgentIcon } from './components/AgentIcon';
import { AgentPage, AGENT_TABS, type PanelTab } from './components/AgentPage';
import { AGENT_FILES } from './data/agentHome';
import { AgentsView } from './components/AgentsView';
import { ChatThread } from './components/ChatThread';
import { AGENT_DOCUMENTS, AgentDocument, type AgentDocumentName } from './components/AgentDocument';
import { CodeViewer } from './components/CodeViewer';
import { CommandPalette } from './components/CommandPalette';
import { HomeDashboard } from './components/HomeDashboard';
import { MetricsView } from './components/MetricsView';
import { NavRail } from './components/NavRail';
import { NewSessionView } from './components/NewSessionView';
import { ChatPrefs, DEFAULT_CHAT_PREFS, clampTextSize, loadChatPrefs, saveChatPrefs } from './components/ChatSettings';
import { ResizeHandle } from './components/ResizeHandle';
import { OverviewList } from './components/OverviewList';
import { RightInspector } from './components/RightInspector';
import { BoardView } from './components/BoardView';
import { OnboardingV3 } from './components/OnboardingV3';
import { UpdateCard, useAppUpdate } from './components/UpdateCard';
import { Tour, type TourStep } from './components/TourHint';
import type { OpeningResult } from './components/OrchestratorChat';
import { DeliverableTab } from './components/Deliverable';
import { GoalTypeIcon } from './components/GoalTypeIcon';
import { ChatTerminalToggle, SessionTerminal } from './components/Terminal';
import { TerminalWorkspace } from './components/TerminalWorkspace';
import type { SessionView } from './components/Terminal';
import { DELIVERABLE_LABEL, deliverableTabId, seededSessions, useGoalChats } from './hooks/useGoalChats';
import { buildOverview } from './lib/overview';
import type { OverviewItem } from './lib/overview';
import { SettingsView } from './components/SettingsView';
import { StatusBar } from './components/StatusBar';
import {
  type NewSessionTarget,
  WorkspaceSidebar,
  sessionRunning,
} from './components/WorkspaceSidebar';
import {
  ENGINES,
  getCodeFiles,
  INITIAL_A2A_PACKETS,
  INITIAL_ACTIVITIES,
  INITIAL_AGENTS,
  INITIAL_HEALTHZ_LOG,
  INITIAL_HEALTHZ_STATE,
  INITIAL_MCP_SERVERS,
  INITIAL_MEMORIES,
  INITIAL_PLUGIN_SKILLS,
  INITIAL_SESSIONS,
  INITIAL_SETTINGS,
  INITIAL_SOURCES,
  INITIAL_SPACES,
  MERGED_MEMORY_ITEM,
} from './data/initialData';
import type {
  A2APacket,
  ActivityEntry,
  GoalEntry,
  AgentProfile,
  ApprovalPolicy,
  EngineId,
  HandoffOffer,
  HealthzLogEntry,
  HealthzWorkflowState,
  InspectorTab,
  McpServer,
  MemoryItem,
  NavView,
  PluginSkill,
  SessionRecord,
  SettingsTab,
  WorkspaceSettings,
  WorkspaceSpace,
} from './types/studio';

interface PaneLayout {
  sidebar: number;
  inspector: number;
  dock: number;
  split: number;
}

const LAYOUT_KEY = 'legos.layout.v1';
const ONBOARDED_KEY = 'legos.onboarded.v1';
const TOUR_PARAM = new URLSearchParams(window.location.search).get('tour') === '1';

const TOUR_STEPS: TourStep[] = [
  { target: 'rail', title: 'Move around', body: 'Home, Sessions, Board and Org live on the rail.' },
  { target: 'sidebar', title: 'Your agents and spaces', body: 'Your agents are at the top. Below them, each space with its repos, branches and sessions.' },
  { target: 'needs', title: 'Needs you', body: 'Approvals and questions that wait for you show up here.' },
  { target: 'composer', title: 'Write to an agent', body: 'Pick the context, model and access level. Enter sends.' },
  { target: 'home-chat', title: 'Back to Rhea', body: 'Plan with her or give her a task.' },
];
const DEFAULT_LAYOUT: PaneLayout = { sidebar: 280, inspector: 320, dock: 220, split: 50 };
const PANE_LIMITS = {
  sidebar: [220, 420],
  inspector: [260, 480],
  dock: [120, 480],
  split: [25, 75],
} as const;

function loadLayout(): PaneLayout {
  try {
    const saved = JSON.parse(localStorage.getItem(LAYOUT_KEY) || '{}');
    return { ...DEFAULT_LAYOUT, ...saved };
  } catch {
    return DEFAULT_LAYOUT;
  }
}

function nowTime(): string {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

export default function App() {
  const [dark, setDark] = useState(() => new URLSearchParams(window.location.search).get('theme') === 'dark');
  const [view, setView] = useState<NavView>(TOUR_PARAM ? 'sessions' : (['settings', 'agents'] as const).find((v) => v === new URLSearchParams(window.location.search).get('view')) ?? 'home');
  const update = useAppUpdate();
  const openWorkerRef = useRef(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>(() => {
    const section = new URLSearchParams(window.location.search).get('section');
    return section === 'mcp' || section === 'skills' ? section : 'general';
  });
  const [openCatalog, setOpenCatalog] = useState(false);
  const [fromStudio, setFromStudio] = useState(false);
  const [settingsCaller, setSettingsCaller] = useState<NavView>('home');
  const [settingsAgent, setSettingsAgent] = useState<{ agentId: string; capabilityId?: string }>();
  const [activityOpen, setActivityOpen] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const [tour, setTour] = useState(TOUR_PARAM);
  const [onboardingV3, setOnboardingV3] = useState(() => new URLSearchParams(window.location.search).get('onboarding') === 'v0.3' || (localStorage.getItem(ONBOARDED_KEY) !== 'true' && !TOUR_PARAM && view !== 'settings' && view !== 'agents'));
  const [layout, setLayout] = useState<PaneLayout>(loadLayout);
  const [chatPrefs, setChatPrefs] = useState<ChatPrefs>(loadChatPrefs);
  useEffect(() => {
    saveChatPrefs(chatPrefs);
  }, [chatPrefs]);
  const setPane = (key: keyof PaneLayout) => (value: number) =>
    setLayout((prev) => ({ ...prev, [key]: value }));
  useEffect(() => {
    localStorage.setItem(LAYOUT_KEY, JSON.stringify(layout));
  }, [layout]);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('explorer');

  // Core workspace collections
  const [spaces, setSpaces] = useState<WorkspaceSpace[]>(INITIAL_SPACES);
  const [settingsSpaceId, setSettingsSpaceId] = useState<string | null>(null);
  const [agentPanel, setAgentPanel] = useState<{ id: string; tab: PanelTab }>();
  const [agentFiles, setAgentFiles] = useState<Record<string, Record<string, string>>>({});
  const filesFor = (agent: AgentProfile) => agentFiles[agent.id] ?? {
    ...AGENT_FILES,
    'SOUL.md': `# ${agent.name}\n\n${agent.soul}\n`,
  };
  const saveAgentFile = (agent: AgentProfile, name: string, content: string) => {
    setAgentFiles((prev) => ({ ...prev, [agent.id]: { ...filesFor(agent), ...prev[agent.id], [name]: content } }));
  };
  const [agents, setAgents] = useState<AgentProfile[]>(INITIAL_AGENTS);
  const [a2aPackets, setA2aPackets] = useState<A2APacket[]>(INITIAL_A2A_PACKETS);
  const [mcpServers, setMcpServers] = useState<McpServer[]>(INITIAL_MCP_SERVERS);
  const [pluginSkills, setPluginSkills] = useState<PluginSkill[]>(INITIAL_PLUGIN_SKILLS);
  const [activities, setActivities] = useState<ActivityEntry[]>(INITIAL_ACTIVITIES);
  const [sources, setSources] = useState(INITIAL_SOURCES);
  const [sessions, setSessions] = useState<SessionRecord[]>(() => [
    ...INITIAL_SESSIONS,
    ...seededSessions(INITIAL_SPACES),
  ]);
  const [memories, setMemories] = useState<MemoryItem[]>(INITIAL_MEMORIES);
  const [settings, setSettings] = useState<WorkspaceSettings>(INITIAL_SETTINGS);
  const [policy, setPolicy] = useState<ApprovalPolicy>('ask');

  // Workbench tabs & prev/next history
  const [openTabs, setOpenTabs] = useState<string[]>([
    'healthz',
    'slow',
    'file:handlers/health.go',
  ]);
  const [activeTab, setActiveTab] = useState<string>('healthz');
  const [tabHistory, setTabHistory] = useState<string[]>(['healthz']);
  const [tabHistoryIdx, setTabHistoryIdx] = useState<number>(0);
  const [draft, setDraft] = useState('');
  const [splitTab, setSplitTab] = useState<string | null>(null);
  const [splitDraft, setSplitDraft] = useState('');
  const panesRef = useRef<HTMLDivElement>(null);
  const [terminalFor, setTerminalFor] = useState<string | undefined>();
  const toggleTerminalRef = useRef<() => void>(() => {});
  const [sessionViews, setSessionViews] = useState<Record<string, SessionView>>({});
  const [newSessionTarget, setNewSessionTarget] =
    useState<NewSessionTarget | null>(null);

  // Flagship healthz workflow state
  const [healthzState, setHealthzState] = useState<HealthzWorkflowState>(
    INITIAL_HEALTHZ_STATE
  );
  const [healthzLog, setHealthzLog] = useState<HealthzLogEntry[]>(INITIAL_HEALTHZ_LOG);
  const [typing, setTyping] = useState<{ agentId: string; verb: string } | null>(null);

  // Overlays
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [newTabMenuOpen, setNewTabMenuOpen] = useState(false);
  const [newTabFilter, setNewTabFilter] = useState('');
  const [addSpaceModal, setAddSpaceModal] = useState<{
    open: boolean;
    defaultSpaceId?: string;
  }>({ open: false });
  const [accountOpen, setAccountOpen] = useState(false);

  const timersRef = useRef<number[]>([]);
  const schedule = useCallback((ms: number, fn: () => void) => {
    const id = window.setTimeout(fn, ms);
    timersRef.current.push(id);
  }, []);

  const clearScheduled = useCallback(() => {
    timersRef.current.forEach((id) => window.clearTimeout(id));
    timersRef.current = [];
  }, []);

  useEffect(() => {
    return () => clearScheduled();
  }, [clearScheduled]);

  // Sync Tailwind v4 dark class on <html>
  useEffect(() => {
    document.documentElement.classList.toggle('dark', dark);
  }, [dark]);

  // Increment waitedSeconds while command approval is pending
  useEffect(() => {
    if (healthzState.approval !== 'pending') return;
    const id = window.setInterval(() => {
      setHealthzState((prev) => ({ ...prev, waitedSeconds: prev.waitedSeconds + 1 }));
    }, 1000);
    return () => window.clearInterval(id);
  }, [healthzState.approval]);

  // Global shortcuts: ⌘K search, ⌘B left bar, ⌘I right bar, ⌘J terminal, ⌘= ⌘- ⌘0 chat text size, Esc close popovers
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'b') {
        e.preventDefault();
        setSidebarOpen((v) => !v);
      } else if ((e.metaKey || e.ctrlKey) && view === 'sessions' && ['=', '+', '-', '0'].includes(e.key)) {
        e.preventDefault();
        setChatPrefs((prev) => ({
          ...prev,
          textSize:
            e.key === '0'
              ? DEFAULT_CHAT_PREFS.textSize
              : clampTextSize(prev.textSize + (e.key === '-' ? -1 : 1)),
        }));
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'j') {
        e.preventDefault();
        toggleTerminalRef.current();
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'i') {
        e.preventDefault();
        setInspectorOpen((v) => !v);
      } else if (e.key === 'Escape') {
        setNewTabMenuOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [view]);

  const files = useMemo(
    () =>
      getCodeFiles(
        healthzState.fixDone,
        healthzState.reviewDone,
        healthzState.noteState
      ),
    [healthzState.fixDone, healthzState.reviewDone, healthzState.noteState]
  );

  const pushLog = useCallback((...entries: Omit<HealthzLogEntry, 'id'>[]) => {
    setHealthzLog((prev) => [
      ...prev,
      ...entries.map((e, i) => ({
        ...e,
        id: `log-${Date.now()}-${i}-${Math.random().toString(36).slice(2, 6)}`,
        time: e.time || nowTime(),
      })),
    ]);
  }, []);

  const pushA2A = useCallback((packet: Omit<A2APacket, 'id' | 'timestamp'>) => {
    const nextId = `A2A-${108 + Math.floor(Math.random() * 800)}`;
    setA2aPackets((prev) => [
      {
        ...packet,
        id: nextId,
        timestamp: nowTime(),
      },
      ...prev,
    ]);
  }, []);

  const navigateView = useCallback((nextView: NavView, nextSettingsTab?: SettingsTab) => {
    if (nextView !== 'settings' || view !== 'settings') {
      setSettingsAgent(undefined);
      setFromStudio(false);
    }
    if (nextView === 'settings' && view !== 'settings') {
      setSettingsCaller(view);
      setOpenCatalog(view === 'home' && nextSettingsTab === 'mcp');
    }
    setView(nextView);
    if (nextSettingsTab) setSettingsTab(nextSettingsTab);
  }, [view]);

  // Tabs belong to a space; the strip shows the active space's tabs plus the global ones (new, terminal).
  const scopeOf = useCallback(
    (tabId: string): string | null => {
      if (tabId.startsWith('deliv:')) return tabId.split(':')[1];
      if (tabId.startsWith('file:')) return 'payments';
      if (tabId.startsWith('agentfile:')) return 'direct';
      return sessions.find((x) => x.id === tabId)?.spaceId ?? null;
    },
    [sessions]
  );
  const [tabScope, setTabScope] = useState('payments');
  const needsSessionIdsRef = useRef<Set<string>>(new Set());

  const openTab = useCallback((id: string) => {
    setView('sessions');
    setSessions((prev) => (prev.some((x) => x.id === id && x.inHistory) ? prev.map((x) => (x.id === id ? { ...x, inHistory: false } : x)) : prev));
    setOpenTabs((prev) => (prev.includes(id) ? prev : [...prev, id]));
    setActiveTab(id);
    setTabHistory((prev) => {
      const sliced = prev.slice(0, tabHistoryIdx + 1);
      if (sliced[sliced.length - 1] === id) return sliced;
      const next = [...sliced, id];
      setTabHistoryIdx(next.length - 1);
      return next;
    });
  }, [tabHistoryIdx]);

  const canGoBack = tabHistoryIdx > 0;
  const canGoForward = tabHistoryIdx < tabHistory.length - 1;

  const goBackTab = useCallback(() => {
    if (tabHistoryIdx <= 0) return;
    const nextIdx = tabHistoryIdx - 1;
    const targetId = tabHistory[nextIdx];
    setTabHistoryIdx(nextIdx);
    setOpenTabs((prev) => (prev.includes(targetId) ? prev : [...prev, targetId]));
    setActiveTab(targetId);
  }, [tabHistory, tabHistoryIdx]);

  const goForwardTab = useCallback(() => {
    if (tabHistoryIdx >= tabHistory.length - 1) return;
    const nextIdx = tabHistoryIdx + 1;
    const targetId = tabHistory[nextIdx];
    setTabHistoryIdx(nextIdx);
    setOpenTabs((prev) => (prev.includes(targetId) ? prev : [...prev, targetId]));
    setActiveTab(targetId);
  }, [tabHistory, tabHistoryIdx]);

  const openNewSession = useCallback(
    (target?: NewSessionTarget) => {
      setNewSessionTarget(target || null);
      openTab('new');
    },
    [openTab]
  );

  const handleOpenDirectAgent = useCallback(
    (agentId: string, forceNew = false) => {
      const existing = sessions.find(
        (s) => s.spaceId === 'direct' && s.leadAgentId === agentId
      );
      if (existing && !forceNew) {
        openTab(existing.id);
        return;
      }
      const ag = agents.find((a) => a.id === agentId) || agents[0];
      const count = sessions.filter(
        (s) => s.spaceId === 'direct' && s.leadAgentId === agentId
      ).length;
      const id = `dm-${agentId}-${Date.now()}`;
      const newDirect: SessionRecord = {
        id,
        title: count === 0 ? 'Direct chat' : `Direct chat #${count + 1}`,
        spaceId: 'direct',
        leadAgentId: ag.id,
        kind: 'custom',
        createdAt: 'now',
        messages: [
          {
            id: `dm-init-${Date.now()}`,
            sender: 'agent',
            agentId: ag.id,
            text: `Direct thread open with ${ag.name} (${ag.role}). Ask me anything directly or attach a repo below if you want me to inspect code.`,
            time: nowTime(),
          },
        ],
      };
      setSessions((prev) => [newDirect, ...prev]);
      openTab(id);
    },
    [agents, openTab, sessions]
  );

  // Closing a chat tab moves its session to history; opening it from there brings it back to the sidebar.
  const closeTab = useCallback(
    (id: string) => {
      const s = sessions.find((x) => x.id === id);
      const live = s && (sessionRunning(s, typing?.agentId ?? null, healthzState.approval === 'pending') || needsSessionIdsRef.current.has(id));
      if (s && !live) setSessions((prev) => prev.map((x) => (x.id === id ? { ...x, inHistory: true } : x)));
      setOpenTabs((prev) => {
        const next = prev.filter((t) => t !== id);
        if (id === splitTab) setSplitTab(null);
        if (activeTab === id) {
          const scope = scopeOf(id);
          const pick = [...next].reverse().find((t) => scopeOf(t) === scope) ?? [...next].reverse().find((t) => scopeOf(t) === null);
          if (!pick) next.push('new');
          setActiveTab(pick ?? 'new');
        }
        return next;
      });
    },
    [activeTab, splitTab, scopeOf, sessions, typing, healthzState.approval]
  );

  useEffect(() => {
    const scope = scopeOf(activeTab);
    if (scope) setTabScope(scope);
  }, [activeTab, scopeOf]);
  const visibleTabs = openTabs.filter((t) => {
    const scope = scopeOf(t);
    return scope === null || scope === tabScope;
  });

  const openFile = useCallback(
    (path: string) => {
      openTab(`file:${path}`);
    },
    [openTab]
  );

  // Healthz workflow transitions
  const startProposal = useCallback(() => {
    if (healthzState.started) return;
    pushLog({ kind: 'started' }, { kind: 'kaiWork' });
    setHealthzState((prev) => ({ ...prev, started: true }));
    setTyping({ agentId: 'kai', verb: 'editing payments-api worktree' });

    pushA2A({
      type: 'DELEGATE',
      fromId: 'rhea',
      toId: 'kai',
      goalRef: 'GOAL-419 · /healthz endpoint',
      summary: 'Implement GET /healthz outside auth in job/kai-healthz with unit tests.',
      tokenBudget: '40k tokens',
      status: 'delivered',
    });

    schedule(1600, () => {
      if (policy === 'allow-tests') {
        setHealthzState((prev) => ({
          ...prev,
          editsDone: true,
          approval: 'always-approved',
        }));
        pushLog({ kind: 'approval' }, { kind: 'kaiTest' });
        setTyping({ agentId: 'kai', verb: 'running go test ./...' });
        schedule(1800, () => {
          setHealthzState((prev) => ({ ...prev, testsDone: true }));
          pushLog({ kind: 'irisReview' });
          setTyping({ agentId: 'iris', verb: 'reviewing the diff' });
          schedule(1900, () => {
            setHealthzState((prev) => ({ ...prev, reviewDone: true }));
            setTyping(null);
          });
        });
      } else {
        setHealthzState((prev) => ({
          ...prev,
          editsDone: true,
          approval: 'pending',
        }));
        pushLog({ kind: 'approval' });
        setTyping(null);
      }
    });
  }, [healthzState.started, policy, pushA2A, pushLog, schedule]);

  const approveCommand = useCallback(
    (always = false) => {
      if (healthzState.approval !== 'pending') return;
      if (always) setPolicy('allow-tests');
      setHealthzState((prev) => ({
        ...prev,
        approval: always ? 'always-approved' : 'approved',
      }));
      setA2aPackets((prev) =>
        prev.map((p) =>
          p.id === 'A2A-105' ? { ...p, status: 'completed' } : p
        )
      );
      pushLog({ kind: 'kaiTest' });
      setTyping({ agentId: 'kai', verb: 'running go test ./...' });

      schedule(1700, () => {
        setHealthzState((prev) => ({ ...prev, testsDone: true }));
        pushLog({ kind: 'irisReview' });
        pushA2A({
          type: 'REVIEW_REQUEST',
          fromId: 'kai',
          toId: 'iris',
          goalRef: 'GOAL-419 · /healthz endpoint',
          summary: 'All go test ./... packages passed. Requesting diff review on job/kai-healthz.',
          tokenBudget: '12k tokens',
          status: 'delivered',
        });
        setTyping({ agentId: 'iris', verb: 'reviewing Kai’s diff' });

        schedule(1900, () => {
          setHealthzState((prev) => ({ ...prev, reviewDone: true }));
          pushA2A({
            type: 'CHANGE_REQUEST',
            fromId: 'iris',
            toId: 'kai',
            goalRef: 'GOAL-419 · /healthz endpoint',
            summary: 'handlers/health.go:9 — return 503 when db.PingContext returns an error.',
            tokenBudget: '8k tokens',
            status: 'delivered',
          });
          setTyping(null);
        });
      });
    },
    [healthzState.approval, pushA2A, pushLog, schedule]
  );

  const denyCommand = useCallback(() => {
    if (healthzState.approval !== 'pending') return;
    setHealthzState((prev) => ({ ...prev, approval: 'denied' }));
    pushLog({ kind: 'kaiStopped' });
    setTyping(null);
  }, [healthzState.approval, pushLog]);

  const fixReviewNote = useCallback(
    (userMsg?: string) => {
      if (healthzState.noteState !== 'open') return;
      pushLog(
        { kind: 'user', text: userMsg || '@Kai please handle Iris’s note' },
        { kind: 'kaiFix' }
      );
      setHealthzState((prev) => ({ ...prev, noteState: 'fix' }));
      setTyping({ agentId: 'kai', verb: 'adding DB ping & 503 test' });

      schedule(1800, () => {
        setHealthzState((prev) => ({ ...prev, fixDone: true }));
        pushLog({ kind: 'goalMet' });
        setTyping(null);
      });
    },
    [healthzState.noteState, pushLog, schedule]
  );

  const skipReviewNote = useCallback(() => {
    if (healthzState.noteState !== 'open') return;
    setHealthzState((prev) => ({ ...prev, noteState: 'skip' }));
    pushLog({ kind: 'goalMet' });
  }, [healthzState.noteState, pushLog]);

  const mergeGoal = useCallback(
    (mode: 'merge' | 'pr') => {
      if (healthzState.merged) return;
      setHealthzState((prev) => ({ ...prev, merged: true, mergeMode: mode }));
      pushLog({ kind: 'merged' });
      pushA2A({
        type: 'MEMORY_SYNC',
        fromId: 'iris',
        toId: 'rhea',
        goalRef: 'SPACE · Payments platform',
        summary: 'Saved convention: health endpoints return 503 on DB ping failure.',
        tokenBudget: '1.2k tokens',
        status: 'completed',
      });
      if (settings.autoMemory) {
        setMemories((prev) =>
          prev.some((m) => m.id === MERGED_MEMORY_ITEM.id)
            ? prev
            : [MERGED_MEMORY_ITEM, ...prev]
        );
      }
    },
    [healthzState.merged, pushA2A, pushLog, settings.autoMemory]
  );

  const askCost = useCallback(() => {
    if (healthzState.costShown) return;
    pushLog({ kind: 'user', text: 'What did this cost?' });
    setTyping({ agentId: 'rhea', verb: 'pulling goal metrics' });
    schedule(800, () => {
      setHealthzState((prev) => ({ ...prev, costShown: true }));
      pushLog({ kind: 'cost' });
      setTyping(null);
    });
  }, [healthzState.costShown, pushLog, schedule]);

  const askNewAgent = useCallback(
    (text?: string) => {
      openTab('healthz');
      if (healthzState.agentFormOpen && !healthzState.agentCreatedId) return;
      pushLog(
        { kind: 'user', text: text || '/agent new tester' },
        { kind: 'agentForm' }
      );
      setHealthzState((prev) => ({
        ...prev,
        agentFormOpen: true,
        agentCreatedId: null,
      }));
    },
    [healthzState.agentCreatedId, healthzState.agentFormOpen, openTab, pushLog]
  );

  const createAgentInline = useCallback(
    (payload: { name: string; role: string; engine: EngineId; skills: string[] }) => {
      const id = `agent-${Date.now()}`;
      const newAgent: AgentProfile = {
        id,
        name: payload.name,
        role: payload.role,
        title: payload.role,
        reportsTo: 'rhea',
        engine: payload.engine,
        character: 'mechanic',
        color: '#0369a1',
        fg: '#ffffff',
        soul: 'Every change ends with a test that would have caught the bug.',
        skills: payload.skills,
        spaces: ['Payments platform'],
        budgetMonthlyUsd: 80,
        spentMonthlyUsd: 0,
        heartbeat: 'On task assignment',
        stats: { jobs7d: 0, successRate: '—', firstToken: '—' },
      };
      setAgents((prev) => [...prev, newAgent]);
      setHealthzState((prev) => ({ ...prev, agentCreatedId: id }));
      pushLog({
        kind: 'agentJoined',
        text: `${payload.name} joined Payments platform · reports to Rhea · runs on ${payload.engine}`,
      });
    },
    [pushLog]
  );

  const resetHealthz = useCallback(() => {
    clearScheduled();
    setTyping(null);
    setHealthzState({
      proposal: false,
      started: false,
      editsDone: false,
      approval: null,
      testsDone: false,
      reviewDone: false,
      noteState: 'open',
      fixDone: false,
      merged: false,
      mergeMode: null,
      diffOpen: false,
      costShown: false,
      agentFormOpen: false,
      agentCreatedId: null,
      waitedSeconds: 0,
    });
    setHealthzLog([
      { id: 'r-1', kind: 'welcome', time: nowTime() },
      { id: 'r-2', kind: 'sources' },
    ]);
  }, [clearScheduled]);

  const sendHealthzMessage = useCallback(
    (raw?: string) => {
      const text = (raw ?? draft).trim();
      if (!text) return;
      setDraft('');

      if (/^\/agent|new agent|make.*agent/i.test(text)) {
        askNewAgent(text);
        return;
      }
      if (/cost|how long|how much|metrics/i.test(text)) {
        askCost();
        return;
      }
      if (!healthzState.proposal) {
        pushLog({ kind: 'user', text });
        setTyping({ agentId: 'rhea', verb: 'drafting goal & checks' });
        schedule(1000, () => {
          setHealthzState((prev) => ({ ...prev, proposal: true }));
          pushLog({ kind: 'proposal' });
          setTyping(null);
        });
        return;
      }
      if (!healthzState.started) {
        pushLog({ kind: 'user', text });
        startProposal();
        return;
      }
      if (healthzState.approval === 'pending') {
        if (/why/i.test(text)) {
          pushLog(
            { kind: 'user', text },
            {
              kind: 'ack',
              agentId: 'kai',
              text: 'Running go test ./... verifies both the new /healthz handler and that moving route registration before auth middleware did not regress existing ledger tests.',
            }
          );
          return;
        }
        pushLog({ kind: 'user', text });
        if (/no|reject|stop|don/i.test(text)) denyCommand();
        else approveCommand(false);
        return;
      }
      if (healthzState.approval === 'denied') {
        pushLog({ kind: 'user', text }, { kind: 'approval' });
        setHealthzState((prev) => ({ ...prev, approval: 'pending' }));
        return;
      }
      if (healthzState.reviewDone && healthzState.noteState === 'open') {
        fixReviewNote(text);
        return;
      }
      if (
        healthzState.reviewDone &&
        !healthzState.merged &&
        (healthzState.fixDone || healthzState.noteState === 'skip')
      ) {
        pushLog({ kind: 'user', text });
        mergeGoal(/pr|pull/i.test(text) ? 'pr' : 'merge');
        return;
      }
      pushLog({ kind: 'user', text }, { kind: 'ack' });
    },
    [
      approveCommand,
      askCost,
      askNewAgent,
      denyCommand,
      draft,
      fixReviewNote,
      healthzState,
      mergeGoal,
      pushLog,
      schedule,
      startProposal,
    ]
  );

  const handleSendCustomMessage = useCallback(
    (sessionId: string, text: string) => {
      const targetSession = sessions.find((s) => s.id === sessionId);
      if (!targetSession) return;
      const userMsgId = `u-${Date.now()}`;
      setSessions((prev) =>
        prev.map((s) =>
          s.id === sessionId
            ? {
                ...s,
                messages: [
                  ...s.messages,
                  { id: userMsgId, sender: 'user', text, time: nowTime() },
                ],
              }
            : s
        )
      );

      schedule(650, () => {
        const replyText =
          sessionId === 'slow'
            ? 'Checked `internal/ledger/lock.go`. The weekly settlement cron runs `LOCK TABLE ledger_entries IN SHARE ROW EXCLUSIVE MODE` at 17:00 UTC Fridays, blocking `/checkout` writes for up to 45 s. Shifting it to Sunday 03:00 UTC or switching to row-level `FOR UPDATE SKIP LOCKED` removes the spike.'
            : `Got it. I have scoped "${text}" inside ${
                targetSession.repoName
                  ? `${targetSession.repoName} (${targetSession.branch})`
                  : 'this space'
              } and loaded the relevant space memory. Tell me when you want me to convert this into a tracked goal with checks.`;

        setSessions((prev) =>
          prev.map((s) =>
            s.id === sessionId
              ? {
                  ...s,
                  messages: [
                    ...s.messages,
                    {
                      id: `a-${Date.now()}`,
                      sender: 'agent',
                      agentId: s.leadAgentId,
                      text: replyText,
                      time: nowTime(),
                      tools:
                        sessionId === 'slow'
                          ? [
                              {
                                id: `t-${Date.now()}`,
                                kind: 'read',
                                title: 'payments-api/internal/ledger/lock.go',
                                filePath: 'internal/ledger/lock.go',
                                duration: '0.3s',
                              },
                            ]
                          : undefined,
                    },
                  ],
                }
              : s
          )
        );
      });
    },
    [schedule, sessions]
  );

  const handleAcceptSlowGoal = useCallback((sessionId: string) => {
    setSessions((prev) =>
      prev.map((s) =>
        s.id === sessionId
          ? {
              ...s,
              goalTitle: 'Move settlement off Friday peak (p95 < 500 ms)',
              goalActive: true,
              messages: [
                ...s.messages.map((m) =>
                  m.goalOffer
                    ? { ...m, goalOffer: { ...m.goalOffer, accepted: true } }
                    : m
                ),
                {
                  id: `sys-${Date.now()}`,
                  sender: 'system',
                  text: 'Goal created · Move weekly settlement cron off Friday peak window',
                  time: nowTime(),
                },
              ],
            }
          : s
      )
    );
  }, []);

  const handleHandoff = (session: SessionRecord, messageId: string, index: number, accept: boolean) => {
    const offer = session.messages.find((m) => m.id === messageId)?.handoffs?.[index];
    if (!offer || offer.state !== 'open') return;
    const update = (change: Partial<HandoffOffer>) =>
      setSessions((prev) => prev.map((s) => (s.id !== session.id ? s : {
        ...s,
        messages: s.messages.map((m) => (m.id !== messageId ? m : {
          ...m,
          handoffs: m.handoffs?.map((h, i) => (i === index ? { ...h, ...change } : h)),
        })),
      })));
    if (!accept) {
      update({ state: 'declined' });
      return;
    }
    const spaceName = spaces.find((s) => s.id === session.spaceId)?.name ?? '';
    const created = offer.newAgent;
    setAgents((prev) => created
      ? [...prev, {
          ...prev[0], ...created, id: offer.agentId, reportsTo: session.leadAgentId, spaces: [spaceName], spentMonthlyUsd: 0,
          heartbeat: 'On task assignment', stats: { jobs7d: 0, successRate: '—', firstToken: '—' },
        }]
      : prev.map((a) => (a.id === offer.agentId && !a.spaces.includes(spaceName) ? { ...a, spaces: [...a.spaces, spaceName] } : a)));
    const id = `ses-${Date.now()}`;
    setSessions((prev) => [{
      id,
      title: offer.title,
      spaceId: session.spaceId,
      repoName: session.repoName,
      branch: `legos/${offer.agentId}`,
      leadAgentId: offer.agentId,
      kind: 'custom',
      createdAt: 'just now',
      messages: [{ id: `${id}-1`, sender: 'agent', agentId: session.leadAgentId, text: offer.brief, time: nowTime() }],
    }, ...prev]);
    update({ state: 'working', sessionId: id });
    schedule(4000, () => {
      setSessions((prev) => prev.map((s) => (s.id !== id ? s : {
        ...s, messages: [...s.messages, { id: `${id}-2`, sender: 'agent', agentId: offer.agentId, text: offer.result, time: nowTime() }],
      })));
      update({ state: 'done' });
    });
  };

  const handleCreateSession = useCallback(
    (config: {
      title: string;
      spaceId: string;
      repoName?: string;
      branch?: string;
      leadAgentId: string;
      initialPrompt: string;
    }) => {
      const id = `ses-${Date.now()}`;
      const spaceObj = spaces.find((s) => s.id === config.spaceId);
      const newSession: SessionRecord = {
        id,
        title: config.title,
        spaceId: config.spaceId,
        repoName: config.repoName,
        branch: config.branch,
        leadAgentId: config.leadAgentId,
        kind: 'custom',
        createdAt: 'just now',
        messages: [
          {
            id: `u-${Date.now()}`,
            sender: 'user',
            text: config.initialPrompt,
            time: nowTime(),
          },
          {
            id: `a-${Date.now() + 1}`,
            sender: 'agent',
            agentId: config.leadAgentId,
            text: config.repoName
              ? `Ready in ${config.repoName} on ${config.branch}. Loaded ${memories.length} space memory notes and ${mcpServers.filter((m) => m.enabled).length} MCP servers. I will pause before running any shell commands.`
              : `Session open in ${spaceObj?.name || 'this space'} with ${memories.length} memory notes loaded. Share links or questions and I will synthesize them here.`,
            time: nowTime(),
          },
        ],
      };
      setSessions((prev) => [newSession, ...prev]);
      if (spaceObj) {
        setAgents((prev) => prev.map((ag) => (ag.id === config.leadAgentId && !ag.spaces.includes(spaceObj.name)
          ? { ...ag, spaces: [...ag.spaces, spaceObj.name] } : ag)));
      }
      if (config.repoName && config.branch) {
        setSpaces((prev) =>
          prev.map((sp) =>
            sp.id === config.spaceId
              ? {
                  ...sp,
                  repos: sp.repos.map((rp) => {
                    if (rp.name !== config.repoName) return rp;
                    if (
                      config.branch === rp.defaultBranch ||
                      rp.activeWorktrees.includes(config.branch!)
                    ) {
                      return rp;
                    }
                    return {
                      ...rp,
                      activeWorktrees: [config.branch!, ...rp.activeWorktrees],
                    };
                  }),
                }
              : sp
          )
        );
      }
      setNewSessionTarget(null);
      setActivities((prev) => [
        {
          id: `act-${Date.now()}`,
          runCode: `RUN_00${420 + prev.length}`,
          title: config.title,
          spaceName: config.repoName
            ? `${spaceObj?.name || 'Space'} · ${config.repoName}`
            : spaceObj?.name || 'Space',
          agentId: config.leadAgentId,
          costUsd: '$0.12',
          tokens: '1.4k',
          status: 'In Progress',
          date: 'Just now',
          targetSessionId: id,
        },
        ...prev,
      ]);
      setOpenTabs((prev) => [...prev.filter((t) => t !== 'new'), id]);
      setActiveTab(id);
      setView('sessions');
    },
    [mcpServers, memories.length, spaces]
  );

  const handleAddSpace = useCallback(
    (
      newSpace: WorkspaceSpace,
      initialRepo?: { name: string; remoteUrl: string; defaultBranch: string }
    ) => {
      setSpaces((prev) => [...prev, newSpace]);
      if (initialRepo) {
        setSources((prev) => [
          ...prev,
          {
            id: `src-${Date.now()}`,
            kind: 'repo',
            name: initialRepo.name,
            location: `${initialRepo.remoteUrl} · ${initialRepo.defaultBranch}`,
            enabled: true,
            preview: `Connected repository inside ${newSpace.name}.`,
          },
        ]);
      }
      setActivities((prev) => [
        {
          id: `act-${Date.now()}`,
          runCode: `RUN_00${420 + prev.length}`,
          title: initialRepo
            ? `Provisioned space "${newSpace.name}" + ${initialRepo.name}`
            : `Provisioned space "${newSpace.name}"`,
          spaceName: newSpace.name,
          agentId: 'rhea',
          costUsd: '$0.00',
          tokens: '0',
          status: 'Completed',
          date: 'Just now',
          targetView: 'sessions',
        },
        ...prev,
      ]);
    },
    []
  );

  const handleAddRepoToSpace = useCallback(
    (
      spaceId: string,
      repo: { name: string; remoteUrl: string; defaultBranch: string }
    ) => {
      const targetSpace = spaces.find((s) => s.id === spaceId);
      setSpaces((prev) =>
        prev.map((sp) =>
          sp.id === spaceId
            ? {
                ...sp,
                active: true,
                repos: [
                  ...sp.repos,
                  {
                    id: `repo-${Date.now()}`,
                    name: repo.name,
                    remoteUrl: repo.remoteUrl,
                    defaultBranch: repo.defaultBranch,
                    activeWorktrees: [],
                    mergedBranches: [],
                  },
                ],
              }
            : sp
        )
      );
      setSources((prev) => [
        ...prev,
        {
          id: `src-${Date.now()}`,
          kind: 'repo',
          name: repo.name,
          location: `${repo.remoteUrl} · ${repo.defaultBranch}`,
          enabled: true,
          preview: `Repository attached to ${targetSpace?.name || 'workspace'}.`,
        },
      ]);
      setActivities((prev) => [
        {
          id: `act-${Date.now()}`,
          runCode: `RUN_00${420 + prev.length}`,
          title: `Connected repository ${repo.name}`,
          spaceName: `${targetSpace?.name || 'Space'} · ${repo.defaultBranch}`,
          agentId: 'rhea',
          costUsd: '$0.00',
          tokens: '0',
          status: 'Completed',
          date: 'Just now',
          targetView: 'sessions',
        },
        ...prev,
      ]);
    },
    [spaces]
  );

  const handleDispatchA2A = useCallback(
    (packet: Omit<A2APacket, 'id' | 'timestamp'>) => {
      pushA2A(packet);
      setActivities((prev) => [
        {
          id: `act-${Date.now()}`,
          runCode: `RUN_00${420 + prev.length}`,
          title: `A2A ${packet.type}: ${packet.summary}`,
          spaceName: packet.goalRef,
          agentId: packet.fromId === 'human' ? 'rhea' : packet.fromId,
          costUsd: '$0.18',
          tokens: '2.1k',
          status: packet.toId === 'human' ? 'Needs approval' : 'In Progress',
          date: 'Just now',
          targetView: 'agents',
        },
        ...prev,
      ]);
    },
    [pushA2A]
  );

  const handleSaveAgent = useCallback((agent: AgentProfile, isNew: boolean) => {
    setAgents((prev) =>
      isNew ? [...prev, agent] : prev.map((a) => (a.id === agent.id ? agent : a))
    );
  }, []);

  const handleMessageAgent = useCallback(
    (agentName: string) => {
      openTab('healthz');
      setDraft(`@${agentName} `);
    },
    [openTab]
  );

  const jumpToApproval = useCallback(() => {
    openTab('healthz');
    setInspectorTab('goal');
    setTimeout(() => {
      document
        .getElementById('pending-approval')
        ?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }, 50);
  }, [openTab]);

  const agentById = (id: string) => agents.find((a) => a.id === id) || agents[0];

  const activeSession = sessions.find((s) => s.id === activeTab);
  const parseAgentFile = (tabId: string) => {
    const [kind, agentId, name] = tabId.split(':');
    const agent = kind === 'agentfile' ? agents.find((entry) => entry.id === agentId) : undefined;
    return agent ? { agent, name: name as AgentDocumentName } : null;
  };
  const chatAgent = parseAgentFile(activeTab)?.agent ?? (activeSession?.spaceId === 'direct'
    ? agents.find((agent) => agent.id === activeSession.leadAgentId)
    : undefined);
  const agentTab = agentPanel && agentPanel.id === chatAgent?.id ? agentPanel.tab : 'home';
  const setAgentTab = (tab: PanelTab) => { if (chatAgent) setAgentPanel({ id: chatAgent.id, tab }); };
  const activeFilePath = activeTab.startsWith('file:') ? activeTab.slice(5) : null;
  const activeFile = activeFilePath
    ? files.find((f) => f.path === activeFilePath) || files[0]
    : null;

  const parseDeliverable = (tabId: string) => {
    if (!tabId.startsWith('deliv:')) return null;
    const [, spaceId, goalId] = tabId.split(':');
    const goal = goalChats.chats[spaceId]?.goals[goalId];
    return goal ? { spaceId, goal } : null;
  };

  const tabLabel = (tabId: string) => {
    const deliv = parseDeliverable(tabId);
    if (deliv) {
      const label = DELIVERABLE_LABEL[deliv.goal.type];
      return `${label.charAt(0).toUpperCase()}${label.slice(1)} · ${deliv.goal.title}`;
    }
    if (tabId.startsWith('file:')) return tabId.replace('file:', '').split('/').pop() || tabId;
    const agentFile = parseAgentFile(tabId);
    if (agentFile) return `${agentFile.agent.name} · ${AGENT_DOCUMENTS[agentFile.name].label}`;
    if (tabId === 'new') return 'New session';
    if (tabId === 'terminal') return 'Terminal';
    const ses = sessions.find((s) => s.id === tabId);
    const ag = ses ? agentById(ses.leadAgentId) : null;
    return ses?.spaceId === 'direct' && ag ? `${ag.name} · ${ses.title}` : ses?.title || tabId;
  };

  const toggleTerminal = () => {
    if (view === 'sessions' && activeTab === 'terminal') closeTab('terminal');
    else {
      setTerminalFor(activeSession?.id ?? terminalFor);
      openTab('terminal');
    }
  };
  toggleTerminalRef.current = toggleTerminal;

  const showSplit = Boolean(splitTab && splitTab !== activeTab && openTabs.includes(splitTab));

  const openBeside = (id: string) => {
    setOpenTabs((prev) => (prev.includes(id) ? prev : [...prev, id]));
    setSplitTab(id);
  };

  // The goal accepted in the opening chat keeps running in the studio: its space and its worker session.
  const carryOpeningChat = (r: NonNullable<OpeningResult['goal']>) => {
    const spaceId = `${r.space}-${Date.now().toString(36)}`;
    const repoName = r.repo ? r.repo.split('/').pop() || r.space : '';
    const repo = repoName
      ? { id: `repo-${spaceId}`, name: repoName, remoteUrl: `git@github.com:you/${repoName}.git`, defaultBranch: 'main', activeWorktrees: [] as string[], mergedBranches: [] as string[] }
      : undefined;
    const newSpace: WorkspaceSpace = {
      id: spaceId,
      name: r.space,
      icon: r.space.charAt(0).toUpperCase(),
      color: '#0f766e',
      description: `Created from the opening chat for "${r.title}".`,
      repos: repo ? [repo] : [],
      docCount: 0,
      linkCount: 0,
      budgetLimitUsd: 100,
      spentUsd: 0,
      active: true,
    };
    handleAddSpace(newSpace, repo ? { name: repo.name, remoteUrl: repo.remoteUrl, defaultBranch: 'main' } : undefined);
    setView('sessions');
    setInspectorOpen(true);
    openWorkerRef.current = true;
    window.setTimeout(() => goalChats.send(spaceId, r.title, { start: true }), 50);
  };

  const startTour = () => {
    setView('sessions');
    setInspectorTab('now');
    setInspectorOpen(true);
    setTour(true);
  };

  const addMemory = (title: string, body: string, scope: string) =>
    setMemories((prev) => [
      {
        id: `mem-${Date.now()}`,
        title,
        authorId: 'rhea',
        scope,
        when: 'just now',
        path: `memory/payments-platform/${title
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, '-')
          .slice(0, 28)}.md`,
        body,
        uses: 0,
        isNew: true,
      },
      ...prev,
    ]);

  const goalChats = useGoalChats({
    spaces,
    agents,
    addSession: (session) => setSessions((prev) => [session, ...prev]),
    updateSession: (id, fn) => setSessions((prev) => prev.map((s) => (s.id === id ? fn(s) : s))),
    // Show the new worker next to the chat the goal was started from.
    onWorkerStarted: (id) => {
      if (!openWorkerRef.current) return;
      openWorkerRef.current = false;
      openTab(id);
    },
    onSaveMemory: addMemory,
  });

  // One view of every goal, shared by the sidebar, tabs, inspector, footbar and board.
  const overview = buildOverview(spaces, goalChats.chats, healthzState);
  const needs = overview.filter((i) => i.status === 'needs');
  const needsCount = needs.length;
  const needsSessionIds = new Set(needs.flatMap((n) => (n.sessionId ? [n.sessionId] : [])));
  needsSessionIdsRef.current = needsSessionIds;
  const needsTabIds = new Set(needs.flatMap((n) => [n.tab, ...(n.sessionId ? [n.sessionId] : [])]));

  const openOverviewItem = (item: OverviewItem, withDeliverable: boolean) => {
    if (item.tab === 'healthz') {
      if (item.needs?.kind === 'approval') jumpToApproval();
      else openTab('healthz');
      return;
    }
    openTab(item.tab);
    if (withDeliverable && item.goalId && item.status !== 'planned') {
      openBeside(deliverableTabId(item.spaceId, item.goalId));
    }
    const entryId = item.needs?.entryId;
    if (entryId) {
      window.setTimeout(
        () => document.getElementById(`goal-q-${entryId}`)?.scrollIntoView({ behavior: 'smooth', block: 'center' }),
        150
      );
    }
  };

  const answerNeed = (item: OverviewItem, optionId: string) => {
    if (!item.needs) return;
    if (item.needs.kind === 'approval') {
      if (optionId === 'allow') approveCommand(false);
      else denyCommand();
      return;
    }
    if (item.needs.entryId) goalChats.answer(item.spaceId, item.needs.entryId, optionId);
  };

  useEffect(() => {
    document.title = `${needsCount > 0 ? `(${needsCount}) ` : ''}Legos — Workspace Agents Studio`;
  }, [needsCount]);

  const openToSide = (tabId: string) => {
    if (tabId === activeTab) {
      const other = [...tabHistory].reverse().find((t) => t !== tabId && openTabs.includes(t))
        || openTabs.find((t) => t !== tabId);
      if (!other) return;
      openTab(other);
    }
    setSplitTab(tabId);
  };

  const renderTabContent = (
    tabId: string,
    paneDraft: string,
    setPaneDraft: (value: string) => void
  ) => {
    const session = sessions.find((s) => s.id === tabId);
    const filePath = tabId.startsWith('file:') ? tabId.slice(5) : null;
    const file = filePath ? files.find((f) => f.path === filePath) || files[0] : null;
    const sessionView = sessionViews[tabId] ?? 'chat';
    const viewToggle = session ? (
      <ChatTerminalToggle
        value={sessionView}
        onChange={(v) => setSessionViews((prev) => ({ ...prev, [tabId]: v }))}
      />
    ) : null;
    const agentFile = parseAgentFile(tabId);
    if (agentFile) {
      const { agent, name } = agentFile;
      return (
        <div className="min-h-0 flex-1 overflow-y-auto bg-[var(--surface)]">
          <div key={tabId} className="animate-msg-rise mx-auto max-w-[760px] px-5 py-6">
            <h2 className="mb-1 text-title font-semibold">{AGENT_DOCUMENTS[name].label}</h2>
            <AgentDocument name={name} content={filesFor(agent)[name]} onSave={(next) => saveAgentFile(agent, name, next)}
              defaults={name === 'SOUL.md' ? `# ${agent.role}\n\n${agent.soul}\n` : AGENT_FILES[name]} />
          </div>
        </div>
      );
    }
    const deliverable = parseDeliverable(tabId);
    const deliverableSpace = deliverable ? spaces.find((sp) => sp.id === deliverable.spaceId) : undefined;
    if (deliverable && deliverableSpace) {
      const { spaceId, goal } = deliverable;
      const question = goalChats.chats[spaceId]?.entries.find(
        (e): e is Extract<GoalEntry, { kind: 'question' }> => e.kind === 'question' && e.goalId === goal.id && !e.answeredId
      );
      return (
        <DeliverableTab
          space={deliverableSpace}
          goal={goal}
          agents={agents}
          question={question}
          onAnswer={(entryId, optionId) => goalChats.answer(spaceId, entryId, optionId)}
          onToggleAction={(key) => goalChats.toggleAction(spaceId, goal.id, key)}
          onOpenSession={() => goal.sessionId && openTab(goal.sessionId)}
        />
      );
    }
    if (session && sessionView === 'terminal') {
      return (
        <SessionTerminal
          session={session}
          healthzLog={healthzLog}
          agentName={agentById(session.leadAgentId).name}
          toggle={viewToggle}
        />
      );
    }
    if (tabId === 'terminal') {
      return <TerminalWorkspace sessions={sessions} activeSession={sessions.find((x) => x.id === terminalFor)} />;
    }
    return (
                tabId === 'new' ? (
                <NewSessionView
                  spaces={spaces}
                  agents={agents}
                  initialTarget={newSessionTarget}
                  onOpenAddSpace={() => setAddSpaceModal({ open: true })}
                  onCreateSession={handleCreateSession}
                />
              ) : file ? (
                <CodeViewer
                  file={file}
                  branch="job/kai-healthz"
                  agents={agents}
                  onAskKaiFix={() => fixReviewNote()}
                  onJumpToChat={() => openTab('healthz')}
                />
              ) : session ? (
                <ChatThread
                  session={session}
                  headerExtra={viewToggle}
                  prefs={chatPrefs}
                  onChangePrefs={setChatPrefs}
                  agents={agents}
                  sources={sources}
                  policy={policy}
                  onChangePolicy={setPolicy}
                  onToggleSource={(id) =>
                    setSources((prev) =>
                      prev.map((s) =>
                        s.id === id ? { ...s, enabled: !s.enabled } : s
                      )
                    )
                  }
                  onOpenFile={openFile}
                  draft={paneDraft}
                  onDraftChange={setPaneDraft}
                  healthzState={healthzState}
                  healthzLog={healthzLog}
                  typing={typing}
                  onStop={() => { clearScheduled(); setTyping(null); }}
                  onSendHealthz={sendHealthzMessage}
                  onFork={(messages) => {
                    const id = `fork-${Date.now()}`;
                    setSessions((prev) => [{ ...session, id, kind: 'custom', title: `${session.title} (fork)`, createdAt: 'just now', messages }, ...prev]);
                    openTab(id);
                  }}
                  onStartProposal={() => {
                    pushLog({ kind: 'user', text: 'Start goal' });
                    startProposal();
                  }}
                  onEditProposal={() =>
                    pushLog(
                      {
                        kind: 'user',
                        text: 'Add edge-case coverage for database timeouts too.',
                      },
                      {
                        kind: 'ack',
                        text: 'Updated the plan: Kai will include a DB timeout test case returning 503.',
                      }
                    )
                  }
                  onApproveCommand={approveCommand}
                  onDenyCommand={denyCommand}
                  onFixReviewNote={fixReviewNote}
                  onSkipReviewNote={skipReviewNote}
                  onMerge={mergeGoal}
                  onToggleDiff={() =>
                    setHealthzState((prev) => ({
                      ...prev,
                      diffOpen: !prev.diffOpen,
                    }))
                  }
                  onAskCost={askCost}
                  onAskNewAgent={() => askNewAgent()}
                  onCreateAgentInline={createAgentInline}
                  onResetHealthz={resetHealthz}
                  onSendCustomMessage={handleSendCustomMessage}
                  onAcceptSlowGoal={handleAcceptSlowGoal}
                  spaceName={spaces.find((s) => s.id === session.spaceId)?.name ?? ''}
                  onHandoff={(messageId, index, accept) => handleHandoff(session, messageId, index, accept)}
                  onOpenSession={openTab}
                  onChangeLead={(agentId) => {
                    if (session.spaceId === 'direct') handleOpenDirectAgent(agentId);
                    else setSessions((prev) => prev.map((x) => (x.id === session.id ? { ...x, leadAgentId: agentId } : x)));
                  }}
                />
              ) : null
    );
  };

  const isStudioPage = view === 'home' || view === 'board';
  const workspaceLibrary = activityOpen ? (
    <aside aria-label="Activity" style={{ width: layout.sidebar }} className="flex h-full shrink-0 flex-col overflow-y-auto bg-[var(--surface-subtle)] p-3">
      <button type="button" className="flex h-control-sm shrink-0 items-center gap-2 rounded-ds-sm px-2 text-body-sm hover:bg-[var(--surface-hover)]" onClick={() => setActivityOpen(false)}>
        <ArrowLeft size={14} aria-hidden />Workspace
      </button>
      <OverviewList items={overview} agents={agents} onOpen={(item) => {
        setActivityOpen(false);
        setView('sessions');
        openOverviewItem(item, true);
      }} />
    </aside>
  ) : (
    <WorkspaceSidebar
      page={isStudioPage ? view : undefined}
      onDashboard={() => setView('home')}
      onBoard={() => setView('board')}
      width={layout.sidebar}
      spaces={spaces}
      sessions={sessions}
      agents={agents}
      activeTab={activeTab}
      healthzState={healthzState}
      typingAgentId={typing?.agentId || null}
      onOpenSession={openTab}
      onOpenDirectAgent={handleOpenDirectAgent}
      onNewSession={openNewSession}
      onOpenAddSpace={(defaultSpaceId) =>
        setAddSpaceModal({ open: true, defaultSpaceId })
      }
      onOpenSpaceSettings={setSettingsSpaceId}
      needs={needs}
      onOpenSearch={() => setPaletteOpen(true)}
      needsSessionIds={needsSessionIds}
    />
  );
  const sidebarResize = (
    <ResizeHandle
      orientation="vertical"
      label="Resize sidebar"
      value={layout.sidebar}
      min={PANE_LIMITS.sidebar[0]}
      max={PANE_LIMITS.sidebar[1]}
      defaultValue={DEFAULT_LAYOUT.sidebar}
      onChange={setPane('sidebar')}
    />
  );

  return (
    <div className="h-screen w-screen text-[var(--ink)]">
      <div className="flex h-full w-full flex-col overflow-hidden bg-[var(--surface)]">
      <div className="prototype-shell relative flex min-h-0 min-w-0 flex-1 overflow-hidden">
      {/* 1. Icon rail: one panel together with the sidebar */}
      <NavRail
        view={view}
        onChangeView={(v) => { setActivityOpen(false); navigateView(v); if (v === 'sessions') setSidebarOpen(true); }}
        activityOpen={activityOpen && sidebarOpen && (isStudioPage || view === 'sessions')}
        onActivity={() => {
          if (!isStudioPage) setView('sessions');
          setSidebarOpen(true);
          setActivityOpen(true);
        }}
        needsCount={needsCount}
        accountOpen={accountOpen}
        onToggleAccount={() => setAccountOpen((v) => !v)}
      />

      {/* Account Popover */}
      {accountOpen ? (
        <div
          className="fixed bottom-12 left-[var(--prototype-rail-width)] z-40 w-64 rounded-ds-lg border border-[var(--border-strong)] bg-[var(--surface)] p-4 shadow-[var(--shadow-pop)]"
          role="dialog"
          aria-label="Account profile"
        >
          <div className="flex items-center justify-between">
            <div>
              <div className="font-display text-body font-semibold text-[var(--ink)]">
                Saiful Panca
              </div>
              <div className="text-label text-[var(--ink-muted)]">
                Board & Workspace Owner
              </div>
            </div>
            <button
              type="button"
              onClick={() => setAccountOpen(false)}
              aria-label="Close account menu"
              className="rounded-ds-sm p-1 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="mt-3 space-y-2 border-t border-[var(--border-subtle)] pt-3 text-label text-[var(--ink-secondary)]">
            <div className="flex justify-between">
              <span className="text-[var(--ink-muted)]">Hard-stop cap</span>
              <span className="font-mono tabular-nums">
                ${settings.monthlySpendLimitUsd}/mo
              </span>
            </div>
          </div>
          <div className="mt-3 border-t border-[var(--border-subtle)] pt-2">
            <button
              type="button"
              onClick={() => {
                setAccountOpen(false);
                navigateView('settings', 'general');
              }}
              className="flex w-full items-center gap-2 rounded-ds-md px-2 py-2 text-label font-medium text-[var(--ink)] hover:bg-[var(--surface-hover)]"
            >
              <Settings className="h-3.5 w-3.5 text-[var(--ink-muted)]" /> Settings, MCP & skills
            </button>
            <button
              type="button"
              onClick={() => setDark((d) => !d)}
              className="flex w-full items-center gap-2 rounded-ds-md px-2 py-2 text-label font-medium text-[var(--ink)] hover:bg-[var(--surface-hover)]"
            >
              {dark ? <Sun className="h-3.5 w-3.5 text-[var(--ink-muted)]" /> : <Moon className="h-3.5 w-3.5 text-[var(--ink-muted)]" />}
              {dark ? 'Light theme' : 'Dark theme'}
            </button>
          <button
            type="button"
            onClick={() => {
              setAccountOpen(false);
              setOnboardingV3(true);
            }}
            className="flex w-full items-center gap-2 rounded-ds-md px-2 py-2 text-label font-medium text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
          >
            <RotateCcw className="h-3.5 w-3.5" /> Replay onboarding
          </button>
          <button
            type="button"
            onClick={() => {
              setAccountOpen(false);
              startTour();
            }}
            className="flex w-full items-center gap-2 rounded-ds-md px-2 py-2 text-label font-medium text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
          >
            <RotateCcw className="h-3.5 w-3.5" /> Replay tour
          </button>
          </div>
        </div>
      ) : null}

      {/* 2. Primary View Router */}
      {isStudioPage && sidebarOpen && <>
        <div className="flex min-h-0 shrink-0 flex-col border-r border-[var(--border-subtle)] bg-[var(--surface-subtle)]">
          <header className="flex h-[calc(var(--control-md)+var(--space-4))] shrink-0 items-center gap-2 px-4">
            <span className="text-body font-semibold tracking-tight">{activityOpen ? 'Activity' : 'Legos Studio'}</span>
            <button type="button" aria-label="Toggle sidebar" aria-expanded={sidebarOpen} onClick={() => setSidebarOpen(false)}
              className="grid h-control-sm w-control-sm place-items-center rounded-ds-sm hover:bg-[var(--surface-hover)]"><PanelLeft size={14} aria-hidden /></button>
          </header>
          <div className="min-h-0 flex-1">{workspaceLibrary}</div>
        </div>
        {sidebarResize}
      </>}
      {isStudioPage && <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <header className="flex h-[calc(var(--control-md)+var(--space-4))] shrink-0 items-center gap-2 border-b border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-4">
          {!sidebarOpen && <button type="button" aria-label="Toggle sidebar" aria-expanded={false} onClick={() => setSidebarOpen(true)}
            className="grid h-control-sm w-control-sm place-items-center rounded-ds-sm hover:bg-[var(--surface-hover)]"><PanelLeft size={14} aria-hidden /></button>}
          <button type="button" onClick={() => setView('sessions')}
            className="flex h-control-sm items-center gap-2 rounded-ds-sm px-2 text-body-sm font-medium hover:bg-[var(--surface-hover)]"><ArrowLeft size={14} aria-hidden />Back to chat</button>
        </header>
        {view === 'home' ? <HomeDashboard
          spaces={spaces}
          sessions={sessions}
          agents={agents}
          a2aPackets={a2aPackets}
          mcpServers={mcpServers}
          skills={pluginSkills}
          activities={activities}
          healthzState={healthzState}
          settings={settings}
          onNewSession={(target) => openNewSession(target)}
          onOpenAddSpace={(defaultSpaceId) =>
            setAddSpaceModal({ open: true, defaultSpaceId })
          }
          onOpenSession={openTab}
          onNavigateView={navigateView}
          onJumpToApproval={jumpToApproval}
          onToggleMcp={(id) =>
            setMcpServers((prev) =>
              prev.map((m) =>
                m.id === id
                  ? {
                      ...m,
                      enabled: !m.enabled,
                      status: !m.enabled ? 'connected' : 'paused',
                    }
                  : m
              )
            )
          }
          onToggleSkill={(id) =>
            setPluginSkills((prev) =>
              prev.map((s) => (s.id === id ? { ...s, enabled: !s.enabled } : s))
            )
          }
          onUpdateSpendLimit={(limitUsd) =>
            setSettings((prev) => ({
              ...prev,
              monthlySpendLimitUsd: limitUsd,
            }))
          }
        /> : <BoardView
          items={overview}
          spaces={spaces}
          agents={agents}
          onOpen={(item) => openOverviewItem(item, true)}
          onAnswer={answerNeed}
        />}
      </div>}

      {view === 'sessions' ? (
        <div className="flex min-w-0 flex-1 overflow-hidden">
          <div className="flex min-w-0 flex-1 flex-col overflow-hidden bg-[var(--surface)]">
            {/* Unified Full-Width Top Workbench Header: [Legos | Left Toggle | Prev/Next] | [Tabs +] | [Tight Inspector Icons | Right Toggle] */}
            <header
              aria-label="Workbench bar"
              className="relative flex h-11 shrink-0 items-center bg-[var(--surface-subtle)]"
            >
              {/* Left Header Cluster: Legos | Show/Hide Left Bar | Prev/Next */}
              <div
                style={sidebarOpen ? { width: layout.sidebar } : undefined}
                className="flex h-full shrink-0 items-center justify-between gap-2 px-3"
              >
                <div className="flex items-center gap-2">
                  <span className="font-display text-body font-semibold tracking-tight text-[var(--ink)]">
                    {activityOpen ? 'Activity' : 'Legos Studio'}
                  </span>
                  <button
                    type="button"
                    onClick={() => setSidebarOpen((v) => !v)}
                    aria-pressed={sidebarOpen}
                    title={
                      sidebarOpen
                        ? 'Hide left sidebar (⌘B)'
                        : 'Show left sidebar (⌘B)'
                    }
                    aria-label={
                      sidebarOpen ? 'Hide left sidebar' : 'Show left sidebar'
                    }
                    className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-ds-sm transition-colors ${
                      sidebarOpen
                        ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                        : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                    }`}
                  >
                    <PanelLeft className="h-3.5 w-3.5" />
                  </button>
                </div>

                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={goBackTab}
                    disabled={!canGoBack}
                    title="Previous tab"
                    aria-label="Previous tab"
                    className="flex h-6 w-6 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] disabled:opacity-30 disabled:hover:bg-transparent"
                  >
                    <ArrowLeft className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={goForwardTab}
                    disabled={!canGoForward}
                    title="Next tab"
                    aria-label="Next tab"
                    className="flex h-6 w-6 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] disabled:opacity-30 disabled:hover:bg-transparent"
                  >
                    <ArrowRight className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>

              {/* Center Tabs Strip + Quick New-Tab Agent Picker */}
              <div
                role="tablist"
                aria-label="Open tabs"
                className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto px-2"
              >
                {visibleTabs.map((tabId) => {
                  const isFile = tabId.startsWith('file:') || tabId.startsWith('agentfile:');
                  const isNew = tabId === 'new';
                  const isTerm = tabId === 'terminal';
                  const deliv = parseDeliverable(tabId);
                  const ses =
                    !isFile && !isNew && !isTerm && !deliv
                      ? sessions.find((s) => s.id === tabId)
                      : null;
                  const active = activeTab === tabId;
                  const label = tabLabel(tabId);
                  const inSplit = showSplit && splitTab === tabId;

                  return (
                    <div
                      key={tabId}
                      className={`group flex h-8 max-w-52 shrink-0 items-center gap-2 rounded-ds-md border px-3 text-label transition-colors ${
                        active
                          ? 'border-[var(--border-strong)] bg-[var(--surface)] font-medium text-[var(--ink)]'
                          : 'border-transparent text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                      }`}
                    >
                      <button
                        type="button"
                        role="tab"
                        aria-selected={active}
                        onClick={() => {
                          openTab(tabId);
                          setNewTabMenuOpen(false);
                        }}
                        className="flex min-w-0 items-center gap-2"
                      >
                        {isTerm ? (
                          <SquareTerminal className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
                        ) : isFile ? (
                          <FileCode2 className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
                        ) : deliv ? (
                          <span className="shrink-0 text-[var(--accent)]">
                            <GoalTypeIcon type={deliv.goal.type} />
                          </span>
                        ) : ses ? (
                          <MessagesSquare className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" aria-hidden />
                        ) : (
                          <Plus className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
                        )}
                        <span className="truncate">{label}</span>
                        {needsTabIds.has(tabId) ? (
                          <span aria-label="Needs you" className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--warn)]" />
                        ) : null}
                        {tabId === 'healthz' && typing ? (
                          <Loader2 className="h-3 w-3 shrink-0 animate-spin text-[var(--accent)]" />
                        ) : null}
                      </button>
                      {visibleTabs.length > 1 ? (
                        <button
                          type="button"
                          onClick={() => (inSplit ? setSplitTab(null) : openToSide(tabId))}
                          aria-label={inSplit ? `Close ${label} side pane` : `Open ${label} to the side`}
                          aria-pressed={inSplit}
                          title={inSplit ? 'Showing in side pane · click to close' : 'Open to the side'}
                          className={`rounded-ds-xs p-1 hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] ${
                            inSplit
                              ? 'text-[var(--accent)] opacity-100'
                              : 'text-[var(--ink-muted)] opacity-0 group-hover:opacity-60 focus-visible:opacity-100'
                          }`}
                        >
                          <Columns2 className="h-3 w-3" />
                        </button>
                      ) : null}
                      <button
                        type="button"
                        onClick={() => closeTab(tabId)}
                        aria-label={`Close ${label}`}
                        className="ml-1 rounded-ds-xs p-1 text-[var(--ink-muted)] opacity-60 hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] hover:opacity-100"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </div>
                  );
                })}

                <button
                  type="button"
                  onClick={() => {
                    setNewTabFilter('');
                    setNewTabMenuOpen((v) => !v);
                  }}
                  aria-expanded={newTabMenuOpen}
                  title="New tab"
                  aria-label="New tab"
                  className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-ds-md border transition-colors ${
                    newTabMenuOpen
                      ? 'border-[var(--accent)]/40 bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'border-transparent text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                  }`}
                >
                  <Plus className="h-4 w-4" />
                </button>
              </div>

              {/* Right Header Cluster: Inspector Icons left-aligned when open (hidden when collapsed) | Show/Hide Bar at far right edge */}
              <div
                style={inspectorOpen ? { width: layout.inspector } : undefined}
                className={`flex h-full shrink-0 items-center px-2 ${
                  inspectorOpen
                    ? 'justify-between border-l border-[var(--border-subtle)]'
                    : 'justify-end'
                }`}
              >
                {inspectorOpen ? (
                  <div
                    role="tablist"
                    aria-label="Inspector sections"
                    className="flex items-center gap-1"
                  >
                    {(
                      chatAgent ? AGENT_TABS : [
                        { id: 'explorer' as const, label: 'Explorer', icon: FolderTree },
                        { id: 'memory' as const, label: 'Space memory', icon: Brain },
                        { id: 'history' as const, label: 'Session history', icon: History },
                      ] as const
                    ).map((item) => {
                      const Icon = item.icon;
                      const isSelected = (chatAgent ? agentTab : inspectorTab) === item.id;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          role="tab"
                          aria-selected={isSelected}
                          aria-label={item.label}
                          title={item.label}
                          onClick={() => {
                            if (item.id === 'explorer' || item.id === 'memory' || item.id === 'history') setInspectorTab(item.id);
                            else setAgentTab(item.id);
                          }}
                          className={`relative flex h-7 w-7 items-center justify-center rounded-ds-sm transition-colors ${
                            isSelected
                              ? 'bg-[var(--surface)] text-[var(--accent)] shadow-[var(--shadow-frame)] ring-1 ring-[var(--border-subtle)]'
                              : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                          }`}
                        >
                          <Icon className="h-3.5 w-3.5" strokeWidth={1.9} />
                        </button>
                      );
                    })}
                  </div>
                ) : null}

                <button
                  type="button"
                  onClick={() => setInspectorOpen((v) => !v)}
                  aria-pressed={inspectorOpen}
                  title={
                    inspectorOpen
                      ? 'Hide right inspector (⌘I)'
                      : 'Show right inspector (⌘I)'
                  }
                  aria-label={
                    inspectorOpen ? 'Hide right inspector' : 'Show right inspector'
                  }
                  className={`ml-auto relative flex h-7 w-7 shrink-0 items-center justify-center rounded-ds-sm transition-colors ${
                    inspectorOpen
                      ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                      : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                  }`}
                >
                  <PanelRight className="h-3.5 w-3.5" />
                  {!inspectorOpen && needsCount > 0 ? (
                    <span
                      aria-label="Approval pending"
                      className="absolute right-1 top-1 h-1.5 w-1.5 rounded-full bg-[var(--warn)]"
                    />
                  ) : null}
                </button>
              </div>

              {/* Orca-Style Floating Quick New-Tab Agent Picker Popover */}
              {newTabMenuOpen ? (
                <>
                  <div
                    className="fixed inset-0 z-30"
                    onClick={() => setNewTabMenuOpen(false)}
                    aria-hidden="true"
                  />
                  <div
                    role="menu"
                    aria-label="Open a tab"
                    className="absolute right-40 top-11 z-40 w-76 overflow-hidden rounded-ds-lg border border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
                  >
                    <div className="flex items-center gap-2 border-b border-[var(--border-subtle)] px-3 py-2">
                      <Search className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      <input
                        type="text"
                        autoFocus
                        value={newTabFilter}
                        onChange={(e) => setNewTabFilter(e.target.value)}
                        placeholder="Start chat with agent…"
                        className="w-full bg-transparent text-label text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:outline-none"
                      />
                    </div>

                    <button type="button" className="flex w-full items-center gap-2 px-3 py-2 text-body-sm hover:bg-[var(--surface-hover)]"
                      onClick={() => { setNewTabMenuOpen(false); openNewSession(); }}>
                      <Plus size={15} />New session
                    </button>
                    <button type="button" className="flex w-full items-center gap-2 px-3 py-2 text-body-sm hover:bg-[var(--surface-hover)]"
                      onClick={() => { setNewTabMenuOpen(false); toggleTerminal(); }}>
                      <SquareTerminal size={15} />Terminal session
                    </button>
                    <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-3 py-2">
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => {
                            setNewTabMenuOpen(false);
                            openNewSession(
                              activeSession?.repoName
                                ? {
                                    spaceId: activeSession.spaceId,
                                    repoName: activeSession.repoName,
                                    branch: activeSession.branch,
                                    attachExisting: true,
                                  }
                                : undefined
                            );
                          }}
                          title="Full repo / worktree session setup"
                          aria-label="Full repo and worktree session setup"
                          className="flex h-7 w-7 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                        >
                          <SlidersHorizontal className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setNewTabMenuOpen(false);
                            setAddSpaceModal({ open: true });
                          }}
                          title="Add space or repository"
                          aria-label="Add space or repository"
                          className="flex h-7 w-7 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                        >
                          <FolderPlus className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setNewTabMenuOpen(false);
                            openFile('handlers/health.go');
                          }}
                          title="Open handlers/health.go"
                          aria-label="Open handlers/health.go"
                          className="flex h-7 w-7 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                        >
                          <FileCode2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                      <button
                        type="button"
                        onClick={() => {
                          setNewTabMenuOpen(false);
                          navigateView('settings');
                        }}
                        title="Workspace settings"
                        aria-label="Workspace settings"
                        className="flex h-7 w-7 items-center justify-center rounded-ds-sm text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                      >
                        <Settings className="h-3.5 w-3.5" />
                      </button>
                    </div>

                    {/* Direct One-Click Agent Spawn List */}
                    <div className="max-h-64 overflow-y-auto p-2">
                      <div className="px-2 py-1 text-label font-medium text-[var(--ink-muted)]">
                        {activeSession?.repoName
                          ? `New chat on ${activeSession.repoName} · ${activeSession.branch || 'main'}`
                          : 'Direct agent chat'}
                      </div>
                      {agents
                        .filter((ag) => {
                          const q = newTabFilter.trim().toLowerCase();
                          if (!q) return true;
                          return (
                            ag.name.toLowerCase().includes(q) ||
                            ag.role.toLowerCase().includes(q) ||
                            ENGINES[ag.engine].name.toLowerCase().includes(q)
                          );
                        })
                        .map((ag) => {
                          const eng = ENGINES[ag.engine];
                          const inRepo = Boolean(activeSession?.repoName);
                          return (
                            <button
                              key={ag.id}
                              type="button"
                              onClick={() => {
                                setNewTabMenuOpen(false);
                                if (inRepo && activeSession?.repoName) {
                                  const br = activeSession.branch || 'main';
                                  handleCreateSession({
                                    title: `${ag.name} · ${br}`,
                                    spaceId: activeSession.spaceId,
                                    repoName: activeSession.repoName,
                                    branch: br,
                                    leadAgentId: ag.id,
                                    initialPrompt: `Inspect ${activeSession.repoName} (${br}) and tell me what needs attention next.`,
                                  });
                                } else {
                                  handleOpenDirectAgent(ag.id, true);
                                }
                              }}
                              className="flex w-full items-center gap-3 rounded-ds-md px-3 py-2 text-left transition-colors hover:bg-[var(--surface-hover)]"
                            >
                              <AgentIcon agent={ag} size="sm" showTooltip={false} />
                              <div className="min-w-0 flex-1">
                                <div className="truncate text-label font-medium text-[var(--ink)]">
                                  {ag.name}
                                </div>
                                <div className="truncate text-label text-[var(--ink-muted)]">
                                  {ag.role}
                                </div>
                              </div>
                              <span className="font-mono text-mono-sm text-[var(--ink-muted)]">
                                {eng.name}
                              </span>
                              <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[var(--ink-muted)]" />
                            </button>
                          );
                        })}
                    </div>

                    <div className="border-t border-[var(--border-subtle)] p-2">
                      <button
                        type="button"
                        onClick={() => {
                          setNewTabMenuOpen(false);
                          navigateView('agents');
                        }}
                        className="flex w-full items-center gap-2 rounded-ds-md px-3 py-2 text-label text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                      >
                        <Settings className="h-3.5 w-3.5" />
                        Agent settings & org…
                      </button>
                    </div>
                  </div>
                </>
              ) : null}
            </header>

            {/* 3-Column Workbench Body */}
            <div className="flex min-h-0 flex-1 overflow-hidden">
              {sidebarOpen && <>{workspaceLibrary}{sidebarResize}</>}

              {/* Center Workbench Pane (+ optional side pane) over the terminal dock */}
              <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
              <div ref={panesRef} className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
              <section
                aria-label="Active session or file"
                className="flex min-w-0 flex-1 flex-col overflow-hidden bg-[var(--surface)]"
              >
                {renderTabContent(activeTab, draft, setDraft)}
              </section>
              {showSplit && splitTab ? (
                <>
                  <ResizeHandle
                    orientation="vertical"
                    invert
                    label="Resize split"
                    value={layout.split}
                    min={PANE_LIMITS.split[0]}
                    max={PANE_LIMITS.split[1]}
                    defaultValue={DEFAULT_LAYOUT.split}
                    pxPerUnit={(panesRef.current?.clientWidth || 1000) / 100}
                    onChange={setPane('split')}
                  />
                  <section
                    aria-label="Side pane"
                    style={{ width: `${layout.split}%` }}
                    className="flex min-w-0 shrink-0 flex-col overflow-hidden border-l border-[var(--border-subtle)] bg-[var(--surface)]"
                  >
                    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 text-label">
                      <Columns2 className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      <button
                        type="button"
                        onClick={() => {
                          openTab(splitTab);
                          setSplitTab(null);
                        }}
                        title="Move to the main pane"
                        className="min-w-0 truncate font-medium text-[var(--ink)] hover:text-[var(--accent)]"
                      >
                        {tabLabel(splitTab)}
                      </button>
                      <button
                        type="button"
                        onClick={() => setSplitTab(null)}
                        aria-label="Close side pane"
                        title="Close side pane"
                        className="ml-auto rounded-ds-xs p-1 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                    {renderTabContent(splitTab, splitDraft, setSplitDraft)}
                  </section>
                </>
              ) : null}
              </div>
            </div>

            {/* Right Contextual Inspector */}
            {inspectorOpen ? (
              <ResizeHandle
                orientation="vertical"
                invert
                label="Resize inspector"
                value={layout.inspector}
                min={PANE_LIMITS.inspector[0]}
                max={PANE_LIMITS.inspector[1]}
                defaultValue={DEFAULT_LAYOUT.inspector}
                onChange={setPane('inspector')}
              />
            ) : null}
            {inspectorOpen && chatAgent ? (
              <AgentPage
                key={chatAgent.id}
                sessions={sessions}
                spaces={spaces}
                onChat={openTab}
                onOpenFile={(name) => openTab(`agentfile:${chatAgent.id}:${name}`)}
                agent={chatAgent}
                agents={agents}
                archived={false}
                mcpServers={mcpServers}
                inspector={{
                  width: layout.inspector,
                  tab: agentTab,
                  onTab: setAgentTab,
                  activeId: activeTab,
                }}
                files={filesFor(chatAgent)}
                onSaveFile={(name, value) => saveAgentFile(chatAgent, name, value)}
                onSave={(patch) => handleSaveAgent({ ...chatAgent, ...patch }, false)}
                onOpenSettings={(tab, target) => {
                  setSettingsCaller('sessions');
                  setFromStudio(false);
                  setOpenCatalog(false);
                  setSettingsAgent(target);
                  setSettingsTab(tab);
                  setView('settings');
                }}
              />
            ) : inspectorOpen ? (
              <RightInspector
                spaces={spaces}
                width={layout.inspector}
                tab={inspectorTab}
                overview={overview}
                onOpenOverview={(item) => openOverviewItem(item, true)}
                files={files}
                activeTabId={activeTab}
                onOpenFile={openFile}
                sources={sources}
                agents={agents}
                sessions={sessions}
                onOpenSession={openTab}
                healthzState={healthzState}
                memories={memories}
                autoMemory={settings.autoMemory}
                onAddMemory={addMemory}
                onUpdateMemory={(id, title, body) =>
                  setMemories((prev) =>
                    prev.map((m) => (m.id === id ? { ...m, title, body } : m))
                  )
                }
                onDeleteMemory={(id) =>
                  setMemories((prev) => prev.filter((m) => m.id !== id))
                }
              />
            ) : null}
            </div>
          </div>
        </div>
      ) : null}

      {view === 'agents' ? (
        <AgentsView
          sessions={sessions}
          spaces={spaces}
          onChat={openTab}
          filesFor={filesFor}
          saveAgentFile={saveAgentFile}
          agents={agents}
          a2aPackets={a2aPackets}
          healthzState={healthzState}
          typingAgentId={typing?.agentId || null}
          onMessageAgent={handleMessageAgent}
          onSaveAgent={handleSaveAgent}
          onDispatchA2A={handleDispatchA2A}
          mcpServers={mcpServers}
          onOpenSettings={(tab, target) => {
            if (!fromStudio) setSettingsCaller('agents');
            setOpenCatalog(false);
            setSettingsAgent(target);
            setSettingsTab(tab);
            setView('settings');
          }}
          initialAgentSettings={settingsAgent ? settingsTab === 'skills' ? 'skills' : 'tools' : undefined}
          onBackFromAgentSettings={fromStudio ? () => setView('settings') : undefined}
          onChangeMcpServer={(server) => setMcpServers((prev) => prev.map((m) => m.id === server.id ? server : m))}
          initialAgentId={settingsAgent?.agentId ?? new URLSearchParams(window.location.search).get('agent') ?? undefined}
        />
      ) : null}



      {view === 'metrics' ? <MetricsView agents={agents} /> : null}

      <div className={view === 'settings' ? 'flex min-h-0 min-w-0 flex-1' : 'hidden'}>
        <SettingsView
          onBack={() => setView(settingsCaller)}
          openCatalog={openCatalog}
          initialServerId={settingsAgent?.capabilityId}
          onViewAgent={(agentId, capabilityId) => {
            setFromStudio(true);
            setSettingsAgent({ agentId, capabilityId });
            setView('agents');
          }}
          onOrganization={() => navigateView('agents')}
          update={update}
          activeTab={settingsTab}
          onChangeTab={setSettingsTab}
          settings={settings}
          onChangeSettings={(next) => {
            setSettings(next);
            setPolicy(next.defaultPolicy);
          }}
          dark={dark}
          onToggleDark={() => setDark((d) => !d)}
          mcpServers={mcpServers}
          onAddMcp={(server) => setMcpServers((prev) => [server, ...prev])}
          onToggleMcp={(id) =>
            setMcpServers((prev) =>
              prev.map((m) =>
                m.id === id
                  ? {
                      ...m,
                      enabled: !m.enabled,
                      status: !m.enabled ? 'connected' : 'paused',
                    }
                  : m
              )
            )
          }
          onDeleteMcp={(id) =>
            setMcpServers((prev) => prev.filter((m) => m.id !== id))
          }
          onUpdateMcp={(server) =>
            setMcpServers((prev) => prev.map((m) => (m.id === server.id ? server : m)))
          }
          onUpdateMcpStatus={(id, status, latencyMs) =>
            setMcpServers((prev) =>
              prev.map((m) =>
                m.id === id ? { ...m, status, latencyMs, enabled: true } : m
              )
            )
          }
          skills={pluginSkills}
          agents={agents}
          onToggleSkill={(id) =>
            setPluginSkills((prev) =>
              prev.map((s) => (s.id === id ? { ...s, enabled: !s.enabled } : s))
            )
          }
          onToggleSkillAgent={(skillId, agentId) =>
            setPluginSkills((prev) =>
              prev.map((s) =>
                s.id === skillId
                  ? {
                      ...s,
                      assignedAgentIds: s.assignedAgentIds.includes(agentId)
                        ? s.assignedAgentIds.filter((a) => a !== agentId)
                        : [...s.assignedAgentIds, agentId],
                    }
                  : s
              )
            )
          }
          onAddSkill={(skill) => setPluginSkills((prev) => [skill, ...prev])}
        />
      </div>

      </div>

      <StatusBar
        needsCount={needsCount}
        onOpenNeeds={() => needs[0] && openOverviewItem(needs[0], false)}
        daemonHost={settings.daemonHost}
        onChangeDaemon={(h) => setSettings((p) => ({ ...p, daemonHost: h }))}
        terminalAvailable
        terminalOpen={view === 'sessions' && activeTab === 'terminal'}
        onToggleTerminal={toggleTerminal}
      />
      </div>

      <UpdateCard u={update} />


      {tour ? <Tour steps={TOUR_STEPS} onDone={() => setTour(false)} /> : null}

      {onboardingV3 ? (
        <OnboardingV3
          dark={dark}
          onToggleDark={() => setDark((d) => !d)}
          onFinish={(result) => {
            localStorage.setItem(ONBOARDED_KEY, 'true');
            setOnboardingV3(false);
            if (result?.goal) carryOpeningChat(result.goal);
            if (result?.tour) startTour();
          }}
        />
      ) : null}

      {/* Modals */}
      {settingsSpaceId && spaces.some((space) => space.id === settingsSpaceId) && <SpaceSettingsDialog
        space={spaces.find((space) => space.id === settingsSpaceId)!}
        dark={dark}
        onClose={() => setSettingsSpaceId(null)}
        onSave={(next) => setSpaces((previous) => previous.map((space) => (space.id === next.id ? next : space)))}
      />}
      {addSpaceModal.open && <AddSpaceModal
        defaultSpaceId={addSpaceModal.defaultSpaceId}
        dark={dark}
        spaces={spaces}
        agents={agents}
        onClose={() => setAddSpaceModal({ open: false })}
        onAddSpace={handleAddSpace}
        onAddRepoToSpace={handleAddRepoToSpace}
      />}

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        sessions={sessions}
        files={files}
        agents={agents}
        dark={dark}
        onOpenSession={openTab}
        onOpenFile={openFile}
        onNewSession={() => openNewSession()}
        onOpenAddSpace={() => setAddSpaceModal({ open: true })}
        onChangeView={navigateView}
        onToggleDark={() => setDark((d) => !d)}
      />
    </div>
  );
}
