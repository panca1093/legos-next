import { useEffect, useRef, useState } from 'react';
import { Code2 } from 'lucide-react';
import { Button, Icon } from 'virtual:legos-design-system';
import { errorText, type Client, type Schema } from '../lib/client';
import { isCustomAgent, isStarterEngine } from '../lib/conversations';

type Props = {
  api: Client;
  modelPath: string;
  engines: Schema['Engine'][];
  agents: Schema['Agent'][];
  activeEngine?: Schema['Engine'];
  activeAgent?: Schema['Agent'];
  busy: boolean;
  onSelectEngine: (engineId: string) => Promise<void>;
  onSelectAgent: (agentId: string) => Promise<void>;
  onOfferHandoff: (input: { engine_id: string; model_id?: string | null; title: string; brief: string }) => Promise<void>;
};

export function EngineModelPicker({
  api,
  modelPath,
  engines,
  agents,
  activeEngine,
  activeAgent,
  busy,
  onSelectEngine,
  onSelectAgent,
  onOfferHandoff,
}: Props) {
  const [open, setOpen] = useState(false);
  const [models, setModels] = useState<Schema['ChatModels']>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [switching, setSwitching] = useState(false);
  const [handoffOpen, setHandoffOpen] = useState(false);
  const [targetEngineId, setTargetEngineId] = useState('');
  const [targetModels, setTargetModels] = useState<Schema['ChatModels']>();
  const [targetModelId, setTargetModelId] = useState('');
  const [targetLoading, setTargetLoading] = useState(false);
  const [title, setTitle] = useState('');
  const [brief, setBrief] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  const readyEngines = engines.filter((engine) => engine.status === 'ready' && isStarterEngine(engine));
  const customAgents = agents.filter(isCustomAgent);

  useEffect(() => {
    setModels(undefined);
    setError('');
  }, [modelPath, activeEngine?.id, activeAgent?.id]);

  useEffect(() => {
    if (!open) return;
    function onPointer(event: MouseEvent) {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
        setHandoffOpen(false);
      }
    }
    function onKey(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        setOpen(false);
        setHandoffOpen(false);
        triggerRef.current?.focus();
      }
    }
    document.addEventListener('mousedown', onPointer);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onPointer);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  async function loadModels(modelId?: string) {
    setLoading(true);
    setError('');
    try {
      const { data } = await api.request<Schema['ChatModels']>(
        modelPath,
        modelId ? 'POST' : 'GET',
        modelId ? { model_id: modelId } : undefined,
      );
      setModels(data);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setLoading(false);
    }
  }

  async function loadTargetModels(engineId: string) {
    if (!engineId) {
      setTargetModels(undefined);
      setTargetModelId('');
      return;
    }
    setTargetLoading(true);
    setTargetModels(undefined);
    setTargetModelId('');
    try {
      const { data: agent } = await api.request<Schema['Agent']>(`/engines/${engineId}/agent`, 'POST', {});
      const { data } = await api.request<Schema['ChatModels']>(`/agents/${agent.id}/chat/model`, 'GET');
      setTargetModels(data);
      setTargetModelId(data.current_model_id || '');
    } catch {
      setTargetModels({ current_model_id: '', items: [] });
    } finally {
      setTargetLoading(false);
    }
  }

  function toggle() {
    const next = !open;
    setOpen(next);
    if (!next) {
      setHandoffOpen(false);
      return;
    }
    if (!busy && !models && !loading) {
      void loadModels();
    }
  }

  async function pickEngine(engineId: string) {
    if (busy || switching || (engineId === activeEngine?.id && (!activeAgent || !isCustomAgent(activeAgent)))) return;
    setSwitching(true);
    setError('');
    try {
      await onSelectEngine(engineId);
      setModels(undefined);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSwitching(false);
    }
  }

  async function pickAgent(agentId: string) {
    if (busy || switching || agentId === activeAgent?.id) return;
    setSwitching(true);
    setError('');
    try {
      await onSelectAgent(agentId);
      setModels(undefined);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSwitching(false);
    }
  }

  function openHandoffForm() {
    const other = readyEngines.find((engine) => engine.id !== activeEngine?.id) || readyEngines[0];
    const nextId = other?.id || '';
    setTargetEngineId(nextId);
    setTitle('');
    setBrief('');
    setError('');
    setHandoffOpen(true);
    if (nextId) void loadTargetModels(nextId);
  }

  async function submitHandoff() {
    if (!targetEngineId || !title.trim() || !brief.trim() || submitting) return;
    setSubmitting(true);
    setError('');
    try {
      await onOfferHandoff({
        engine_id: targetEngineId,
        model_id: targetModelId || null,
        title: title.trim(),
        brief: brief.trim(),
      });
      setHandoffOpen(false);
      setOpen(false);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSubmitting(false);
    }
  }

  const currentModelName = models?.items?.find((item) => item.id === models.current_model_id)?.name;
  const triggerLabel = currentModelName
    ? `${activeEngine?.name || 'Engine'} · ${currentModelName}`
    : activeEngine?.name || activeAgent?.name || 'Engine';
  const asksBeforeChange = activeEngine ? activeEngine.capabilities?.read_only_mode === false : false;

  return <div className="engine-picker" ref={rootRef}>
    <button
      ref={triggerRef}
      type="button"
      className="engine-picker-trigger"
      title="Change harness and model"
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={toggle}
    >
      <Code2 size={14} aria-hidden />
      <span>{triggerLabel}</span>
      {asksBeforeChange && <span className="engine-picker-badge">asks before every change</span>}
      <Icon name="chevronDown" size={13} />
    </button>
    {open && <div className="engine-picker-popover" role="dialog" aria-label="Engine and model">
      {!handoffOpen ? <>
        <div className="engine-picker-section">
          <div className="engine-picker-heading">Engine</div>
          {readyEngines.length ? <ul className="engine-picker-list" role="listbox" aria-label="Ready engines">
            {readyEngines.map((engine) => {
              const selected = engine.id === activeEngine?.id && (!activeAgent || !isCustomAgent(activeAgent));
              const askOnly = engine.capabilities?.read_only_mode === false;
              return <li key={engine.id}>
                <button
                  type="button"
                  role="option"
                  aria-selected={selected}
                  disabled={busy || switching}
                  className={`engine-picker-option${selected ? ' is-selected' : ''}`}
                  onClick={() => void pickEngine(engine.id)}
                >
                  <span className="engine-picker-option-main">
                    <span className="engine-picker-check">{selected && <Icon name="check" size={12} />}</span>
                    <span>{engine.name}</span>
                  </span>
                  {askOnly && <span className="engine-picker-note">asks before every change</span>}
                </button>
              </li>;
            })}
          </ul> : <p className="engine-picker-muted">No ready engines.</p>}
        </div>
        {customAgents.length > 0 && <div className="engine-picker-section">
          <div className="engine-picker-heading">Custom agents</div>
          <ul className="engine-picker-list">
            {customAgents.map((agent) => {
              const selected = agent.id === activeAgent?.id;
              return <li key={agent.id}>
                <button
                  type="button"
                  disabled={busy || switching}
                  className={`engine-picker-option${selected ? ' is-selected' : ''}`}
                  onClick={() => void pickAgent(agent.id)}
                >
                  <span className="engine-picker-option-main">
                    <span>{agent.name}</span>
                    {agent.role && <span className="engine-picker-note">{agent.role}</span>}
                  </span>
                </button>
              </li>;
            })}
          </ul>
        </div>}
        <div className="engine-picker-section">
          <div className="engine-picker-heading">Model</div>
          {busy ? <p className="engine-picker-muted">Wait for the current turn to finish.</p>
            : loading ? <p className="engine-picker-muted" role="status">Loading models…</p>
              : error ? <div className="engine-picker-error">
                <p role="alert" className="form-error">{error}</p>
                <Button variant="quiet" size="sm" onClick={() => void loadModels()}>Retry</Button>
              </div>
                : models?.items?.length ? <select
                  aria-label="Engine model"
                  className="engine-picker-select"
                  value={models.current_model_id || ''}
                  onChange={(event) => void loadModels(event.target.value)}
                >
                  {models.items.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
                </select>
                  : <p className="engine-picker-muted" data-testid="model-default-only">Default</p>}
        </div>
        {readyEngines.length > 0 && <div className="engine-picker-footer">
          <Button variant="quiet" size="sm" onClick={openHandoffForm}>
            <Icon name="arrowRight" size={13} /> Hand off work
          </Button>
        </div>}
      </> : <div className="engine-picker-handoff">
        <div className="engine-picker-heading">Offer handoff</div>
        <label className="engine-picker-field">
          <span>Target engine</span>
          <select
            aria-label="Target engine"
            className="engine-picker-select"
            value={targetEngineId}
            onChange={(event) => {
              setTargetEngineId(event.target.value);
              void loadTargetModels(event.target.value);
            }}
          >
            {readyEngines.map((engine) => <option key={engine.id} value={engine.id}>
              {engine.name}{engine.capabilities?.read_only_mode === false ? ' (asks before every change)' : ''}
            </option>)}
          </select>
        </label>
        <label className="engine-picker-field">
          <span>Model</span>
          {targetLoading ? <span className="engine-picker-muted">Loading models…</span>
            : targetModels?.items?.length ? <select
              aria-label="Target model"
              className="engine-picker-select"
              value={targetModelId}
              onChange={(event) => setTargetModelId(event.target.value)}
            >
              {targetModels.items.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}
            </select>
              : <span className="engine-picker-muted">Default</span>}
        </label>
        <label className="engine-picker-field">
          <span>Title</span>
          <input
            data-ds-raw="inline picker field"
            type="text"
            className="engine-picker-input"
            value={title}
            maxLength={200}
            placeholder="Short task title"
            onChange={(event) => setTitle(event.target.value)}
          />
        </label>
        <label className="engine-picker-field">
          <span>Brief</span>
          <textarea
            data-ds-raw="multiline"
            className="engine-picker-textarea"
            rows={3}
            value={brief}
            maxLength={8000}
            placeholder="What should the other engine do?"
            onChange={(event) => setBrief(event.target.value)}
          />
        </label>
        {error && <p role="alert" className="form-error">{error}</p>}
        <div className="engine-picker-actions">
          <Button variant="quiet" size="sm" disabled={submitting} onClick={() => setHandoffOpen(false)}>Back</Button>
          <span className="flex-1" />
          <Button
            variant="accent"
            size="sm"
            disabled={submitting || !targetEngineId || !title.trim() || !brief.trim()}
            onClick={() => void submitHandoff()}
          >
            Offer handoff
          </Button>
        </div>
      </div>}
    </div>}
  </div>;
}
