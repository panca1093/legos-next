import { lazy, Suspense, useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';
import { ArrowLeft, PanelLeft, X } from 'lucide-react';
import { type AppUpdate } from './AppUpdate';
import { AddSpaceModal } from '../spaces/AddSpaceModal';
import { AgentApps } from '../agents/AgentApps';
import { AgentDocument, type AgentDocumentName } from '../agents/AgentFiles';
import { ConnectorCatalog } from '../connections/ConnectorCatalog';
import { AgentInspector, AgentSettingsPanel } from '../agents/AgentInspector';
import type { AgentTransition } from '../agents/AgentSettings';
import { AgentsView } from '../agents/AgentsView';
import { MemoryPanel, type MemorySource, type MemoryScope } from '../agents/MemoryPanel';
import { NewSessionView } from '../chat/NewSessionView';
import { ChatThread, PermissionCard } from '../chat/ChatThread';
import { AccessPicker } from '../chat/AccessPicker';
import { ChatAgentPicker, ChatEffortPicker } from '../chat/ChatAgentPicker';
import { ChatContextControl } from '../chat/ChatContextControl';
import { BudgetEditor, type BudgetTarget } from '../settings/BudgetEditor';
import { HistoryPanel, HomeDashboard, type HistoryTarget } from './HomeDashboard';
import { SessionHistoryPanel } from '../chat/SessionHistoryPanel';
import { Explorer } from '../work/Explorer';
import { BoardView } from '../work/BoardView';
import { TaskDrawer, type Editing } from '../work/TaskDrawer';
import { TasksView } from '../work/TasksView';
import { TaskPage } from '../work/TaskPage';
import type { HomeContext } from '../chat/HomeCards';
import { StudioTour } from './StudioTour';
import { sessionEffort } from '../../lib/effort';
import type { Theme } from '../../lib/theme';
import { NavRail, type View } from './NavRail';
import { ResizeHandle } from '../ui/ResizeHandle';
import { SettingsView } from '../settings/SettingsView';
import { usePendingPairRequests } from './PairRequestPrompt';
import { StatusBar } from './StatusBar';
import { isTauri } from '@tauri-apps/api/core';
import { WorkbenchBar, type InspectorTab } from './WorkbenchBar';
import { agentTab, sessionTab, WorkspaceSidebar } from './WorkspaceSidebar';
import { chooseFolder, Client, errorText, type PairedNode, type Schema } from '../../lib/client';
import { endpoint, isCodeTab, isCustomAgent, isVisibleAgent, isConversationTab, topic, type Tab } from '../../lib/conversations';
import { folderTarget } from '../../lib/repoTree';
import { FileOpener } from '../ui/Markdown';
import { FilesFrom } from '../chat/FileView';
import { column, needsText, upsert, type Goal } from '../../lib/goals';
import { taskOf, tasksOf, unready, type Task } from '../../lib/tasks';
import { isPhone, usePhone } from '../../lib/pwa';
import { useWorkspace } from './useWorkspace';
import { useLiveData } from './useLiveData';
import { useOpenTerminals } from '../work/useOpenTerminals';
import { tabActions, useScopedTabs, type StudioTab, terminalTab } from './tabs';
import { chatActions } from '../chat/chatActions';
import { useCode } from '../work/useCode';
import { useSettingsNav } from '../settings/useSettingsNav';
import { PendingWork, ActivityPanel, useActivityFeed } from './PendingWork';
import { AccountMenu } from './AccountMenu';

const TerminalWorkspace = lazy(() => import('../work/TerminalWorkspace').then((module) => ({ default: module.TerminalWorkspace })));
const CodeViewer = lazy(() => import('../work/CodeViewer').then((module) => ({ default: module.CodeViewer })));
const ChangesCard = lazy(() => import('../work/CodeViewer').then((module) => ({ default: module.ChangesCard })));
const CandidateDiff = lazy(() => import('../work/CodeViewer').then((module) => ({ default: module.CandidateDiff })));

type WorkbenchProps = {
  node: PairedNode;
  nodes: PairedNode[];
  dark: boolean;
  update: AppUpdate;
  theme: Theme;
  onTheme: (theme: Theme) => void;
  onSwitchNode: (nodeId: string) => void;
  onAddNode: (node: PairedNode) => Promise<void>;
  disconnect: () => Promise<void>;
};
type SpaceModal = { defaultSpaceId?: string };

export function Workbench({ node, nodes, dark, theme, update, onTheme, onSwitchNode, onAddNode, disconnect }: WorkbenchProps) {
  const api = useMemo(() => new Client(node.origin, node.token), [node.origin, node.token]);
  const [budgetEditor, setBudgetEditor] = useState<BudgetTarget>();
  const [historyTarget, setHistoryTarget] = useState<HistoryTarget>();
  const [focusPacketId, setFocusPacketId] = useState<string | undefined>();
  const [view, setView] = useState<Exclude<View, 'settings'>>(() => isPhone() ? 'home' : 'sessions');
  const [tour, setTour] = useState<{ view: typeof view; active: string; left: boolean; right: boolean }>();
  const [tabs, setTabs] = useState<StudioTab[]>([]);
  const [active, setActive] = useState('');
  const [error, setError] = useState('');
  const phone = usePhone();
  const [activity, setActivity] = useState(false);
  const [left, setLeft] = useState(true);
  const desktopPanels = useRef<[boolean, boolean] | null>(null);
  const [right, setRight] = useState(false);
  const lastNonTerminal = useRef('');
  const [account, setAccount] = useState(false);
  const closeAccount = useCallback(() => setAccount(false), []);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('explorer');
  const [agentHeader, setAgentHeader] = useState<HTMLDivElement | null>(null);
  const [organizationAgent, setOrganizationAgent] = useState<Schema['Agent']>();
  const [profile, setProfile] = useState<{ agent: Schema['Agent'] }>();
  const [memoryLink, setMemoryLink] = useState<{scope: string; id: string}>();
  const [explorerChoice, setExplorerChoice] = useState<Record<string, string>>({});
  const [width, setWidth] = useState<number | undefined>(() => Number(localStorage.getItem('legos.sidebar')) || undefined);
  const [inspectorWidth, setInspectorWidth] = useState<number | undefined>(() => Number(localStorage.getItem('legos.inspector')) || undefined);
  const [taskDrawer, setTaskDrawer] = useState<{ edit?: Editing; spaceId?: string }>();
  const [spaceModal, setSpaceModal] = useState<SpaceModal>();
  const [back, setBack] = useState<string[]>([]);
  const [forward, setForward] = useState<string[]>([]);
  const { trees, agents, engines, loadWorkspace, sessions, worktrees, deferredClose, rememberDeferredClose, historyWrites, setSessionInHistory } = useWorkspace(api, node, setError);
  const {
    settingsTab, setSettingsTab, settingsEntry, setSettingsEntry, settingsTrigger, organizationCaller, setOrganizationCaller, settingsOpen,
    viewOrganization, backToSettings, openSettings, navigateRail, panel, setPanel, addingApp, setAddingApp, panelAgent, manageResource, closePanel,
  } = useSettingsNav({ agents, view, setView, phone, setActivity, setLeft, setProfile });
  const activeTab = tabs.find((item) => item.key === active);
  const fileTab = activeTab?.kind === 'agentfile' ? activeTab : undefined;
  const tab = activeTab?.kind === 'agentfile' ? undefined : activeTab;
  if (active && active !== terminalTab.key) lastNonTerminal.current = active;

  const origin = isCodeTab(tab) ? tabs.find((item): item is Tab => item.kind !== 'agentfile' && item.key === tab.origin) : undefined;
  // A file tab keeps its agent's conversation, so the inspector and stream stay on that agent.
  const fileAgent = fileTab && (agents.find(({ id }) => id === fileTab.id) ?? (profile?.agent.id === fileTab.id ? profile.agent : undefined));
  const activeConversation = fileAgent ? agentTab(fileAgent) ?? undefined : origin ?? tab;
  const conversation = isConversationTab(activeConversation) ? activeConversation : undefined;
  const channel = conversation && topic(conversation);
  const path = conversation && endpoint(conversation);
  const tabRef = useRef<StudioTab | undefined>(activeTab);
  tabRef.current = activeTab;
  function openFirstChat(agents: Schema['Agent'][], current: Schema['Home'] | undefined) {
    if (tabRef.current) return;
    const first = agents.find((agent) => agent.id === current?.agent_id) || (current ? undefined : agents[0]);
    const direct = first && agentTab(first);
    if (direct) { setTabs([direct]); setActive(direct.key); if (current?.state === 'intro') setView((page) => page === 'home' ? 'sessions' : page); if (current?.state === 'work') setShowWork(true); }
  }
  const {
    usage, budgetCards, packetQuestions, homeTick, setHomeTick, permissions, goals, setGoals, handoffs, setHandoffs,
    packets, packetsCursor, home, setHome, drafts, setDrafts, showWork, setShowWork, messages, setMessages, connection, busy, watch,
    pairTick, settingsRevision, setSettingsRevision, memoryTick, codeTick, terminalTick, terminalAccess, terminalAllowed, terminalAvailable, refreshTerminal,
    refreshHome, answer, refreshUsage, packetsChanged, loadMorePackets,
  } = useLiveData({ api, node, trees, loadWorkspace, channel, path, setError, onStart: openFirstChat });
  const pair = usePendingPairRequests(api, terminalAllowed, pairTick);
  const { feed, retry } = useActivityFeed(api, activity, goals);
  const terminalOpen = tabs.some(({ key }) => key === terminalTab.key) && terminalAvailable;
  const fullTerminal = tab?.kind === 'terminal' && terminalAvailable;
  const terminalShown = !settingsOpen && view === 'sessions' && fullTerminal;
  const openTerminals = useOpenTerminals(api, terminalAvailable, `${terminalTick} ${connection}`, terminalShown);
  useEffect(() => {
    if (terminalAccess && !terminalAvailable) {
      setTabs((items) => items.filter(({ key }) => key !== terminalTab.key));
      setActive((key) => key === terminalTab.key ? lastNonTerminal.current : key);
    }
  }, [terminalAccess, terminalAvailable]);
  useEffect(() => {
    if (phone && active) {
      desktopPanels.current ??= [left, right];
      setLeft(false); setRight(false);
    } else if (!phone && desktopPanels.current) {
      setLeft(desktopPanels.current[0]); setRight(desktopPanels.current[1]);
      desktopPanels.current = null;
    }
  }, [phone, active]);

  const { tabScope, setTabScope, scopeOf, activeTabScope, visibleTabs } = useScopedTabs(tabs, activeTab, sessions, worktrees);
  const forking = useRef(false);
  function openStudio({ goal, sessionId, spaceId }: Parameters<HomeContext['onStudio']>[0]) {
    // The owner or a plan made it, so no chat stands behind it.
    if (goal && !goal.session_id) return openTask(taskOf(goal));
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

  const needs = (permissions || []).filter((item) => item.state === 'pending');
  const pendingHandoffs = handoffs.filter((item) => item.state === 'pending');
  const goalNeeds = goals.filter((goal) => column(goal) === 'needs');
  const questions = packetQuestions.filter(({ packet_id }) => !goals.some(({ blockers }) => blockers?.some((blocker) => blocker.packet_id === packet_id)));
  const needsTotal = needs.length + goalNeeds.length + budgetCards.length + questions.length + pendingHandoffs.length;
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
  const tasks = useMemo(() => tasksOf(goals, handoffs), [goals, handoffs]);
  const openTask = (task: Task, jobId?: string) => {
    const from = view === 'tasks' || view === 'board' ? view : undefined;
    setView('sessions');
    const key = `task:${task.id}`;
    // A job asked for by name is shown also when the task is open already.
    setTabs((items) => items.map((item) => item.key === key && item.kind === 'task' ? { ...item, jobId, from } : item));
    open({ kind: 'task', id: task.id, key, label: task.title, spaceId: task.spaceId, jobId, from });
  };
  const showTask = (id: string) => { const task = tasks.find((item) => item.id === id); if (task) openTask(task); };
  const editTask = (edit: Editing) => setTaskDrawer({ edit });
  const startTask = async (task: Task) => unready(task) ? editTask({ task, job: task.jobs.find(({ agentId }) => !agentId) || (task.jobs.length > 1 ? undefined : task.jobs[0]), reason: 'Choose who does it and in which space, then it can start.' }) : task.handoff ? acceptHandoff(task.id).catch((error) => setError(errorText(error))) : goalAction(task.id, 'start');
  const keepGoal = (goal: Goal) => setGoals((items) => upsert(items, goal));
  const keepHandoff = (handoff: Schema['Handoff']) => setHandoffs((items) => items.map((item) => item.id === handoff.id ? handoff : item));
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
  const { openNewSession, open, handleSessionCreated, navigate, close } = tabActions({
    sessions, worktrees, trees, deferredClose, rememberDeferredClose, historyWrites, setSessionInHistory, scopeOf, setTabScope,
    tabs, setTabs, active, setActive, tabRef, lastNonTerminal, back, setBack, forward, setForward, setView, setActivity,
    needsSessions, conversationKey: conversation?.key, busy,
  });
  const { send, cancelQueued, forkSession, askSideQuestion, goalAction, saveName, chooseEntry, remoteCheck, draftAction, selectChatAgent, acceptHandoff, declineHandoff } = chatActions({
    api, conversation, tabRef, forking, loadWorkspace, open, setError, goals, setGoals, setHandoffs, home, setHome, setDrafts, setShowWork, setMessages, refreshHome,
  });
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
    if (item.kind === 'task') return tasks.find(({ id }) => id === item.id)?.title || item.label;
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
  const {
    setDraftTarget, activeCheckout, choices, worktree, terminalTargets, preferredTerminal, terminalBlocked, terminalEntryTarget,
    otherSources, codeGoal, diff, openFile, fileOpener, openDiff, reviewPath, reviewNotes,
  } = useCode({ api, trees, agents, worktrees, goals, setGoals, codeTick, conversation, tab, tabScope, activeTabScope, activeSession, activeSpaceId,
    explorerChoice, inspectorTab, right, fullTerminal, open, setError });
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
                  onAnswer={answer} onGoal={goalAction} onDiff={openDiff} onTask={showTask}
                  onAcceptHandoff={acceptHandoff} onDeclineHandoff={declineHandoff}
                  onOpenSession={openSession}
                  agentControl={conversation.kind === 'session' && <ChatAgentPicker key={conversation.key}
                    agents={agents} engines={engines} value={activeAgentId || ''} busy={busy}
                    disabled={inspectedAgent?.archived} onChange={selectChatAgent} />}
                  effortControl={<ChatEffortPicker key={`${conversation.key}:${activeAgentId || ''}`} api={api} disabled={busy || inspectedAgent?.archived}
                    value={sessionEffort(activeSession, lead)}
                    modelPath={conversation.kind === 'agent' ? `/agents/${conversation.id}/chat/model` : `/sessions/${conversation.id}/model`} />}
                  contextControl={(conversation.kind === 'session' || conversation.kind === 'agent') && <ChatContextControl key={conversation.key} api={api} watch={watch}
                    kind={conversation.kind} id={conversation.id}
                    chatId={conversation.kind === 'agent' && home?.agent_id === conversation.id ? home.chat_id : undefined}
                    refreshKey={`${lastReply?.id}:${lastReply?.state}:${busy}`} />}
                  onStop={() => void api.request(conversation.kind === 'agent' ? `/agents/${conversation.id}/chat/stop` : `/sessions/${conversation.id}/stop`, 'POST').catch((error) => setError(errorText(error)))} />;
  const profileNeeds = inspectedAgent ? [
    ...needs.filter(item => item.agent_id === inspectedAgent.id).map(item =>
      <PermissionCard key={item.id} value={item} agents={agents} onAnswer={answer} />),
    ...goalNeeds.filter(goal => goal.proposed_by === inspectedAgent.id).map(goal =>
      <button key={goal.id} type="button" className="inspector-approval" onClick={() => openGoal(goal)}>{goal.title} · {needsText(goal)}</button>),
  ] : [];

  const pendingWork = <PendingWork agents={agents} sessions={sessions} needs={needs} goalNeeds={goalNeeds} budgetCards={budgetCards}
    packetQuestions={questions} pendingHandoffs={pendingHandoffs} needsTotal={needsTotal} openGoal={openGoal} open={open}
    setFocusPacketId={setFocusPacketId} setView={setView} setBudgetEditor={setBudgetEditor} answer={answer} />;
  const canBack = back.some((key) => tabs.some((item) => item.key === key));
  const shownTask = tab?.kind === 'task' ? tasks.find(({ id }) => id === tab.id) : undefined;
  const isStudioPage = view === 'home' || view === 'board' || view === 'tasks';
  const showPageLibrary = isStudioPage && view !== 'tasks' && !phone && left;
  const resizeSidebar = (value: number) => { setWidth(value); localStorage.setItem('legos.sidebar', String(value)); };
  const library = <WorkspaceSidebar api={api} trees={trees} agents={agents} active={view === 'sessions' ? conversation?.key ?? active : undefined} width={width} needs={needsSessions} visible={!settingsOpen && (view === 'sessions' || showPageLibrary)}
                page={view === 'home' || view === 'board' ? view : undefined} onDashboard={() => setView('home')} onBoard={() => setView('board')}
                onOpen={(next) => { setView('sessions'); open(next); if (!phone && next?.kind === 'agent') setRight(true); if (phone) setLeft(false); }} onNew={(target) => { openNewSession(target); if (phone) setLeft(false); }}
                onSpace={(defaultSpaceId) => setSpaceModal({ defaultSpaceId })}
                onRefresh={() => { void loadWorkspace().catch((error) => setError(errorText(error))); }} />;

  const leftPanel = activity && !phone ? <ActivityPanel width={width} sessions={sessions} goals={goals} spaces={spaces} feed={feed} retry={retry}
    openGoal={openGoal} openStudio={openStudio} onClose={() => setActivity(false)}>{pendingWork}</ActivityPanel> : library;

  return <FilesFrom value={api}><main className="studio-frame">
    {taskDrawer && <TaskDrawer api={api} trees={trees} agents={agents} edit={taskDrawer.edit} defaultSpaceId={taskDrawer.spaceId} onClose={() => setTaskDrawer(undefined)}
      onGoal={keepGoal} onHandoff={keepHandoff} onSchedule={() => setHomeTick((value) => value + 1)} onStart={(id, handoff) => handoff ? acceptHandoff(id).catch((error) => setError(errorText(error))) : goalAction(id, 'start')} />}
    <div className="workbench">
      <div className="workbench-body">
        {!phone && <NavRail view={settingsOpen ? 'settings' : view}
          activityOpen={!settingsOpen && activity && left && (isStudioPage || view === 'sessions')} onActivity={openNeeds} needsCount={needsTotal} pairPending={pair.items.length} accountOpen={account} name={home?.preferred_name}
          onChangeView={navigateRail} onToggleAccount={() => setAccount(!account)} />}
        {account && !phone && <AccountMenu name={home?.preferred_name} nodeName={node.name} theme={theme} onTheme={onTheme}
          setBudgetEditor={setBudgetEditor} onClose={closeAccount} />}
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
            {!showPageLibrary && !phone && view !== 'tasks' && <button type="button" className="icon-button panel-toggle" aria-label="Toggle sidebar"
              aria-expanded={false} title="Toggle sidebar (⌘B)" onClick={() => setLeft(true)}><PanelLeft size={14} aria-hidden /></button>}
            <button className="account-action" type="button" onClick={() => setView('sessions')}><ArrowLeft size={14} aria-hidden />Back to chat</button>
          </header>
          {view === 'home' ? <HomeDashboard api={api} refresh={homeTick} agents={customAgents} allAgents={agents} engines={engines} trees={trees}
          needs={needsTotal} pendingSessions={needsSessions} onNeeds={openNeeds}
          onAddSpace={(defaultSpaceId) => setSpaceModal({ defaultSpaceId })} onNewSession={newHomeSession} onOpenSpace={openHomeSpace} onBudget={setBudgetEditor} onHistory={openHistory} onReload={refreshBudgets} />
          : view === 'tasks' ? <TasksView api={api} tasks={tasks} trees={trees} agents={agents} refresh={homeTick}
            onOpen={openTask} onStart={startTask} onGoal={keepGoal} onHandoff={keepHandoff} onError={setError}
            onNew={(spaceId) => setTaskDrawer({ spaceId })} onEdit={editTask} />
          : <BoardView tasks={tasks} spaces={spaces} agents={agents} onOpen={openTask} onTasks={() => setView('tasks')} onAccept={(task) => goalAction(task.id, 'accept')} />}
          {error && <div role="alert" className="error-banner"><span>{error}</span><button aria-label="Dismiss error" className="icon-button" onClick={() => setError('')}><X size={15} /></button></div>}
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
            onPacketsChanged={packetsChanged}
            onLoadMorePackets={loadMorePackets}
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
            theme={theme}
            onTheme={onTheme}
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
              openNewSession({ spaceId: activeSpaceId, sourceId: checkout?.sourceId, ...folderTarget(checkout?.worktree) });
            }}
            onTerminal={terminalAvailable && preferredTerminal ? () => { if (!fullTerminal) toggleTerminal(); } : undefined}
            agents={chatAgents} engines={engines} tabs={visibleTabs} active={active} sidebarOpen={left} inspectorOpen={right}
            needsSessions={needsSessions} sidebarWidth={width} inspectorWidth={inspectorWidth}
            canBack={canBack}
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
              {tabs.map((item) => item.kind === 'new' && <NewSessionView key={item.key} api={api} trees={trees} sessions={sessions} agents={agents} engines={engines}
                visible={!settingsOpen && view === 'sessions' && tab?.key === item.key} target={item.target} onTerminalTarget={setDraftTarget} onAddSpace={() => setSpaceModal({})}
                onClose={() => close(item.key)} onCreated={(next) => handleSessionCreated(item.key, next)} />)}
              {isCodeTab(tab) && worktree && <Suspense fallback={<p className="code-preview-state code-view-message" role="status">Loading preview…</p>}>
                {tab.kind === 'file' ? <CodeViewer key={tab.key} api={api} worktree={worktree} path={tab.path} at={tab.line}
                  refresh={codeTick} diff={diff?.data} notes={reviewNotes} onBack={origin && (() => open(origin))} />
                : <CandidateDiff key={tab.key} title={codeGoal?.title || 'Candidate diff'} worktree={worktree}
                  diff={diff?.data} error={diff?.error} onBack={origin && (() => open(origin))} />}
              </Suspense>}
              {tab?.kind === 'task' && (shownTask ? <TaskPage key={`${tab.key}:${tab.jobId || ''}`} api={api} watch={watch} task={shownTask} startJob={tab.jobId}
                back={tab.from === 'board' ? 'Work Items' : tab.from || !canBack ? 'Tasks' : 'Back to chat'} onBack={() => { if (tab.from || !canBack) setView(tab.from || 'tasks'); else navigate('back'); }} agents={agents} permissions={permissions || []}
                spaceName={spaces.find(({ id }) => id === shownTask.spaceId)?.name} from={sessions.find(({ id }) => id === shownTask.sessionId)?.title}
                onAction={goalAction} onStart={startTask} onEdit={() => editTask({ task: shownTask, job: shownTask.jobs.length > 1 ? undefined : shownTask.jobs[0] })} onDecline={(task) => task.handoff ? declineHandoff(task.id).catch((error) => setError(errorText(error))) : goalAction(task.id, 'decline')}
                onAnswer={answer} onSession={(id) => void openSession(id)} onDiff={openDiff} onGoal={keepGoal} onError={setError} />
                : <div className="startup" role="status">This task is no longer on the list.</div>)}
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
                    visible={terminalShown} dark={dark} terminals={openTerminals} devices={terminalAccess?.devices || []} deviceId={node.deviceId} />
                </Suspense>
              </div>}
            </div>
            {right && <>
              <ResizeHandle orientation="vertical" value={inspectorWidth || defaultWidth('--inspector-width')} min={220} max={Math.max(220, Math.floor(window.innerWidth * 0.54))}
                defaultValue={defaultWidth('--inspector-width')} label="Resize inspector" invert
                onChange={(value) => { setInspectorWidth(value); localStorage.setItem('legos.inspector', String(value)); }} />
              <aside className="inspector" data-section={showAgentInspector ? undefined : workspaceInspectorTab} style={{ width: inspectorWidth }} aria-label="Workspace inspector">
                <header className="inspector-header" hidden={showAgentInspector || (workspaceInspectorTab === 'explorer' && Boolean(worktree))}>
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
                {showAgentInspector && inspectedAgent && <AgentInspector chatKind={homeCtx ? 'home' : 'agent_chat'} header={agentHeader} lastRequest={messages.slice().reverse().find(message => message.author.kind === 'user')?.parts.find(part => part.type === 'text' && part.text)?.text} key={inspectedAgent.id} api={api} agent={inspectedAgent} agents={agents}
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
        onForgetNode={disconnect}
        needsCount={needsTotal}
        onOpenNeeds={openNeeds}
        terminalOpen={terminalShown}
        terminalCount={openTerminals.items?.length}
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
  </main></FilesFrom>;
}
