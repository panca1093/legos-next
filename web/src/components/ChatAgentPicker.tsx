import { useState } from 'react';
import { AgentPicker } from 'virtual:legos-design-system';
import { AgentIcon } from './AgentIcon';
import { errorText, type Client, type Schema } from '../lib/client';
import { agentDisplayName, isVisibleAgent } from '../lib/conversations';

/** Teammates, plus whoever is already in the space or chat; engine agents only when there is no one else. */
export function leadOptions(agents: Schema['Agent'][], value: string, spaceAgentIds: string[] = []) {
  const able = agents.filter((agent) => agent.id && !agent.archived && agent.can_lead !== false);
  const team = able.filter((agent) => isVisibleAgent(agent) || agent.id === value || spaceAgentIds.includes(agent.id || ''));
  return team.length ? team : able;
}

export function ChatAgentPicker({ api, agents, engines, value, modelPath, spaceName, spaceAgentIds, busy, disabled, model, onModel, onChange }: {
  api: Client; agents: Schema['Agent'][]; engines: Schema['Engine'][]; value: string; modelPath: string;
  spaceName?: string; spaceAgentIds?: string[]; busy?: boolean; disabled?: boolean;
  /** Given before a session exists: the choice is held by the caller instead of saved. */
  model?: string; onModel?: (modelId: string) => void;
  onChange: (agentId: string) => void | Promise<void>;
}) {
  const [loaded, setLoaded] = useState<{ path: string; models?: Schema['ChatModels']; error?: string }>();
  const state = loaded?.path === modelPath ? loaded : undefined;
  const [switching, setSwitching] = useState(false);
  const [switchError, setSwitchError] = useState('');

  async function request(modelId?: string) {
    setLoaded((current) => current?.path === modelPath ? { ...current, error: undefined } : { path: modelPath });
    try {
      const { data } = await api.request<Schema['ChatModels']>(modelPath, modelId ? 'POST' : 'GET', modelId ? { model_id: modelId } : undefined);
      setLoaded({ path: modelPath, models: data });
    } catch (error) {
      setLoaded((current) => ({ path: modelPath, models: current?.models, error: errorText(error) }));
    }
  }

  async function pick(agentId: string) {
    setSwitching(true);
    setSwitchError('');
    try { await onChange(agentId); }
    catch (error) { setSwitchError(errorText(error)); }
    finally { setSwitching(false); }
  }

  const models = state?.models;
  const modelId = model || models?.current_model_id || '';
  const engineOf = (agent?: Schema['Agent']) => engines.find((engine) => engine.id === agent?.engine_id);
  return <>
    <AgentPicker value={value} spaceName={spaceName} disabled={disabled || busy || switching}
      agents={leadOptions(agents, value, spaceAgentIds).map((agent) => ({
        id: agent.id || '',
        name: agentDisplayName(agent, engines) || '',
        note: [agent.role, engineOf(agent)?.name, engineOf(agent)?.capabilities?.read_only_mode === false && 'asks before every change'].filter(Boolean).join(' · '),
        avatar: <AgentIcon agent={agent} size="sm" showTooltip={false} />,
        outside: !!spaceName && !spaceAgentIds?.includes(agent.id || ''),
      }))}
      detail={models?.items?.find((item) => item.id === modelId)?.name || engineOf(agents.find((agent) => agent.id === value))?.name}
      models={models?.items?.flatMap((item) => item.id ? [{ id: item.id, name: item.name || item.id }] : [])}
      model={modelId}
      modelNote={busy ? 'Wait for the current turn to finish.' : state?.error || (models ? 'Default' : 'Loading models…')}
      onOpen={() => { if (!busy && value && !models) void request(); }}
      onModel={(id) => { if (onModel) onModel(id); else void request(id); }}
      onChange={(id) => void pick(id)} />
    {(switchError || (state?.error && models)) && <p role="alert" className="form-error">{switchError || state?.error}</p>}
  </>;
}
