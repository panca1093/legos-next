import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { getCurrent, onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { isTauri } from '@tauri-apps/api/core';
import { AgentCharacter, Button, Field, Segmented } from 'virtual:legos-design-system';
import { Check, Loader2, Server } from 'lucide-react';
import { defaultNodeOrigin } from '../../lib/pwa';
import { Client, daemonUrl, errorText, LocalTokenError, pairByApproval, pairLocal, pairNode, savePairing, type PairedNode, type Pairing } from '../../lib/client';
import { SetupFrame } from './SetupFrame';
import { characters } from '../agents/AgentIcon';
import { FirstAgent } from './FirstAgent';
import { NodeSwitcher } from '../app/StatusBar';

type Props = {
  dark: boolean;
  onToggleDark: () => void;
  initial: PairedNode | null;
  onPaired: () => void;
  nodes?: PairedNode[];
  onSwitchNode?: (nodeId: string) => void;
  onAddNode?: (node: PairedNode) => Promise<void>;
  onFinish: (pairing: Pairing, agentId?: string) => void | Promise<void>;
};

const LOCAL = 'http://127.0.0.1:7420';

const kicker = 'font-mono text-[length:var(--type-overline-size)] leading-[var(--type-overline-line)] font-semibold uppercase tracking-wider text-[var(--accent)]';
const heading = 'font-display text-[length:var(--type-display-size)] font-semibold leading-[var(--type-display-line)] tracking-tight focus-visible:outline-none!';
const lead = 'text-[length:var(--type-body-size)] leading-[var(--type-body-line)] text-[var(--ink-secondary)]';

export function Onboarding({ dark, onToggleDark, initial, onPaired, nodes, onSwitchNode, onAddNode, onFinish }: Props) {
  const desktop = isTauri();
  const [step, setStep] = useState(0);
  const [where, setWhere] = useState<'local' | 'remote'>('local');
  const [probe, setProbe] = useState<'checking' | 'found' | 'missing'>('checking');
  const [daemonVersion, setDaemonVersion] = useState('');
  const [probeTick, setProbeTick] = useState(0);
  const [address, setAddress] = useState(initial?.origin || defaultNodeOrigin() || 'http://127.0.0.1:7420');
  const [code, setCode] = useState<string[]>(Array(6).fill(''));
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [approval, setApproval] = useState<{ code: string } | null>(null);
  const approvalAbort = useRef<AbortController | undefined>(undefined);
  const codeRefs = useRef<(HTMLInputElement | null)[]>([]);

  useEffect(() => headingRef.current?.focus(), [step]);

  useEffect(() => {
    if (step !== 1 || where !== 'local') return;
    let alive = true;
    setProbe('checking');
    new Client(LOCAL).request<{ status: string; version: string }>('/health')
      .then((res) => {
        if (!alive) return;
        setDaemonVersion(res.data.version || '');
        setProbe('found');
      })
      .catch(() => { if (alive) setProbe('missing'); });
    return () => { alive = false; };
  }, [step, where, probeTick]);

  useEffect(() => {
    if (!isTauri() || initial) return;
    let alive = true;
    const accept = (urls: string[]) => {
      if (!alive) return;
      for (const text of urls) {
        try {
          const link = new URL(text);
          if (link.protocol !== 'legos:' || link.hostname !== 'pair') continue;
          setWhere('remote');
          setAddress(daemonUrl(link.searchParams.get('node') || ''));
          setCode((link.searchParams.get('code') || '').toUpperCase().padEnd(6, ' ').slice(0, 6).split('').map((c) => c.trim()));
          setStep(1);
        } catch (err) { setError(errorText(err)); }
      }
    };
    void getCurrent().then((urls) => { if (urls) accept(urls); }).catch(() => undefined);
    const unlisten = onOpenUrl(accept);
    return () => { alive = false; void unlisten.then((stop) => stop()).catch(() => undefined); };
  }, [initial]);

  const codeFull = code.every(Boolean);
  const localDesktop = desktop && (step === 0 || where === 'local');
  const canContinue = !approval && (where === 'local' ? probe === 'found' : Boolean(address.trim())) && (localDesktop || codeFull);

  function typeCode(i: number, value: string) {
    const chars = value.toUpperCase().replace(/[^A-Z0-9]/g, '');
    if (!chars) { setCode((c) => c.map((x, j) => (j === i ? '' : x))); return; }
    setCode((c) => c.map((x, j) => (j >= i && j < i + chars.length ? chars[j - i] : x)));
    codeRefs.current[Math.min(i + chars.length, 5)]?.focus();
  }

  useEffect(() => () => approvalAbort.current?.abort(), []);

  const autoConnected = useRef(false);
  useEffect(() => {
    if (!desktop || initial || autoConnected.current) return;
    autoConnected.current = true;
    void next();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function askExistingDevice() {
    approvalAbort.current?.abort();
    const abort = new AbortController();
    approvalAbort.current = abort;
    setError('');
    setApproval({ code: '' });
    try {
      const credentials = await pairByApproval(where === 'local' ? LOCAL : address, (value) => setApproval({ code: value }), abort.signal);
      setApproval(null);
      await finishPairing(credentials);
    } catch (err) {
      if (abort.signal.aborted) return;
      setApproval(null);
      setError(errorText(err));
    }
  }

  async function finishPairing(credentials: PairedNode) {
    await savePairing(credentials);
    onPaired();
  }

  async function connectLocal() {
    try {
      return await pairLocal(LOCAL);
    } catch (err) {
      if (!(err instanceof LocalTokenError)) throw err;
      await new Promise((resolve) => window.setTimeout(resolve, 800));
      return pairLocal(LOCAL);
    }
  }

  async function next() {
    setError('');
    setPending(true);
    try {
      const credentials = localDesktop ? await connectLocal() : await pairNode(where === 'local' ? LOCAL : address, code.join(''));
      await finishPairing(credentials);
    } catch (err) {
      if (localDesktop) {
        setStep(0);
        setError(err instanceof LocalTokenError ? 'Still waiting for local credentials. Try again or restart Legos Studio.' : 'Could not connect to Legos on this Mac. Try again or restart Legos Studio.');
      } else setError(errorText(err));
    } finally {
      setPending(false);
    }
  }

  if (initial) {
    return (
      <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 flex flex-col bg-[var(--canvas)] text-[var(--ink)]">
        <FirstAgent pairing={initial} dark={dark} onToggleDark={onToggleDark} onFinish={onFinish} />
        {nodes && nodes.length > 1 && onSwitchNode && onAddNode && (
          <footer role="contentinfo" aria-label="Status bar" className="status-bar">
            <NodeSwitcher
              nodes={nodes}
              activeNode={initial}
              onSwitchNode={onSwitchNode}
              onAddNode={onAddNode}
            />
          </footer>
        )}
      </div>
    );
  }

  function openPairing(location: 'local' | 'remote') {
    setError('');
    setWhere(location);
    setCode(Array(6).fill(''));
    setStep(1);
  }

  let body: ReactNode;
  if (step === 0 && desktop) {
    body = (
      <>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Setting up on this Mac</h1>
        <p className={lead}>Legos runs on this Mac using your local sign-ins.</p>
        {(pending || !error) && <Loader2 className="h-5 w-5 animate-spin text-[var(--accent)]" aria-label="Connecting" />}
        {!pending && error && <div className="flex flex-col items-center gap-3">
          <Button size="lg" variant="accent" trailing="arrowRight" onClick={() => void next()}>Try again</Button>
          <button type="button" className="text-body text-[var(--accent)] underline underline-offset-2" onClick={() => openPairing('remote')}>Connect to a remote server</button>
        </div>}
      </>
    );
  } else if (step === 0) {
    body = (
      <>
        <p className={kicker}>Welcome to Legos Studio</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Hand off the work. Keep the decisions.</h1>
        <p className={lead}>Start with one teammate. Talk through a rough idea, challenge a plan, or give them a task to run.</p>
        <div className="mt-3 flex flex-col items-center gap-3">
          <Button size="lg" variant="accent" trailing="arrowRight" onClick={() => openPairing('local')}>Get started</Button>
          <p className="text-body-sm text-[var(--ink-muted)]">Pair this browser with a computer running Legos.</p>
          <button type="button" className="text-body text-[var(--accent)] underline underline-offset-2" onClick={() => openPairing('remote')}>I have a pairing code</button>
        </div>
      </>
    );
  } else {
    body = (
      <>
        <p className={kicker}>Connect to Legos</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Where should agents run?</h1>
        <p className={lead}>Choose the computer that holds your work and engine accounts.</p>
        <fieldset disabled={pending || !!approval} className="min-w-0">
          <Segmented label="Daemon location" value={where} onChange={(value) => openPairing(value === 'remote' ? 'remote' : 'local')} options={[{ value: 'local', label: 'This Mac' }, { value: 'remote', label: 'Remote server' }]} />
        </fieldset>
        <div className="w-full space-y-4 text-left">
          {where === 'local' ? (
            <div className="flex items-center gap-3 rounded-ds-lg border border-[var(--border-subtle)] p-3">
              <Server className="h-5 w-5 text-[var(--ink-muted)]" />
              <div className="min-w-0 flex-1">
                <div className="text-[length:var(--type-body-sm-size)] font-semibold text-[var(--ink)]">legos daemon</div>
                <div className="font-mono text-[length:var(--type-mono-sm-size)] text-[var(--ink-muted)]">
                  {probe === 'checking' ? 'Looking on 127.0.0.1:7420…'
                    : probe === 'found' ? `127.0.0.1:7420${daemonVersion ? ` · v${daemonVersion}` : ''}`
                      : 'Not running. Run studio serve.'}
                </div>
              </div>
              {probe === 'found' ? <span className="flex items-center gap-1 text-[length:var(--type-label-size)] font-medium text-[var(--ok)]"><Check className="h-3.5 w-3.5" /> Running</span>
                : probe === 'checking' ? <span className="flex items-center gap-1 text-[length:var(--type-label-size)] text-[var(--accent)]"><Loader2 className="h-3.5 w-3.5 animate-spin" /> Checking</span>
                  : <button type="button" onClick={() => setProbeTick((n) => n + 1)} className="inline-flex items-center gap-1 text-[length:var(--type-label-size)] font-medium text-[var(--warn)] hover:underline">Not found · Retry</button>}
            </div>
          ) : (
            <fieldset disabled={pending || !!approval}><Field label="Server address" mono value={address} onChange={(e) => setAddress(e.target.value)} /></fieldset>
          )}
          {!localDesktop && <div>
            <p className="mb-2 text-label font-medium text-[var(--ink-secondary)]">Pairing code</p>
            <div className="flex gap-2">
              {code.map((c, i) => (
                <input data-ds-raw="ref and onKeyDown" key={i} ref={(el) => { codeRefs.current[i] = el; }} disabled={pending || !!approval} value={c} maxLength={6} autoComplete="off" spellCheck={false}
                  aria-label={`Code character ${i + 1}`} onChange={(e) => typeCode(i, e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Backspace' && !code[i]) codeRefs.current[i - 1]?.focus(); }}
                  className="h-11 min-w-0 w-10 rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] text-center font-mono text-[length:var(--type-title-size)] font-semibold text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
              ))}
            </div>
            <p className="mt-2 text-[length:var(--type-label-size)] text-[var(--ink-muted)]">Run <span className="font-mono">studio init</span> on the daemon. Codes expire after 10 minutes.</p>
            <div className="mt-3">
              {approval ? (
                <div role="status" className="rounded-ds-lg border border-[var(--border-subtle)] p-3 text-center">
                  <div className="font-mono text-[length:var(--type-display-size)] font-semibold tracking-widest text-[var(--ink)]" aria-label={`Approval code ${approval.code.split('').join(' ')}`}>{approval.code || '····'}</div>
                  <p className="text-[length:var(--type-body-sm-size)] text-[var(--ink-secondary)]">Approve this code on a device that is already paired</p>
                  <button type="button" onClick={() => { approvalAbort.current?.abort(); setApproval(null); }} className="mt-2 text-[length:var(--type-label-size)] font-medium text-[var(--accent)] underline underline-offset-2">Cancel</button>
                </div>
              ) : (
                <button type="button" onClick={() => void askExistingDevice()} disabled={pending || (where === 'remote' && !address.trim())} className="text-[length:var(--type-body-size)] text-[var(--accent)] underline underline-offset-2 disabled:opacity-50">{error ? 'Retry: ask an existing device' : 'Ask an existing device'}</button>
              )}
            </div>
          </div>}
        </div>
      </>
    );
  }

  const planner = characters[1];
  return (
    <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 flex flex-col bg-[var(--canvas)] text-[var(--ink)]">
      <SetupFrame dark={dark} onToggleDark={onToggleDark}>
        <AgentCharacter src={planner.src} anim={planner.anim} className="h-24 w-24" alt={planner.label} />
        <form key={step} onSubmit={(e) => { e.preventDefault(); if (step === 1 && canContinue && !pending) void next(); }} className="flex w-full flex-col items-center gap-4">
          {body}
          {error && <p role="alert" className="text-[length:var(--type-body-size)] text-[var(--danger)]">{error}</p>}
          {step === 1 && (
            <div className="flex w-full items-center justify-between gap-2 pt-2">
              <Button variant="ghost" icon="arrowLeft" disabled={pending || !!approval} onClick={() => { setError(''); setStep(0); }}>Back</Button>
              <Button type="submit" variant="accent" trailing={pending ? 'spinner' : 'arrowRight'} disabled={pending || !canContinue}>{where === 'local' ? 'Use this Mac' : 'Pair'}</Button>
            </div>
          )}
        </form>
      </SetupFrame>
    </div>
  );
}
