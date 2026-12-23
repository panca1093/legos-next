import { useState } from 'react';
import { Check, ExternalLink } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { useConnectors, type CatalogApp } from '../data/connectors';
import type { AgentProfile } from '../types/studio';
import { AppTile } from './ConnectorCatalog';
import { BTN, FOCUS } from './OnboardingV3';

type Step = 'sign-in' | 'agents' | 'tools';

/** The one steps component (G12 D62). `agent` is set from the agent drawer: that agent is preselected and the step reads "Allow this agent". */
export function ConnectorSteps({ app, agents, agent, onBack, onDone }: {
  app: CatalogApp;
  agents: AgentProfile[];
  agent?: AgentProfile;
  onBack: () => void;
  onDone: (agents: string[], tools: string[]) => void;
}) {
  const store = useConnectors();
  const signedIn = store.connected.includes(app.id) && !store.expired.includes(app.id);
  const needsSignIn = app.signIn !== 'none' && !signedIn;
  const [step, setStep] = useState<Step>(needsSignIn ? 'sign-in' : 'agents');
  const [waiting, setWaiting] = useState(false);
  const [key, setKey] = useState('');
  const [picked, setPicked] = useState<string[]>(agent ? [agent.id] : store.allowed[app.id] ?? []);
  const [tools, setTools] = useState<string[]>(app.tools);
  const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);
  const finish = () => {
    if (picked.length) store.allow(app.id, picked);
    onDone(picked, tools);
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-3">
        <AppTile name={app.name} />
        <div>
          <h3 className="text-heading font-semibold text-[var(--ink)]">{app.name}</h3>
          <p className="text-label text-[var(--ink-muted)]">{app.line}</p>
        </div>
      </div>

      {step === 'sign-in' ? (
        <div className="space-y-3">
          {app.signIn === 'oauth' ? (
            <>
              <p className="text-body text-[var(--ink)]">Sign in to {app.name} once for Studio. Your browser opens {app.name}'s page and returns here. Agents never see the token.</p>
              {waiting ? (
                <p role="status" className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-hover)] p-3 text-label text-[var(--ink-secondary)]">
                  Waiting for {app.name} in your browser… On a remote machine, paste the address you land on.
                </p>
              ) : null}
              <div className="flex items-center gap-2">
                <button type="button" className={BTN.accent} onClick={() => { setWaiting(true); setTimeout(() => { store.signIn(app.id); setStep('agents'); }, 900); }}>
                  <ExternalLink className="h-4 w-4" aria-hidden /> {store.expired.includes(app.id) ? 'Sign in again' : `Sign in with ${app.name}`}
                </button>
              </div>
            </>
          ) : (
            <>
              <label className="block space-y-1">
                <span className="text-label font-medium text-[var(--ink-secondary)]">{app.name} API key</span>
                <input
                  type="password"
                  value={key}
                  onChange={(e) => setKey(e.target.value)}
                  placeholder="Paste a key"
                  className={`w-full rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] px-3 py-2 text-body text-[var(--ink)] ${FOCUS}`}
                />
              </label>
              <p className="text-label text-[var(--ink-muted)]">Stored sealed in Studio; never handed to an agent.</p>
              <button type="button" className={BTN.accent} disabled={!key.trim()} onClick={() => { store.signIn(app.id); setStep('agents'); }}>Save key</button>
            </>
          )}
        </div>
      ) : null}

      {step === 'agents' ? (
        <fieldset className="space-y-2">
          <legend className="pb-1 text-body text-[var(--ink)]">
            {agent ? <>Allow {agent.name} to use {app.name}</> : <>Which agents can use {app.name}? <span className="text-[var(--ink-muted)]">Optional</span></>}
          </legend>
          {(agent ? [agent] : agents).map((a) => (
            <label key={a.id} className="flex cursor-pointer items-center justify-between gap-3 rounded-ds-md border border-[var(--border-subtle)] px-3 py-2">
              <span className="text-body text-[var(--ink)]">{a.name} <span className="text-label text-[var(--ink-muted)]">· {ENGINES[a.engine].name}</span></span>
              <input type="checkbox" checked={picked.includes(a.id)} onChange={() => setPicked(toggle(picked, a.id))} className="h-4 w-4 accent-[var(--accent-bright)]" />
            </label>
          ))}
        </fieldset>
      ) : null}

      {step === 'tools' ? (
        <fieldset className="space-y-2">
          <legend className="pb-1 text-body text-[var(--ink)]">Tools {agent?.name ?? 'agents'} may call</legend>
          <div className="flex flex-wrap gap-2">
            {app.tools.map((t) => (
              <button key={t} type="button" aria-pressed={tools.includes(t)} onClick={() => setTools(toggle(tools, t))}
                className={`rounded-ds-md border px-2 py-1 text-mono-sm ${tools.includes(t) ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)]'}`}>
                {t}
              </button>
            ))}
          </div>
        </fieldset>
      ) : null}

      <div className="flex items-center justify-between gap-2">
        <button type="button" className={BTN.ghost} onClick={onBack}>Back to apps</button>
        {step === 'agents' ? (
          <div className="flex gap-2">
            {picked.length ? <button type="button" className={BTN.quiet} onClick={() => setStep('tools')}>Choose tools</button> : null}
            <button type="button" className={BTN.accent} onClick={finish}><Check className="h-4 w-4" aria-hidden /> {agent ? `Allow ${agent.name}` : picked.length ? 'Done' : 'Skip for now'}</button>
          </div>
        ) : null}
        {step === 'tools' ? <button type="button" className={BTN.accent} onClick={() => setStep('agents')}>Done</button> : null}
      </div>
    </div>
  );
}
