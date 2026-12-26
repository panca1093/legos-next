import { useEffect, useMemo, useState } from 'react';
import { Button } from 'virtual:legos-design-system';
import { type AgentSettingsTarget } from './AgentSettings';
import { AgentIcon } from './AgentIcon';
import { Client, errorText, type Page, type Schema } from '../../lib/client';
import type { Goal } from '../../lib/goals';
import { OrgChart } from './OrgChart';
import { PacketBus, usePacketBus } from './PacketBus';
import { AgentRoster } from './AgentRoster';
import { AgentDrawer, useAgentDrawer } from './AgentDrawer';
import { type Agent, type AgentStats, type Engine, type Space, type Packet } from './agentDisplay';

interface AgentsViewProps {
  onBackToSettings?: () => void;
  api: Client;
  agents: Agent[];
  engines: Engine[];
  spaces: Space[];
  goals: Goal[];
  packets: Packet[];
  hasMorePackets?: boolean;
  focusPacketId?: string;
  onClearFocusPacket?: () => void;
  refresh: number;
  onOpenAgent: (agent: Agent, target?: AgentSettingsTarget, archived?: boolean, trigger?: HTMLElement) => void;
  organizationAgent?: Agent;
  onOrganizationHandled?: () => void;
  onReload: () => Promise<void>;
  onPacketsChanged: (updated?: Packet) => Promise<void>;
  onLoadMorePackets?: () => Promise<void>;
}

export function AgentsView({
  onBackToSettings,
  api,
  agents,
  engines,
  spaces,
  goals,
  packets,
  hasMorePackets = false,
  focusPacketId,
  onClearFocusPacket,
  refresh,
  onOpenAgent,
  organizationAgent,
  onOrganizationHandled,
  onReload,
  onPacketsChanged,
  onLoadMorePackets,
}: AgentsViewProps) {
  const [subView, setSubView] = useState<'org' | 'roster' | 'archived'>('org');
  const [selectedNodeId, setSelectedNodeId] = useState<string>('all');
  const [archived, setArchived] = useState<Agent[]>();
  const [archiveError, setArchiveError] = useState('');
  const [archiveAttempt, setArchiveAttempt] = useState(0);
  const [statsById, setStatsById] = useState<Record<string, AgentStats>>({});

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

  const agentById = (id?: string | null) => agents.find((a) => a.id === id);
  const entityLabel = (party?: Schema['PacketParty'] | string) => {
    if (!party) return 'Unknown';
    if (typeof party === 'string') {
      if (party === 'human') return 'You (Board)';
      return agentById(party)?.name || party;
    }
    if (party.kind === 'human') return 'You (Board)';
    return agentById(party.agent_id)?.name || party.agent_id || 'Agent';
  };

  // Build org tree rooted at 'human' (plus any orphans whose manager isn't in the list).
  const topTierAgents = useMemo(() => {
    const ids = new Set(agents.map((a) => a.id));
    return agents.filter(
      (a) => !a.reports_to || a.reports_to === 'human' || !ids.has(a.reports_to)
    );
  }, [agents]);
  const drawer = useAgentDrawer({ api, agents, engines, spaces, topTierAgents, organizationAgent, onOrganizationHandled, onReload });
  const { editing, openNewDrawer } = drawer;
  const bus = usePacketBus({ api, agents, goals, packets, selectedNodeId, onClearFocusPacket, onPacketsChanged });

  useEffect(() => {
    if (subView !== 'archived') return;
    let active = true;
    setArchiveError('');
    api.request<Page<Agent>>('/agents?archived=true').then(({ data }) => {
      if (active) setArchived(data.items ?? []);
    }).catch((err) => { if (active) setArchiveError(errorText(err)); });
    return () => { active = false; };
  }, [api, archiveAttempt, refresh, subView]);

  return (
    <main className="home-dashboard relative flex-1 overflow-y-auto bg-[var(--canvas)] px-6 py-5">
      <div className="home-content">
        {onBackToSettings && <Button variant="ghost" icon="arrowLeft" onClick={onBackToSettings}>Back to Settings</Button>}
        <header className="home-header">
          <div className="home-header-title">
            <h1>Org chart &amp; structured A2A</h1>
            <p className="home-subtitle">
              Explicit reporting hierarchy, hard budget caps, and typed agent-to-agent handoffs—no chaotic group chats.
            </p>
          </div>

          <div className="home-actions">
            <div role="tablist" aria-label="Agents view mode" className="lx-seg">
              <button type="button" role="tab" data-ds-raw="tab with aria-selected" aria-selected={subView === 'org'} onClick={() => setSubView('org')}>
                Org chart &amp; A2A
              </button>
              <button type="button" role="tab" data-ds-raw="tab with aria-selected" aria-selected={subView === 'roster'} onClick={() => setSubView('roster')}>
                Agent roster ({agents.length})
              </button>
              <button type="button" role="tab" data-ds-raw="tab with aria-selected" aria-selected={subView === 'archived'} onClick={() => setSubView('archived')}>
                Archived
              </button>
            </div>
            <Button variant="primary" icon="plus" onClick={openNewDrawer}>Hire agent</Button>
          </div>
        </header>

        {/* SUBVIEW 1: ORG CHART & A2A PROTOCOL */}
        {subView === 'archived' ? (
          <div className="space-y-3" aria-label="Archived agents">
            {archiveError ? <div role="alert" className="space-y-2 text-label text-[var(--danger)]">
              <p>{archiveError}</p><Button variant="quiet" size="sm" onClick={() => setArchiveAttempt((count) => count + 1)}>Retry</Button>
            </div> : archived ? archived.length ? archived.map((agent) => <div key={agent.id}
              className="home-card flex items-center justify-between gap-3">
              <div className="flex items-center gap-3"><AgentIcon agent={agent} size="sm" />
                <span className="text-body text-[var(--ink)]">{agent.name}</span></div>
              <Button variant="quiet" onClick={(event?: React.MouseEvent<HTMLButtonElement>) => onOpenAgent(agent, 'overview', true, event?.currentTarget)}>Open {agent.name}</Button>
            </div>) : <p className="text-label text-[var(--ink-muted)]">No archived agents</p>
              : <p role="status" className="text-label text-[var(--ink-muted)]">Loading archived agents…</p>}
          </div>
        ) : subView === 'org' ? (
          <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
            <OrgChart agents={agents} engines={engines} topTierAgents={topTierAgents} packets={packets}
              selectedNodeId={selectedNodeId} setSelectedNodeId={setSelectedNodeId} onOpenAgent={onOpenAgent} />

            <PacketBus bus={bus} goals={goals} selectedNodeId={selectedNodeId} setSelectedNodeId={setSelectedNodeId} entityLabel={entityLabel}
              focusPacketId={focusPacketId} hasMorePackets={hasMorePackets} onLoadMorePackets={onLoadMorePackets} />
          </div>
        ) : (
          /* SUBVIEW 2: FULL AGENT ROSTER */
          <AgentRoster agents={agents} engines={engines} statsById={statsById} entityLabel={entityLabel} onOpenAgent={onOpenAgent} openNewDrawer={openNewDrawer} />
        )}
      </div>

      {/* Slide-over Hire / Edit Agent Drawer */}
      {editing ? <AgentDrawer drawer={{ ...drawer, editing }} api={api} agents={agents} spaces={spaces} /> : null}
    </main>
  );
}
