import { useEffect, useRef, useState } from 'react';
import { getCurrent, onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { isTauri } from '@tauri-apps/api/core';
import { ArrowRight, Blocks, CircleCheck, Loader2 } from 'lucide-react';
import { Client, daemonUrl, errorText, savePairing, type Page, type Pairing, type Schema } from '../lib/client';

type Props = { initial: Pairing | null; onFinish: (pairing: Pairing, agentId?: string) => void };
type Created<T> = T & { id: string };
const steps = ['Pair your daemon', 'Create a space', 'Name your agent', 'Test the engine', 'Start chatting'];

export function Onboarding({ initial, onFinish }: Props) {
  const [pairing, setPairing] = useState(initial);
  const [step, setStep] = useState(initial ? 1 : 0);
  const [address, setAddress] = useState(initial?.origin || 'http://127.0.0.1:7420');
  const [code, setCode] = useState('');
  const [spaceName, setSpaceName] = useState('My first space');
  const [repo, setRepo] = useState('');
  const [spaceId, setSpaceId] = useState('');
  const [agentName, setAgentName] = useState('Rhea');
  const [agentId, setAgentId] = useState('');
  const [engines, setEngines] = useState<Schema['Engine'][]>([]);
  const [engineId, setEngineId] = useState('');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const heading = useRef<HTMLHeadingElement>(null);

  useEffect(() => heading.current?.focus(), [step]);
  useEffect(() => {
    if (!isTauri() || initial) return;
    let alive = true;
    const accept = (urls: string[]) => {
      if (!alive) return;
      for (const text of urls) {
        try {
          const link = new URL(text);
          if (link.protocol !== 'legos:' || link.hostname !== 'pair') continue;
          setAddress(daemonUrl(link.searchParams.get('node') || ''));
          setCode((link.searchParams.get('code') || '').toUpperCase().slice(0, 6));
        } catch (error) { setError(errorText(error)); }
      }
    };
    void getCurrent().then((urls) => { if (urls) accept(urls); }).catch(() => undefined);
    const unlisten = onOpenUrl(accept);
    return () => { alive = false; void unlisten.then((stop) => stop()).catch(() => undefined); };
  }, [initial]);

  async function advance(event: React.FormEvent) {
    event.preventDefault();
    setError('');
    setPending(true);
    try {
      if (step === 0) {
        const origin = daemonUrl(address);
        const { data } = await new Client(origin).request<{ device: Created<Schema['Device']>; token: string }>('/pair', 'POST',
          { code, device_name: 'Legos Studio', platform: navigator.userAgent.includes('Windows') ? 'windows' : 'macos' });
        const credentials = { origin, token: data.token, deviceId: data.device.id };
        setPairing(credentials);
        await savePairing(credentials);
        setStep(1);
        return;
      }
      if (!pairing) throw new Error('Pair a daemon first');
      const api = new Client(pairing.origin, pairing.token);
      if (step === 1) {
        let id = spaceId;
        if (!id) {
          const { data } = await api.request<Created<Schema['Space']>>('/spaces', 'POST', { name: spaceName.trim() });
          id = data.id;
          setSpaceId(id);
        }
        if (repo.trim()) {
          const path = repo.trim();
          await api.request(`/spaces/${id}/sources`, 'POST', { kind: 'repo', name: path.split('/').filter(Boolean).at(-1), path });
        }
        setStep(2);
      } else if (step === 2) {
        const { data } = await api.request<Page<Schema['Engine']>>('/engines');
        const installed = data.items?.filter((engine) => engine.installed && engine.capabilities?.read_only_mode) || [];
        if (!installed.length) throw new Error('Install Claude or Codex ACP on the daemon, then retry');
        setEngines(installed);
        setEngineId(installed[0].id || '');
        setStep(3);
      } else if (step === 3) {
        let id = agentId;
        if (!id) {
          const { data } = await api.request<Created<Schema['Agent']>>('/agents', 'POST',
            { name: agentName.trim(), role: 'lead', title: 'Lead agent', engine_id: engineId, space_ids: [spaceId], can_lead: true });
          id = data.id;
          setAgentId(id);
        }
        const current = await api.request<Schema['Agent']>(`/agents/${id}`);
        if (current.data.engine_id !== engineId) {
          if (!current.etag) throw new Error('The daemon did not return an agent version');
          await api.request(`/agents/${id}`, 'PATCH', { engine_id: engineId }, { 'If-Match': current.etag });
        }
        await api.request(`/engines/${engineId}/test`, 'POST', { agent_id: id, space_id: spaceId });
        setStep(4);
      } else {
        onFinish(pairing, agentId);
      }
    } catch (error) {
      setError(errorText(error));
    } finally {
      setPending(false);
    }
  }

  return (
    <main className="onboarding">
      <section className="onboarding-aside">
        <div className="flex items-center gap-2 font-semibold"><Blocks aria-hidden size={20} /> Legos Studio</div>
        <ol className="space-y-4">
          {steps.map((label, index) => (
            <li key={label} aria-current={index === step ? 'step' : undefined} className="flex items-center gap-3">
              {index < step ? <CircleCheck aria-hidden size={16} /> : <span className="step-marker" aria-hidden>{index + 1}</span>}
              {label}
            </li>
          ))}
        </ol>
      </section>
      <form className="onboarding-form" onSubmit={advance}>
        <h1 ref={heading} tabIndex={-1}>{steps[step]}</h1>
        {step === 0 && <>
          <p>Run <code>factory init</code> and <code>factory serve</code> on your node. Enter the pairing code printed by <code>factory init</code>, or open its pairing link.</p>
          <label>Daemon URL<input value={address} onChange={(event) => setAddress(event.target.value)} required /></label>
          <label>Pairing code<input className="font-mono uppercase" value={code} onChange={(event) => setCode(event.target.value.toUpperCase())} minLength={6} maxLength={6} autoComplete="off" required /></label>
        </>}
        {step === 1 && <>
          <label>Space name<input value={spaceName} maxLength={64} onChange={(event) => setSpaceName(event.target.value)} required readOnly={!!spaceId} /></label>
          <label>Repository path <span className="text-[var(--muted)]">optional</span><input value={repo} onChange={(event) => setRepo(event.target.value)} placeholder="~/projects/my-repo" /></label>
        </>}
        {step === 2 && <label>Agent name<input value={agentName} maxLength={32} onChange={(event) => setAgentName(event.target.value)} required /></label>}
        {step === 3 && <label>Engine<select value={engineId} onChange={(event) => setEngineId(event.target.value)} required>
          {engines.map((engine) => <option value={engine.id} key={engine.id}>{engine.name}</option>)}
        </select></label>}
        {step === 4 && <p>{agentName} is ready in {spaceName}.</p>}
        {error && <p role="alert" className="form-error">{error}</p>}
        <button className="primary-button self-start" type="submit" disabled={pending}>
          {pending ? <Loader2 size={16} className="animate-spin" aria-hidden /> : <ArrowRight size={16} aria-hidden />}
          {['Pair device', 'Create space', 'Choose engine', error ? 'Retry engine test' : 'Test engine', 'Open agent chat'][step]}
        </button>
      </form>
    </main>
  );
}
