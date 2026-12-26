import { useEffect, useMemo, useState } from 'react';
import { ArrowRight } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';
import { shortTime } from '../../lib/conversations';
import { Client, errorText, type Page, type Schema } from '../../lib/client';
import type { Goal } from '../../lib/goals';
import { shortPacketId, shortTokens, type Agent, type Packet, type PacketType, type MemoryNote } from './agentDisplay';

const PACKET_TYPES: { id: PacketType; label: string }[] = [
  { id: 'DELEGATE', label: 'Delegate task' },
  { id: 'REVIEW_REQUEST', label: 'Request review' },
  { id: 'CHANGE_REQUEST', label: 'Request changes' },
  { id: 'ESCALATE_APPROVAL', label: 'Request approval' },
  { id: 'MEMORY_SYNC', label: 'Sync memory notes' },
];

type Deps = {
  api: Client;
  agents: Agent[];
  goals: Goal[];
  packets: Packet[];
  selectedNodeId: string;
  onClearFocusPacket?: () => void;
  onPacketsChanged: (updated?: Packet) => Promise<void>;
};

export function usePacketBus({ api, agents, goals, packets, selectedNodeId, onClearFocusPacket, onPacketsChanged }: Deps) {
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

  const [statusFilter, setStatusFilter] = useState<'all' | 'awaiting' | 'completed'>('all');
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
  return {
    toId, setToId, packetType, setPacketType, goalId, setGoalId, summary, setSummary, dispatchError, dispatching, answers, setAnswers, completingId,
    syncNotes, selectedNoteIds, setSelectedNoteIds, syncScope, setSyncScope, statusFilter, setStatusFilter,
    eligibleGoals, eligibleRecipients, focusedPackets, handleDispatch, handleCompletePacket,
  };
}

type Props = {
  bus: ReturnType<typeof usePacketBus>;
  goals: Goal[];
  selectedNodeId: string;
  setSelectedNodeId: (id: string) => void;
  entityLabel: (party?: Schema['PacketParty'] | string) => string;
  focusPacketId?: string;
  hasMorePackets: boolean;
  onLoadMorePackets?: () => Promise<void>;
};

export function PacketBus({ bus, goals, selectedNodeId, setSelectedNodeId, entityLabel, focusPacketId, hasMorePackets, onLoadMorePackets }: Props) {
  const {
    toId, setToId, packetType, setPacketType, goalId, setGoalId, summary, setSummary, dispatchError, dispatching, answers, setAnswers, completingId,
    syncNotes, selectedNoteIds, setSelectedNoteIds, syncScope, setSyncScope, statusFilter, setStatusFilter,
    eligibleGoals, eligibleRecipients, focusedPackets, handleDispatch, handleCompletePacket,
  } = bus;
  const goalById = (id?: string | null) => goals.find((g) => g.id === id);
  return (
    <section className="home-card flex flex-col xl:col-span-5">
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <div className="flex items-start justify-between gap-2">
          <div>
            <h2 className="text-heading text-[var(--ink)]">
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
  );
}
