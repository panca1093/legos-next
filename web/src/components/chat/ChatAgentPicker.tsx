import { useEffect, useState } from 'react';
import { AgentPicker, EffortPicker } from 'virtual:legos-design-system';
import { AgentIcon } from '../agents/AgentIcon';
import { ApiError, errorText, type Client, type Schema } from '../../lib/client';
import { agentDisplayName, isVisibleAgent } from '../../lib/conversations';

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

/** Levels come from the engine, which is only asked once the control is opened. */
export function ChatEffortPicker({ api, modelPath, value, disabled, onPick }: {
  api: Client; modelPath: string; disabled?: boolean;
  /** The saved level, shown until the engine is asked. With `onPick` there is no session yet, and the caller holds the choice. */
  value?: string; onPick?: (effortId: string) => void;
}) {
  const [models, setModels] = useState<Schema['ChatModels']>();
  const [error, setError] = useState('');
  const [refused, setRefused] = useState(0);

  async function request(effortId?: string) {
    try {
      const { data } = await api.request<Schema['ChatModels']>(modelPath, effortId ? 'POST' : 'GET', effortId ? { effort_id: effortId } : undefined);
      setError('');
      setModels(data);
    } catch (failure) {
      setError(errorText(failure));
      // Other 409s, such as a removed worktree, do not pass by waiting.
      if (!effortId && failure instanceof ApiError && failure.message === 'A turn is already running in this chat') setRefused((times) => times + 1);
    }
  }

  // The engine refuses while a turn runs: ask until it answers.
  useEffect(() => {
    if (!refused) return;
    const retry = setTimeout(() => void request(), 1000);
    return () => clearTimeout(retry);
  }, [refused]);

  return <>
    <EffortPicker disabled={disabled} note={error || undefined}
      options={models && (models.efforts || []).flatMap((item) => item.id ? [{ id: item.id, name: item.name || item.id }] : [])}
      value={onPick ? value || models?.current_effort_id : models?.current_effort_id || value}
      onOpen={() => void request()}
      onChange={(id) => { if (onPick) onPick(id); else void request(id); }} />
    {error && models && <p role="alert" className="form-error">{error}</p>}
  </>;
}
