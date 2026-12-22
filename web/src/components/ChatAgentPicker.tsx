import { useState } from 'react';
import { AgentPicker } from 'virtual:legos-design-system';
import { AgentIcon } from './AgentIcon';
import { errorText, type Schema } from '../lib/client';
import { agentDisplayName, isVisibleAgent } from '../lib/conversations';

/** Teammates, plus whoever is already in the space or chat; engine agents only when there is no one else. */
export function leadOptions(agents: Schema['Agent'][], value: string, spaceAgentIds: string[] = []) {
  const able = agents.filter((agent) => agent.id && !agent.archived && agent.can_lead !== false);
  const team = able.filter((agent) => isVisibleAgent(agent) || agent.id === value || spaceAgentIds.includes(agent.id || ''));
  return team.length ? team : able;
}

export function ChatAgentPicker({ agents, engines, value, spaceName, spaceAgentIds, busy, disabled, onChange }: {
  agents: Schema['Agent'][]; engines: Schema['Engine'][]; value: string;
  spaceName?: string; spaceAgentIds?: string[]; busy?: boolean; disabled?: boolean;
  onChange: (agentId: string) => void | Promise<void>;
}) {
  const [switching, setSwitching] = useState(false);
  const [error, setError] = useState('');

  async function pick(agentId: string) {
    setSwitching(true);
    setError('');
    try { await onChange(agentId); }
    catch (failure) { setError(errorText(failure)); }
    finally { setSwitching(false); }
  }

  return <>
    <AgentPicker value={value} spaceName={spaceName} disabled={disabled || busy || switching}
      agents={leadOptions(agents, value, spaceAgentIds).map((agent) => ({
        id: agent.id || '',
        name: agentDisplayName(agent, engines) || '',
        avatar: <AgentIcon agent={agent} size="xs" showTooltip={false} />,
        outside: !!spaceName && !spaceAgentIds?.includes(agent.id || ''),
      }))}
      onChange={(id) => void pick(id)} />
    {error && <p role="alert" className="form-error">{error}</p>}
  </>;
}
