import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Loader2,
  Pencil,
  Plus,
  ShieldAlert,
  UserCheck,
  X,
} from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { EngineSetup, type EngineSelection } from './FirstAgent';
import { suggestedAccess, type AgentSettingsTarget, type AgentTransition } from './AgentSettings';
import { AgentInspector } from './AgentInspector';
import type { MemorySource } from './MemoryPanel';
import { shortTime } from '../lib/conversations';
import { AgentIcon, CharacterPicker, characterFor, type CharacterId } from './AgentIcon';
import { ACCESS_LEVELS, accessLabel, type AccessLevel } from '../lib/accessLevels';
import { Client, errorText, type Page, type Schema } from '../lib/client';
import type { Goal } from '../lib/goals';

type Agent = Schema['Agent'];
type AgentStats = Schema['AgentStats'];
type Engine = Schema['Engine'];
type Space = Schema['Space'];
type Packet = Schema['Packet'];
type PacketType = NonNullable<Packet['type']>;
type Skill = Schema['SkillVersion'];
type MemoryNote = Schema['MemoryNote'];

interface AgentsViewProps {
  api: Client;
  agents: Agent[];
  engines: Engine[];
  spaces: Space[];
  goals: Goal[];
  packets: Packet[];
  hasMorePackets?: boolean;
  focusPacketId?: string;
  onClearFocusPacket?: () => void;
  homeAgentId?: string;
  refresh: number;
  onOpenAgent: (agent: Agent, target?: AgentSettingsTarget, archived?: boolean) => void;
  onTransition: (agent: Agent, action: AgentTransition) => Promise<void>;
  onReload: () => Promise<void>;
  onMemorySource: (source: MemorySource) => void;
  onPacketsChanged: (updated?: Packet) => Promise<void>;
  onLoadMorePackets?: () => Promise<void>;
}

const PACKET_TYPES: { id: PacketType; label: string }[] = [
  { id: 'DELEGATE', label: 'Delegate task' },
  { id: 'REVIEW_REQUEST', label: 'Request review' },
  { id: 'CHANGE_REQUEST', label: 'Request changes' },
  { id: 'ESCALATE_APPROVAL', label: 'Request approval' },
  { id: 'MEMORY_SYNC', label: 'Sync memory notes' },
];

const AVATAR_TONES = [
  'bg-[var(--accent)] text-[var(--on-accent)]',
  'bg-[var(--deep)] text-[var(--on-deep)]',
  'bg-[var(--primary)] text-[var(--on-primary)]',
  'bg-[var(--accent-soft)] text-[var(--accent)]',
];

type TriBool = 'inherit' | 'true' | 'false';

type DraftAgent = {
  id?: string;
  name: string;
  character: CharacterId;
  role: string;
  title: string;
  reports_to: string;
  soul: string;
  engine_id: string;
  space_ids: string[];
  skills: string[];
  budget_monthly_usd: string;
  can_lead: boolean;
  can_delegate: TriBool;
  can_receive: boolean;
  access_level?: AccessLevel;
};

type EditingState = {
  draft: DraftAgent;
  initial: DraftAgent;
  etag: string | null;
  isNew: boolean;
};

function hasBudgetCap(value: number | string | null | undefined): boolean {
  if (value === null || value === undefined || value === '') return false;
  const parsed = typeof value === 'number' ? value : Number.parseFloat(value);
  return Number.isFinite(parsed);
}

function usdAmount(value: number | string | null | undefined): number {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string') {
    const parsed = Number.parseFloat(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  return 0;
}

function shortPacketId(id?: string): string {
  if (!id) return '';
  return id.length > 12 ? `pkt_…${id.slice(-6)}` : id;
}

function shortTokens(tokens?: number | null): string {
  if (!tokens) return '';
  return tokens >= 1000 ? `${Math.round(tokens / 1000)}k tokens` : `${tokens} tokens`;
}

function formatMs(ms: number | null | undefined): string {
  if (ms == null) return '—';
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${Math.round(ms)}ms`;
}

function sameList(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}

function toDraft(ag: Agent, fallbackEngine: string): DraftAgent {
  return {
    id: ag.id,
    name: ag.name || '',
    character: characterFor(ag).id,
    role: ag.role || 'builder',
    title: ag.title || '',
    reports_to: ag.reports_to || 'human',
    soul: ag.soul || '',
    engine_id: ag.engine_id || fallbackEngine,
    space_ids: [...(ag.space_ids || [])],
    skills: [...(ag.skills || [])],
    budget_monthly_usd:
      ag.budget_monthly_usd !== null && ag.budget_monthly_usd !== undefined
        ? String(ag.budget_monthly_usd)
        : '',
    can_lead: Boolean(ag.can_lead),
    can_delegate:
      ag.can_delegate === true ? 'true' : ag.can_delegate === false ? 'false' : 'inherit',
    can_receive: ag.can_receive !== false,
  };
}

export function AgentsView({
  api,
  agents,
  engines,
  spaces,
  goals,
  packets,
  hasMorePackets = false,
  focusPacketId,
  onClearFocusPacket,
  homeAgentId,
  refresh,
  onOpenAgent,
  onTransition,
  onReload,
  onMemorySource,
  onPacketsChanged,
  onLoadMorePackets,
}: AgentsViewProps) {
  const [subView, setSubView] = useState<'org' | 'roster' | 'archived'>('org');
  const [selectedNodeId, setSelectedNodeId] = useState<string>('all');
  const [statusFilter, setStatusFilter] = useState<'all' | 'awaiting' | 'completed'>('all');
  const [editing, setEditing] = useState<EditingState | null>(null);
  const editedAgent = !editing?.isNew ? agents.find((item) => item.id === editing?.draft.id) : undefined;
  const hiringEngine = editing?.isNew ? engines.find((engine) => engine.id === editing.draft.engine_id) : undefined;
  const suggestedLevel = editing?.isNew ? suggestedAccess(editing.draft.role) : undefined;
  const unsupportedPlan = hiringEngine?.capabilities?.read_only_mode === false;
  const blockedPlan = unsupportedPlan && (editing?.draft.access_level ?? suggestedLevel) === 'plan';
  const [editingOrganization, setEditingOrganization] = useState(false);
  const settingsDrawerRef = useRef<HTMLDivElement>(null);
  const [archived, setArchived] = useState<Agent[]>();
  const [archiveError, setArchiveError] = useState('');
  const [archiveAttempt, setArchiveAttempt] = useState(0);
  const [drawerError, setDrawerError] = useState('');
  const [saving, setSaving] = useState(false);

  const [skills, setSkills] = useState<Skill[]>([]);
  const [statsById, setStatsById] = useState<Record<string, AgentStats>>({});
  const [syncNotes, setSyncNotes] = useState<MemoryNote[]>([]);
  const [selectedNoteIds, setSelectedNoteIds] = useState<string[]>([]);
  const [syncScope, setSyncScope] = useState<'agent' | 'space'>('agent');

  // A2A Dispatcher form state
  const [toId, setToId] = useState<string>('');
  const [packetType, setPacketType] = useState<PacketType>('DELEGATE');
  const [goalId, setGoalId] = useState<string>('');
  const [summary, setSummary] = useState('');
  const [dispatchError, setDispatchError] = useState('');
  const [dispatching, setDispatching] = useState(false);

  // Inline escalation answer state
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [completingId, setCompletingId] = useState<string | null>(null);

  // Modal focus management
  const drawerNameRef = useRef<HTMLInputElement | null>(null);
  const triggerRef = useRef<HTMLElement | null>(null);

  const eligibleGoals = useMemo(
    () =>
      packetType === 'MEMORY_SYNC'
        ? goals
        : goals.filter((g) => g.status === 'running' || g.status === 'review'),
    [goals, packetType]
  );

  const selectedGoal = useMemo(
    () => eligibleGoals.find((g) => g.id === goalId) || eligibleGoals[0],
    [eligibleGoals, goalId]
  );

  const eligibleRecipients = useMemo(() => {
    const spaceId = selectedGoal?.space_id;
    return agents.filter((a) => {
      if (a.can_receive === false) return false;
      if (spaceId && a.space_ids?.length) {
        return a.space_ids.includes(spaceId);
      }
      return true;
    });
  }, [agents, selectedGoal]);

  useEffect(() => {
    if (selectedGoal?.id && selectedGoal.id !== goalId) {
      setGoalId(selectedGoal.id);
    } else if (!selectedGoal && goalId) {
      setGoalId('');
    }
  }, [selectedGoal, goalId]);

  useEffect(() => {
    if (!eligibleRecipients.some((a) => a.id === toId)) {
      setToId(eligibleRecipients[0]?.id || '');
    }
  }, [eligibleRecipients, toId]);

  useEffect(() => {
    if (focusPacketId) {
      setSubView('org');
      setSelectedNodeId('all');
      const el = document.getElementById(`packet-${focusPacketId}`);
      el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }, [focusPacketId]);

  useEffect(() => {
    let alive = true;
    api
      .request<Page<Skill>>('/skills')
      .then(({ data }) => {
        if (alive) setSkills(data.items || []);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api]);

  useEffect(() => {
    if (packetType !== 'MEMORY_SYNC' || !selectedGoal?.space_id) return;
    let alive = true;
    Promise.all([
      api.request<Page<MemoryNote>>(`/memory?scope=space&scope_id=${selectedGoal.space_id}`).catch(() => ({ data: { items: [] } })),
      api.request<Page<MemoryNote>>('/memory?scope=user').catch(() => ({ data: { items: [] } })),
    ]).then(([spaceMem, userMem]) => {
      if (!alive) return;
      const saved = [...(spaceMem.data.items || []), ...(userMem.data.items || [])].filter(
        (n) => n.state === 'saved' && n.id
      );
      setSyncNotes(saved);
    });
    return () => {
      alive = false;
    };
  }, [api, packetType, selectedGoal?.space_id]);

  useEffect(() => {
    let alive = true;
    if (subView !== 'roster') return;
    Promise.all(
      agents
        .filter((a) => a.id)
        .map(async (a) => {
          try {
            const { data } = await api.request<AgentStats>(`/agents/${a.id}/stats`);
            return [a.id!, data] as const;
          } catch {
            return null;
          }
        })
    ).then((entries) => {
      if (!alive) return;
      const next: Record<string, AgentStats> = {};
      for (const entry of entries) {
        if (entry) next[entry[0]] = entry[1];
      }
      setStatsById(next);
    });
    return () => {
      alive = false;
    };
  }, [api, agents, subView]);

  useEffect(() => {
    if (!editing) return;
    if (editing.isNew || editingOrganization) drawerNameRef.current?.focus();
    else settingsDrawerRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeDrawer();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [editing, editingOrganization]);

  const backToSettings = () => {
    if (editing) setEditing({ ...editing, draft: editing.initial });
    setDrawerError('');
    setEditingOrganization(false);
  };

  const closeDrawer = () => {
    setEditing(null);
    setEditingOrganization(false);
    setDrawerError('');
    requestAnimationFrame(() => triggerRef.current?.focus());
  };

  const agentById = (id?: string | null) => agents.find((a) => a.id === id);
  const engineById = (id?: string | null) => engines.find((e) => e.id === id);
  const goalById = (id?: string | null) => goals.find((g) => g.id === id);

  const entityLabel = (party?: Schema['PacketParty'] | string) => {
    if (!party) return 'Unknown';
    if (typeof party === 'string') {
      if (party === 'human') return 'You (Board)';
      return agentById(party)?.name || party;
    }
    if (party.kind === 'human') return 'You (Board)';
    return agentById(party.agent_id)?.name || party.agent_id || 'Agent';
  };

  const avatarTone = (agent: Agent) => {
    const idx = Math.max(
      0,
      agents.findIndex((a) => a.id === agent.id)
    );
    return AVATAR_TONES[idx % AVATAR_TONES.length];
  };

  const getRuntimeStatus = (ag: Agent) => {
    if (ag.status === 'working') {
      return {
        label: 'Working',
        doing: ag.doing || 'Processing turn',
        tone: 'text-[var(--accent)]',
        spin: true,
      };
    }
    if (ag.status === 'waiting') {
      return {
        label: 'Needs approval',
        doing: ag.doing || 'Waiting for approval',
        tone: 'text-[var(--warn)]',
        spin: false,
      };
    }
    if (ag.ready === false) {
      return {
        label: 'Unverified',
        doing: 'Test engine in Settings',
        tone: 'text-[var(--ink-muted)]',
        spin: false,
      };
    }
    return {
      label: 'Idle',
      doing: 'Awaiting delegation',
      tone: 'text-[var(--ink-muted)]',
      spin: false,
    };
  };

  // Build org tree rooted at 'human' (plus any orphans whose manager isn't in the list).
  const topTierAgents = useMemo(() => {
    const ids = new Set(agents.map((a) => a.id));
    return agents.filter(
      (a) => !a.reports_to || a.reports_to === 'human' || !ids.has(a.reports_to)
    );
  }, [agents]);

  const directReportsOf = (managerId: string) =>
    agents.filter((a) => a.reports_to === managerId);

  const focusedPackets = useMemo(() => {
    return packets.filter((p) => {
      if (selectedNodeId && selectedNodeId !== 'all') {
        const fromKey = p.from?.kind === 'human' ? 'human' : p.from?.agent_id;
        const toKey = p.to?.kind === 'human' ? 'human' : p.to?.agent_id;
        if (fromKey !== selectedNodeId && toKey !== selectedNodeId) return false;
      }
      if (statusFilter !== 'all' && p.status !== statusFilter) return false;
      return true;
    });
  }, [packets, selectedNodeId, statusFilter]);

  const workingCount = agents.filter((a) => a.status === 'working').length;
  const awaitingHumanCount = packets.filter(
    (p) => p.to?.kind === 'human' && p.status === 'awaiting'
  ).length;

  const selectEngine = useCallback((selection: EngineSelection | null) => {
    setEditing((cur) => cur?.isNew ? { ...cur, draft: { ...cur.draft, engine_id: selection?.id || '' } } : cur);
  }, []);

  const openNewDrawer = () => {
    triggerRef.current = document.activeElement as HTMLElement | null;
    setDrawerError('');
    const defaultSpaces = spaces[0]?.id ? [spaces[0].id] : [];
    const defaultManager = topTierAgents[0]?.id || 'human';
    const draft: DraftAgent = {
      name: '',
      character: 'mechanic',
      role: 'builder',
      title: 'Engineer',
      reports_to: defaultManager,
      soul: '',
      engine_id: '',
      space_ids: defaultSpaces,
      skills: [],
      budget_monthly_usd: '100',
      can_lead: false,
      can_delegate: 'inherit',
      can_receive: true,
    };
    setEditing({ isNew: true, draft, initial: draft, etag: null });
  };

  const openEditDrawer = useCallback(async (ag: Agent) => {
    if (!ag.id) return;
    triggerRef.current = document.activeElement as HTMLElement | null;
    setDrawerError('');
    const fallbackEngine = engines[0]?.id || 'eng_codex';
    try {
      const { data, etag } = await api.request<Agent>(`/agents/${ag.id}`);
      const fresh = toDraft(data, fallbackEngine);
      setEditing({ isNew: false, draft: fresh, initial: fresh, etag });
    } catch (err) {
      const optimistic = toDraft(ag, fallbackEngine);
      setEditing({ isNew: false, draft: optimistic, initial: optimistic, etag: null });
      setDrawerError(errorText(err));
    }
  }, [api, engines]);


  useEffect(() => {
    if (subView !== 'archived') return;
    let active = true;
    setArchiveError('');
    api.request<Page<Agent>>('/agents?archived=true').then(({ data }) => {
      if (active) setArchived(data.items ?? []);
    }).catch((err) => { if (active) setArchiveError(errorText(err)); });
    return () => { active = false; };
  }, [api, archiveAttempt, refresh, subView]);

  const handleSaveAgent = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editing) return;
    const { draft, initial, isNew } = editing;
    if (!draft.name.trim() || !draft.engine_id || blockedPlan) return;
    setSaving(true);
    setDrawerError('');
    try {
      const parsedBudget = draft.budget_monthly_usd.trim()
        ? Number.parseFloat(draft.budget_monthly_usd)
        : null;
      const budgetVal =
        parsedBudget !== null && Number.isFinite(parsedBudget) ? parsedBudget : null;

      if (isNew) {
        const payload: Record<string, unknown> = {
          name: draft.name.trim(),
          character: draft.character,
          role: draft.role.trim() || 'builder',
          title: draft.title.trim(),
          reports_to: draft.reports_to || 'human',
          ...(draft.soul.trim() ? { soul: draft.soul } : {}),
          access_level: draft.access_level ?? suggestedAccess(draft.role),
          engine_id: draft.engine_id,
          space_ids: draft.space_ids,
          skills: draft.skills,
          budget_monthly_usd: budgetVal,
          can_lead: draft.can_lead,
          can_receive: draft.can_receive,
        };
        if (draft.can_delegate !== 'inherit') {
          payload.can_delegate = draft.can_delegate === 'true';
        }
        await api.request<Agent>('/agents', 'POST', payload);
      } else if (draft.id) {
        const patch: Record<string, unknown> = {};
        if (draft.name.trim() !== initial.name) patch.name = draft.name.trim();
        if (draft.character !== initial.character) patch.character = draft.character;
        if (draft.title.trim() !== initial.title) patch.title = draft.title.trim();
        if (draft.reports_to !== initial.reports_to) patch.reports_to = draft.reports_to || 'human';
        if (!sameList(draft.space_ids, initial.space_ids)) patch.space_ids = draft.space_ids;
        if (!sameList(draft.skills, initial.skills)) patch.skills = draft.skills;
        if (draft.budget_monthly_usd !== initial.budget_monthly_usd) {
          patch.budget_monthly_usd = budgetVal;
        }
        if (draft.can_lead !== initial.can_lead) patch.can_lead = draft.can_lead;
        if (draft.can_receive !== initial.can_receive) patch.can_receive = draft.can_receive;
        if (draft.can_delegate !== initial.can_delegate) {
          patch.can_delegate =
            draft.can_delegate === 'inherit' ? null : draft.can_delegate === 'true';
        }
        if (Object.keys(patch).length > 0) {
          const { etag } = await api.request<Agent>(`/agents/${draft.id}`);
          await api.request<Agent>(`/agents/${draft.id}`, 'PATCH', patch, etag ? { 'If-Match': etag } : undefined);
        }
      }
      await onReload();
      if (isNew) closeDrawer();
      else {
        setEditing({ ...editing, draft, initial: draft });
        setEditingOrganization(false);
      }
    } catch (err) {
      setDrawerError(errorText(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDispatch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!summary.trim() || !toId || !goalId) return;
    if (packetType === 'MEMORY_SYNC' && selectedNoteIds.length === 0) {
      setDispatchError('Select at least one saved memory note to sync.');
      return;
    }
    setDispatching(true);
    setDispatchError('');
    try {
      const body: Record<string, unknown> = {
        type: packetType,
        to_agent_id: toId,
        goal_id: goalId,
        summary: summary.trim(),
        token_budget: 15000,
      };
      if (packetType === 'MEMORY_SYNC') {
        body.input = { note_ids: selectedNoteIds, scope: syncScope };
      }
      const { data } = await api.request<Packet>('/packets', 'POST', body);
      setSummary('');
      setSelectedNoteIds([]);
      await onPacketsChanged(data);
    } catch (err) {
      setDispatchError(errorText(err));
    } finally {
      setDispatching(false);
    }
  };

  const handleCompletePacket = async (packetId: string) => {
    const answer = (answers[packetId] || '').trim();
    if (!answer) {
      setDispatchError('Enter an answer or approval guidance before completing.');
      return;
    }
    setCompletingId(packetId);
    setDispatchError('');
    try {
      const { data } = await api.request<Packet>(
        `/packets/${packetId}/complete`,
        'POST',
        { answer }
      );
      setAnswers((prev) => {
        const next = { ...prev };
        delete next[packetId];
        return next;
      });
      onClearFocusPacket?.();
      await onPacketsChanged(data);
    } catch (err) {
      setDispatchError(errorText(err));
    } finally {
      setCompletingId(null);
    }
  };

  const renderAgentSubtree = (agent: Agent, depth: number) => {
    const id = agent.id || '';
    const st = getRuntimeStatus(agent);
    const eng = engineById(agent.engine_id);
    const reports = directReportsOf(id);
    const capped = hasBudgetCap(agent.budget_monthly_usd);
    const cap = usdAmount(agent.budget_monthly_usd);
    const spent = usdAmount(agent.spend?.month?.cost);
    const spendPct = capped
      ? cap === 0
        ? 100
        : Math.min(100, Math.round((spent / cap) * 100))
      : 0;
    const isSelected = selectedNodeId === id;
    const isTop = depth === 0;

    return (
      <div key={id} className="flex w-full flex-col items-center">
        <div
          className={`w-full p-4 transition-colors ${
            isTop ? 'max-w-md rounded-ds-lg' : 'rounded-ds-md'
          } border ${
            isSelected
              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
              : isTop
                ? 'border-[var(--border-subtle)] bg-[var(--surface)] hover:border-[var(--border-strong)]'
                : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)] hover:border-[var(--border-strong)]'
          }`}
        >
          <button
            type="button"
            aria-pressed={isSelected}
            onClick={() => setSelectedNodeId(isSelected ? 'all' : id)}
            className="w-full text-left"
          >
            <div className="flex items-start justify-between gap-2">
              <div className="flex items-center gap-3 min-w-0">
                {agent.character ? <AgentIcon agent={agent} size="md" /> : <span
                  className={`font-display flex shrink-0 items-center justify-center font-semibold ${avatarTone(agent)} ${
                    isTop ? 'h-10 w-10 rounded-ds-md text-body' : 'h-8 w-8 rounded-ds-md text-label'
                  }`}
                >
                  {(agent.name || '?')[0]?.toUpperCase()}
                </span>}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-display truncate text-body font-semibold text-[var(--ink)]">
                      {agent.name}
                    </span>
                    {isTop && agent.title ? (
                      <span className="truncate text-label text-[var(--ink-muted)]">
                        {agent.title}
                      </span>
                    ) : null}
                  </div>
                  <div className="truncate text-label text-[var(--ink-muted)]">
                    {!isTop && agent.title ? `${agent.title} · ` : ''}
                    {eng?.name || agent.engine_id || 'Engine'}
                  </div>
                </div>
              </div>
              <span className={`flex shrink-0 items-center gap-1 text-label font-medium ${st.tone}`}>
                {st.spin ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
                {st.label}
              </span>
            </div>

            <div className="mt-3 flex items-center justify-between text-label text-[var(--ink-secondary)]">
              <span>Monthly cap</span>
              <span className="font-mono tabular-nums">
                {capped ? `$${spent.toFixed(0)} / $${cap}` : `$${spent.toFixed(2)} · No cap`}
              </span>
            </div>
            <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[var(--surface-hover)]">
              <div
                className="h-full rounded-full bg-[var(--accent)]"
                style={{ width: `${spendPct}%` }}
              />
            </div>
          </button>

          <div className="mt-3 flex items-center justify-between border-t border-[var(--border-subtle)] pt-2">
            <button
              type="button"
              onClick={() => onOpenAgent(agent)}
              className="text-label font-medium text-[var(--accent)] hover:underline"
            >
              Open
            </button>
            <button
              type="button"
              onClick={() => void openEditDrawer(agent)}
              className="text-label text-[var(--ink-muted)] hover:text-[var(--ink)]"
            >
              Edit
            </button>
          </div>
        </div>

        {reports.length > 0 ? (
          <>
            <div className="h-6 w-px bg-[var(--border-strong)]" />
            <div className="relative w-full">
              {reports.length > 1 ? (
                <div className="mx-auto mb-5 hidden h-px w-4/5 bg-[var(--border-strong)] sm:block" />
              ) : null}
              <div
                className={`grid grid-cols-1 gap-4 ${
                  reports.length === 1
                    ? 'mx-auto max-w-sm'
                    : reports.length === 2
                      ? 'sm:grid-cols-2'
                      : 'sm:grid-cols-3'
                }`}
              >
                {reports.map((rep) => renderAgentSubtree(rep, depth + 1))}
              </div>
            </div>
          </>
        ) : null}
      </div>
    );
  };

  return (
    <main className="relative flex-1 overflow-y-auto bg-[var(--canvas)] px-6 py-5">
      <div className="mx-auto max-w-7xl space-y-5">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4 border-b border-[var(--border-subtle)] pb-4">
          <div>
            <h1 className="font-display text-display font-semibold tracking-tight text-[var(--ink)]">
              Org chart &amp; structured A2A
            </h1>
            <p className="mt-1 text-body text-[var(--ink-secondary)]">
              Explicit reporting hierarchy, hard budget caps, and typed agent-to-agent handoffs—no chaotic group chats.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <div
              role="tablist"
              aria-label="Agents view mode"
              className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-1"
            >
              <button
                type="button"
                role="tab"
                data-ds-raw="tab with aria-selected"
                aria-selected={subView === 'org'}
                onClick={() => setSubView('org')}
                className={`rounded-ds-md px-4 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                  subView === 'org'
                    ? 'bg-[var(--primary)] text-[var(--on-primary)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Org chart &amp; A2A
              </button>
              <button
                type="button"
                role="tab"
                data-ds-raw="tab with aria-selected"
                aria-selected={subView === 'roster'}
                onClick={() => setSubView('roster')}
                className={`rounded-ds-md px-4 py-2 text-label font-medium transition-colors whitespace-nowrap ${
                  subView === 'roster'
                    ? 'bg-[var(--primary)] text-[var(--on-primary)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Agent roster ({agents.length})
              </button>
              <button type="button" role="tab" aria-selected={subView === 'archived'} onClick={() => setSubView('archived')}
                className="whitespace-nowrap rounded-ds-md px-4 py-2 text-label font-medium text-[var(--ink-muted)] hover:text-[var(--ink)] aria-selected:text-[var(--ink)]">
                Archived
              </button>
            </div>

            <Button variant="accent" icon="plus" onClick={openNewDrawer}>Hire agent</Button>
          </div>
        </div>

        {/* SUBVIEW 1: ORG CHART & A2A PROTOCOL */}
        {subView === 'archived' ? (
          <div className="space-y-3" aria-label="Archived agents">
            {archiveError ? <div role="alert" className="space-y-2 text-label text-[var(--danger)]">
              <p>{archiveError}</p><Button variant="quiet" size="sm" onClick={() => setArchiveAttempt((count) => count + 1)}>Retry</Button>
            </div> : archived ? archived.length ? archived.map((agent) => <div key={agent.id}
              className="flex items-center justify-between gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
              <div className="flex items-center gap-3"><AgentIcon agent={agent} size="sm" />
                <span className="text-body text-[var(--ink)]">{agent.name}</span></div>
              <Button variant="quiet" onClick={() => onOpenAgent(agent, undefined, true)}>Open {agent.name}</Button>
            </div>) : <p className="text-label text-[var(--ink-muted)]">No archived agents</p>
              : <p role="status" className="text-label text-[var(--ink-muted)]">Loading archived agents…</p>}
          </div>
        ) : subView === 'org' ? (
          <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
            {/* Org Tree Canvas (7 cols) */}
            <section className="rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-6 xl:col-span-7">
              <div className="mb-6 flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                    Reporting hierarchy
                  </h2>
                  <p className="text-label text-[var(--ink-muted)]">
                    Click any node to filter its A2A envelopes, budget cap, and delegation paths.
                  </p>
                </div>
                <span className="text-label text-[var(--ink-muted)] tabular-nums">
                  {workingCount} working · {awaitingHumanCount} awaiting board
                </span>
              </div>

              <div className="flex flex-col items-center">
                {/* Tier 0: Human Board */}
                <button
                  type="button"
                  aria-pressed={selectedNodeId === 'human'}
                  onClick={() =>
                    setSelectedNodeId(selectedNodeId === 'human' ? 'all' : 'human')
                  }
                  className={`w-full max-w-sm rounded-ds-lg border p-4 text-left transition-colors ${
                    selectedNodeId === 'human'
                      ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                      : 'border-[var(--border-strong)] bg-[var(--surface-subtle)] hover:border-[var(--accent)]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                      <span className="font-display flex h-10 w-10 shrink-0 items-center justify-center rounded-ds-md bg-[var(--primary)] text-label font-semibold text-[var(--on-primary)]">
                        YOU
                      </span>
                      <div>
                        <div className="font-display text-body font-semibold text-[var(--ink)]">
                          Human Board
                        </div>
                        <div className="text-label text-[var(--ink-muted)]">
                          Board &amp; Human Override · Hard-stop owner
                        </div>
                      </div>
                    </div>
                    <UserCheck className="h-4 w-4 shrink-0 text-[var(--accent)]" />
                  </div>
                </button>

                {topTierAgents.length > 0 ? (
                  <>
                    <div className="h-7 w-px bg-[var(--border-strong)]" />
                    <div className="flex w-full flex-col items-center gap-6">
                      {topTierAgents.map((lead) => renderAgentSubtree(lead, 0))}
                    </div>
                  </>
                ) : (
                  <p className="mt-6 text-label text-[var(--ink-muted)]">
                    No agents hired yet. Click Hire agent to build your reporting hierarchy.
                  </p>
                )}
              </div>

              <div className="mt-6 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-subtle)] pt-4 text-label text-[var(--ink-muted)]">
                <div className="flex items-center gap-2">
                  <ShieldAlert className="h-4 w-4 shrink-0 text-[var(--accent)]" />
                  <span>
                    Delegation flows top-down. Escalations walk one hop at a time along reports_to until resolved or answered by you.
                  </span>
                </div>
              </div>
            </section>

            {/* Right Column: Structured A2A Protocol Bus & Dispatcher (5 cols) */}
            <section className="flex flex-col rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5 xl:col-span-5">
              <div className="flex min-h-0 flex-1 flex-col gap-3">
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <h2 className="font-display text-body font-semibold text-[var(--ink)]">
                      Structured A2A Bus
                    </h2>
                    <p className="text-label text-[var(--ink-muted)]">
                      {selectedNodeId === 'all'
                        ? `Showing typed inter-agent handoffs (${focusedPackets.length})`
                        : `Filtered by ${entityLabel(selectedNodeId)} (${focusedPackets.length})`}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    {selectedNodeId !== 'all' ? (
                      <button
                        type="button"
                        onClick={() => setSelectedNodeId('all')}
                        className="text-label font-medium text-[var(--accent)] hover:underline"
                      >
                        Show all
                      </button>
                    ) : null}
                  </div>
                </div>

                {/* Status filter pills */}
                <div className="flex items-center gap-2" role="group" aria-label="Filter packets by status">
                  {(
                    [
                      ['all', 'All'],
                      ['awaiting', 'Awaiting'],
                      ['completed', 'Completed'],
                    ] as const
                  ).map(([val, label]) => (
                    <button
                      key={val}
                      type="button"
                      aria-pressed={statusFilter === val}
                      onClick={() => setStatusFilter(val)}
                      className={`rounded-ds-md px-3 py-1 text-label font-medium transition-colors ${
                        statusFilter === val
                          ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                          : 'text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]'
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>

                {/* Live A2A Envelopes */}
                <div className="min-h-0 flex-1 max-h-125 space-y-3 overflow-y-auto pr-1">
                  {focusedPackets.length === 0 ? (
                    <div className="rounded-ds-md border border-dashed border-[var(--border-subtle)] p-6 text-center text-label text-[var(--ink-muted)]">
                      No A2A packets recorded yet.
                    </div>
                  ) : (
                    focusedPackets.map((pkt) => {
                      const pktId = pkt.id || '';
                      const goal = goalById(pkt.goal_id);
                      const needsHuman =
                        pkt.to?.kind === 'human' && pkt.status === 'awaiting';
                      const focused = focusPacketId === pktId;
                      return (
                        <div
                          key={pktId}
                          id={`packet-${pktId}`}
                          className={`rounded-ds-md border p-4 space-y-2 ${
                            focused
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                              : 'border-[var(--border-subtle)] bg-[var(--surface-subtle)]'
                          }`}
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2 text-label">
                            <div className="flex items-center gap-2 font-mono">
                              <span className="font-semibold text-[var(--ink)]" title={pktId}>
                                {shortPacketId(pktId)}
                              </span>
                              <span aria-hidden="true">·</span>
                              <span
                                className={
                                  pkt.type === 'ESCALATE_APPROVAL'
                                    ? 'font-semibold text-[var(--warn)]'
                                    : 'font-semibold text-[var(--accent)]'
                                }
                              >
                                {pkt.type}
                              </span>
                            </div>
                            <span className="font-mono text-[var(--ink-muted)] tabular-nums">
                              {shortTime(pkt.created_at)}
                              {pkt.token_budget ? ` · ${shortTokens(pkt.token_budget)}` : ''}
                            </span>
                          </div>

                          <div className="flex items-center gap-2 text-label font-medium text-[var(--ink)]">
                            <span>{entityLabel(pkt.from)}</span>
                            <ArrowRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                            <span>{entityLabel(pkt.to)}</span>
                            <span className="ml-auto truncate text-label font-normal text-[var(--ink-muted)]">
                              {goal?.title || pkt.goal_id}
                            </span>
                          </div>

                          <p className="text-label leading-5 text-[var(--ink-secondary)]">
                            {pkt.summary}
                          </p>

                          {pkt.answer ? (
                            <p className="rounded-ds-md bg-[var(--ok-tint)] px-3 py-2 text-label text-[var(--ok)]">
                              Answer: {pkt.answer}
                            </p>
                          ) : null}

                          <div className="flex items-center justify-between text-label">
                            <span
                              className={`font-medium ${
                                pkt.status === 'completed'
                                  ? 'text-[var(--ok)]'
                                  : pkt.status === 'awaiting'
                                    ? 'text-[var(--warn)]'
                                    : 'text-[var(--accent)]'
                              }`}
                            >
                              {pkt.status === 'awaiting'
                                ? pkt.to?.kind === 'human'
                                  ? 'Awaiting human approval'
                                  : 'Awaiting recipient'
                                : pkt.status === 'completed'
                                  ? 'Completed & audited'
                                  : 'Delivered to inbox'}
                            </span>
                            <span className="font-mono text-[var(--ink-muted)]">
                              {pkt.status}
                            </span>
                          </div>

                          {needsHuman ? (
                            <div className="flex gap-2 pt-1">
                              <input
                                data-ds-raw="inline with action button, needs aria-label"
                                type="text"
                                aria-label={`Answer for ${pktId}`}
                                value={answers[pktId] || ''}
                                onChange={(e) =>
                                  setAnswers((prev) => ({
                                    ...prev,
                                    [pktId]: e.target.value,
                                  }))
                                }
                                placeholder="Approve with guidance…"
                                className="min-w-0 flex-1 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-label text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none"
                              />
                              <Button
                                variant="accent"
                                size="sm"
                                icon="check"
                                disabled={completingId === pktId || !(answers[pktId] || '').trim()}
                                onClick={() => void handleCompletePacket(pktId)}
                              >
                                Complete
                              </Button>
                            </div>
                          ) : null}
                        </div>
                      );
                    })
                  )}
                  {hasMorePackets && onLoadMorePackets ? (
                    <button
                      type="button"
                      onClick={() => void onLoadMorePackets()}
                      className="w-full rounded-ds-md border border-[var(--border-subtle)] py-2 text-label font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
                    >
                      Load older packets
                    </button>
                  ) : null}
                </div>
              </div>

              {/* Interactive A2A Dispatcher */}
              <form
                onSubmit={(e) => void handleDispatch(e)}
                className="mt-4 space-y-3 border-t border-[var(--border-subtle)] pt-4"
              >
                <div className="text-label font-semibold text-[var(--ink)]">
                  Dispatch structured A2A handoff
                </div>

                {dispatchError ? (
                  <p role="alert" className="rounded-ds-md bg-[var(--danger-tint)] px-3 py-2 text-label text-[var(--danger)]">
                    {dispatchError}
                  </p>
                ) : null}

                <div className="grid grid-cols-2 gap-2">
                  <select
                    aria-label="To agent"
                    value={toId}
                    onChange={(e) => setToId(e.target.value)}
                    className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    {eligibleRecipients.length === 0 ? (
                      <option value="">No eligible agents</option>
                    ) : (
                      eligibleRecipients.map((a) => (
                        <option key={a.id} value={a.id}>
                          To: {a.name}
                        </option>
                      ))
                    )}
                  </select>

                  <select
                    aria-label="Packet type"
                    value={packetType}
                    onChange={(e) => setPacketType(e.target.value as PacketType)}
                    className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-2 text-label text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    {PACKET_TYPES.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.label}
                      </option>
                    ))}
                  </select>
                </div>

                <select
                  aria-label="Goal reference"
                  value={goalId}
                  onChange={(e) => setGoalId(e.target.value)}
                  className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-mono text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                >
                  {eligibleGoals.length === 0 ? (
                    <option value="">No active goals available</option>
                  ) : (
                    eligibleGoals.map((g) => (
                      <option key={g.id} value={g.id}>
                        {g.title} ({g.status})
                      </option>
                    ))
                  )}
                </select>

                {packetType === 'MEMORY_SYNC' ? (
                  <div className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-label">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-medium text-[var(--ink-muted)]">Target scope</span>
                      <select
                        aria-label="Memory sync scope"
                        value={syncScope}
                        onChange={(e) => setSyncScope(e.target.value as 'agent' | 'space')}
                        className="rounded-ds-xs border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-1 text-label text-[var(--ink)]"
                      >
                        <option value="agent">Recipient agent</option>
                        <option value="space">Goal space</option>
                      </select>
                    </div>
                    {syncNotes.length === 0 ? (
                      <p className="text-[var(--ink-muted)]">No saved notes in this space or user scope.</p>
                    ) : (
                      <div className="flex flex-wrap gap-2">
                        {syncNotes.map((n) => {
                          const nid = n.id || '';
                          const checked = selectedNoteIds.includes(nid);
                          return (
                            <button
                              key={nid}
                              type="button"
                              onClick={() =>
                                setSelectedNoteIds((prev) =>
                                  checked ? prev.filter((id) => id !== nid) : [...prev, nid]
                                )
                              }
                              className={`rounded-ds-sm border px-2 py-1 text-label ${
                                checked
                                  ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                                  : 'border-[var(--border-subtle)] text-[var(--ink-secondary)]'
                              }`}
                            >
                              {n.title || nid}
                            </button>
                          );
                        })}
                      </div>
                    )}
                  </div>
                ) : null}

                <div className="flex gap-2">
                  <input
                    data-ds-raw="inline with submit button"
                    type="text"
                    value={summary}
                    onChange={(e) => setSummary(e.target.value)}
                    placeholder="Payload: e.g. Audit idempotency key validation"
                    className="min-w-0 flex-1 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none"
                  />
                  <Button
                    type="submit"
                    variant="primary"
                    icon="send"
                    disabled={
                      dispatching ||
                      !summary.trim() ||
                      !toId ||
                      !goalId ||
                      (packetType === 'MEMORY_SYNC' && selectedNoteIds.length === 0)
                    }
                  >
                    Send
                  </Button>
                </div>
              </form>
            </section>
          </div>
        ) : (
          /* SUBVIEW 2: FULL AGENT ROSTER */
          <div className="grid grid-cols-1 gap-5 md:grid-cols-2 xl:grid-cols-3">
            {agents.map((ag) => {
              const id = ag.id || '';
              const st = getRuntimeStatus(ag);
              const eng = engineById(ag.engine_id);
              const capped = hasBudgetCap(ag.budget_monthly_usd);
              const cap = usdAmount(ag.budget_monthly_usd);
              const spent = usdAmount(ag.spend?.month?.cost);
              const spendPct = capped
                ? cap === 0
                  ? 100
                  : Math.min(100, Math.round((spent / cap) * 100))
                : 0;
              const stats = statsById[id];

              return (
                <section
                  key={id}
                  className="flex flex-col justify-between rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] p-5"
                >
                  <div className="space-y-4">
                    <div className="flex items-start justify-between gap-3">
                      <div className="flex items-center gap-3 min-w-0">
                        {ag.character ? <AgentIcon agent={ag} size="md" /> : <span
                          className={`font-display flex h-11 w-11 shrink-0 items-center justify-center rounded-ds-md text-title font-semibold ${avatarTone(ag)}`}
                        >
                          {(ag.name || '?')[0]?.toUpperCase()}
                        </span>}
                        <div className="min-w-0">
                          <h2 className="font-display truncate text-title font-semibold text-[var(--ink)]">
                            {ag.name}
                          </h2>
                          <div className="truncate text-label text-[var(--ink-muted)]">
                            {ag.title || ag.role} · Reports to {entityLabel(ag.reports_to || 'human')}
                          </div>
                        </div>
                      </div>

                      <span
                        className={`flex items-center gap-2 text-label font-medium whitespace-nowrap ${st.tone}`}
                      >
                        {st.spin ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : null}
                        {st.label}
                      </span>
                    </div>

                    {ag.soul ? (
                      <p className="text-label italic leading-5 text-[var(--ink-secondary)]">
                        “{ag.soul.split('\n').find(line => line.trim() && !line.startsWith('#')) || ag.soul}”
                      </p>
                    ) : null}

                    <div className="space-y-2 border-y border-[var(--border-subtle)] py-3 text-label">
                      <div className="flex items-center justify-between">
                        <span className="text-[var(--ink-muted)]">Monthly spend cap</span>
                        <span className="font-mono text-[var(--ink)] tabular-nums">
                          {capped ? `$${spent.toFixed(2)} / $${cap}` : `$${spent.toFixed(2)} · No cap`}
                        </span>
                      </div>
                      <div className="h-1.5 overflow-hidden rounded-full bg-[var(--surface-subtle)]">
                        <div
                          className="h-full rounded-full bg-[var(--accent)]"
                          style={{ width: `${spendPct}%` }}
                        />
                      </div>
                    </div>

                    <div className="grid grid-cols-3 gap-2">
                      <div>
                        <div className="text-label text-[var(--ink-muted)]">Issues 7d</div>
                        <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                          {stats?.issues != null ? stats.issues : '—'}
                        </div>
                      </div>
                      <div>
                        <div className="text-label text-[var(--ink-muted)]">Success</div>
                        <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                          {stats?.success_rate != null
                            ? `${Math.round(stats.success_rate * 100)}%`
                            : '—'}
                        </div>
                      </div>
                      <div>
                        <div className="text-label text-[var(--ink-muted)]">First token</div>
                        <div className="font-mono text-body font-semibold text-[var(--ink)] tabular-nums">
                          {formatMs(stats?.ttft_p50_ms)}
                        </div>
                      </div>
                    </div>

                    <div className="space-y-1 text-label text-[var(--ink-muted)]">
                      <div>
                        Skills:{' '}
                        <span className="text-[var(--ink-secondary)]">
                          {ag.skills?.length ? ag.skills.join(' · ') : 'None'}
                        </span>
                      </div>
                      <div>
                        Engine:{' '}
                        <strong className="font-medium text-[var(--ink)]">
                          {eng?.name || ag.engine_id}
                        </strong>
                        {eng?.command ? (
                          <span
                            className="ml-1 font-mono text-mono"
                            title={eng.command}
                          >
                            ({eng.command.split(/[\\/]/).at(-1) || eng.command})
                          </span>
                        ) : null}
                      </div>
                    </div>
                  </div>

                  <div className="mt-5 flex items-center gap-2 border-t border-[var(--border-subtle)] pt-4">
                    <button
                      type="button"
                      onClick={() => onOpenAgent(ag)}
                      className="flex items-center gap-2 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2 text-label font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)] whitespace-nowrap"
                    >
                      <ArrowRight className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
                      Open {ag.name}
                    </button>
                    <button
                      type="button"
                      onClick={() => void openEditDrawer(ag)}
                      className="flex items-center gap-2 rounded-ds-md px-3 py-2 text-label font-medium text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] whitespace-nowrap"
                    >
                      <Pencil className="h-3.5 w-3.5" />
                      Edit
                    </button>
                  </div>
                </section>
              );
            })}

            <button
              type="button"
              onClick={openNewDrawer}
              className="flex min-h-64 flex-col items-center justify-center gap-2 rounded-ds-lg border border-dashed border-[var(--border-strong)] p-6 text-center transition-colors hover:border-[var(--accent)] hover:bg-[var(--surface)]"
            >
              <Plus className="h-6 w-6 text-[var(--ink-muted)]" />
              <span className="font-display text-body font-semibold text-[var(--ink)]">
                Hire new agent
              </span>
              <span className="max-w-xs text-label leading-5 text-[var(--ink-muted)]">
                Assign reporting line, budget hard-stop, skills, and engine runtime.
              </span>
            </button>
          </div>
        )}
      </div>

      {/* Slide-over Hire / Edit Agent Drawer */}
      {editing ? (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={editing.isNew ? 'Hire agent' : `Edit ${editing.draft.name}`}
          className="fixed inset-0 z-50 flex justify-end bg-[var(--scrim)]"
          onClick={closeDrawer}
        >
          {editedAgent && !editingOrganization ? <div
            ref={settingsDrawerRef} tabIndex={-1} onClick={event => event.stopPropagation()}
            className="flex h-full w-full max-w-md flex-col border-l border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
          >
            <AgentInspector api={api} agent={editedAgent} agents={agents} engines={engines} spaces={spaces}
              refresh={refresh} memoryRefresh={refresh} protectedAgent={Boolean(editedAgent.implicit_engine || editedAgent.id === homeAgentId)}
              onCloseSettings={closeDrawer} onOpenOrganization={() => setEditingOrganization(true)}
              onTransition={async action => { await onTransition(editedAgent, action); closeDrawer(); }}
              onReload={onReload} onError={setDrawerError}
              onMemorySource={source => { closeDrawer(); onMemorySource(source); }} />
            {drawerError && <p className="p-4 text-body-sm text-[var(--danger)]" role="alert">{drawerError}</p>}
          </div> :
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => void handleSaveAgent(e)}
            className="flex h-full w-full max-w-md flex-col border-l border-[var(--border-strong)] bg-[var(--surface)] shadow-[var(--shadow-pop)]"
          >
            <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
              <h2 className="text-title text-[var(--ink)]">
                {editing.isNew ? 'Hire agent into org chart' : 'Organization'}
              </h2>
              <button
                type="button"
                onClick={editing.isNew ? closeDrawer : backToSettings}
                aria-label={editing.isNew ? 'Close drawer' : 'Back to settings'}
                className="rounded-ds-sm p-1 text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]"
              >
                {editing.isNew ? <X className="h-4 w-4" /> : <ArrowLeft className="h-4 w-4" />}
              </button>
            </div>

            <div className="flex-1 space-y-4 overflow-y-auto p-5">
              {drawerError ? (
                <p role="alert" className="rounded-ds-md bg-[var(--danger-tint)] px-3 py-2 text-body-sm text-[var(--danger)]">
                  {drawerError}
                </p>
              ) : null}

              {editing.isNew && <div className="space-y-1">
                <span className="text-body-sm font-medium text-[var(--ink-muted)]">Character</span>
                <CharacterPicker value={editing.draft.character} onChange={(character) => setEditing({ ...editing, draft: { ...editing.draft, character } })} />
              </div>}

              <div className="grid grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-body-sm font-medium text-[var(--ink-muted)]">Name</span>
                  <input
                    data-ds-raw="needs ref and required"
                    ref={drawerNameRef}
                    type="text"
                    required
                    value={editing.draft.name}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, name: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-body-sm font-medium text-[var(--ink-muted)]">Title</span>
                  <input
                    data-ds-raw="inline in custom drawer layout"
                    type="text"
                    value={editing.draft.title}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, title: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-body-sm font-medium text-[var(--ink-muted)]">
                    Reports to
                  </span>
                  <select
                    value={editing.draft.reports_to}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, reports_to: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  >
                    <option value="human">You (Board)</option>
                    {agents
                      .filter((a) => a.id !== editing.draft.id)
                      .map((a) => (
                        <option key={a.id} value={a.id}>
                          {a.name} {a.title ? `(${a.title})` : ''}
                        </option>
                      ))}
                  </select>
                </label>

                <label className="space-y-1">
                  <span className="text-body-sm font-medium text-[var(--ink-muted)]">
                    Monthly cap (USD)
                  </span>
                  <input
                    data-ds-raw="numeric with min/step"
                    type="number"
                    min={0}
                    step="any"
                    placeholder="No limit"
                    value={editing.draft.budget_monthly_usd}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, budget_monthly_usd: e.target.value },
                      })
                    }
                    className="w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-body text-[var(--ink)] tabular-nums focus:border-[var(--accent)] focus:outline-none"
                  />
                </label>
              </div>

              <div className="flex flex-wrap items-center gap-4 text-body-sm text-[var(--ink-secondary)]">
                <label className="settings-toggle-row items-center gap-2">
                  <input
                    className="settings-checkbox"
                    type="checkbox"
                    checked={editing.draft.can_lead}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, can_lead: e.target.checked },
                      })
                    }
                  />
                  Can lead
                </label>
                <label className="settings-toggle-row items-center gap-2">
                  <input
                    className="settings-checkbox"
                    type="checkbox"
                    checked={editing.draft.can_receive}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, can_receive: e.target.checked },
                      })
                    }
                  />
                  Can receive A2A
                </label>
                <label className="flex items-center gap-2">
                  <span className="text-[var(--ink-muted)]">Delegation</span>
                  <select
                    aria-label="Delegation permission"
                    value={editing.draft.can_delegate}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        draft: { ...editing.draft, can_delegate: e.target.value as TriBool },
                      })
                    }
                    className="rounded-ds-xs border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2 py-1 text-body-sm text-[var(--ink)]"
                  >
                    <option value="inherit">Default (lead)</option>
                    <option value="true">Allowed</option>
                    <option value="false">Blocked</option>
                  </select>
                </label>
              </div>

              {editing.isNew && <>
                <Field label="Role" value={editing.draft.role} onChange={(e: React.ChangeEvent<HTMLInputElement>) =>
                  setEditing({ ...editing, draft: { ...editing.draft, role: e.target.value.slice(0, 48) } })} />
                <label className="flex items-center justify-between gap-2 text-body-sm text-[var(--ink-muted)]">
                  Home chat access
                  <select className="rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-2 py-1 text-body-sm text-[var(--ink)]"
                    value={editing.draft.access_level ?? ''} onChange={(e) => setEditing({ ...editing,
                      draft: { ...editing.draft, access_level: e.target.value ? e.target.value as AccessLevel : undefined },
                    })}>
                    <option value="">Role suggestion ({accessLabel(suggestedLevel!)})</option>
                    {ACCESS_LEVELS.map((item) => <option key={item.id} value={item.id} disabled={item.id === 'plan' && unsupportedPlan}>{item.label}</option>)}
                  </select>
                </label>
                {blockedPlan && <p className="text-body-sm text-[var(--warn)]">Plan is unavailable with this harness. Choose an access level to continue.</p>}
                <label className="block space-y-1">
                  <span className="text-body-sm font-medium text-[var(--ink-muted)]">Working principle (soul)</span>
                  <textarea data-ds-raw="multiline" rows={2} value={editing.draft.soul} maxLength={4000}
                    placeholder="Use the role’s default"
                    onChange={(e) => setEditing({ ...editing, draft: { ...editing.draft, soul: e.target.value } })}
                    className="w-full resize-none rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-body text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
                </label>
                <EngineSetup api={api} onReady={selectEngine} />
              </>}

              {spaces.length > 0 ? (
                <div className="space-y-2">
                  <div className="text-body-sm font-medium text-[var(--ink-muted)]">Spaces</div>
                  <div className="flex flex-wrap gap-2">
                    {spaces.map((sp) => {
                      const sid = sp.id || '';
                      const active = editing.draft.space_ids.includes(sid);
                      return (
                        <button
                          key={sid}
                          type="button"
                          onClick={() => {
                            const next = active
                              ? editing.draft.space_ids.filter((s) => s !== sid)
                              : [...editing.draft.space_ids, sid];
                            setEditing({
                              ...editing,
                              draft: { ...editing.draft, space_ids: next },
                            });
                          }}
                          className={`rounded-ds-md border px-3 py-1 text-body-sm transition-colors ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          {sp.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : null}

              {skills.length > 0 ? (
                <div className="space-y-2">
                  <div className="text-body-sm font-medium text-[var(--ink-muted)]">Skills</div>
                  <div className="flex flex-wrap gap-2">
                    {skills.map((sk) => {
                      const slug = sk.slug || '';
                      const active = editing.draft.skills.includes(slug);
                      return (
                        <button
                          key={slug}
                          type="button"
                          onClick={() => {
                            const next = active
                              ? editing.draft.skills.filter((s) => s !== slug)
                              : [...editing.draft.skills, slug];
                            setEditing({
                              ...editing,
                              draft: { ...editing.draft, skills: next },
                            });
                          }}
                          className={`rounded-ds-md border px-3 py-1 text-body-sm transition-colors ${
                            active
                              ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                              : 'border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]'
                          }`}
                        >
                          {sk.name || slug}
                        </button>
                      );
                    })}
                  </div>
                </div>
              ) : null}

            </div>

            <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-4">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={editing.isNew ? closeDrawer : backToSettings}
                  className="rounded-ds-md px-4 py-2 text-body-sm font-medium text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  Cancel
                </button>
                <Button type="submit" variant="accent" disabled={saving || !editing.draft.engine_id || blockedPlan}>
                  {editing.isNew ? 'Hire agent' : 'Save changes'}
                </Button>
              </div>
            </div>
          </form>}
        </div>
      ) : null}
    </main>
  );
}
