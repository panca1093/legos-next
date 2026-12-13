import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { getCurrent, onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { isTauri } from '@tauri-apps/api/core';
import { Button, Field, Segmented, Stepper } from 'virtual:legos-design-system';
import { Check, Loader2, Server } from 'lucide-react';
import { defaultNodeOrigin } from '../lib/pwa';
import { Client, daemonUrl, errorText, LocalTokenError, pairByApproval, pairLocal, pairNode, savePairing, type PairedNode, type Pairing } from '../lib/client';
import { FirstAgent } from './FirstAgent';
import { NodeSwitcher } from './StatusBar';

type Props = {
  dark: boolean;
  onToggleDark: () => void;
  initial: PairedNode | null;
  nodes?: PairedNode[];
  onSwitchNode?: (nodeId: string) => void;
  onAddNode?: (node: PairedNode) => Promise<void>;
  onFinish: (pairing: Pairing, agentId?: string) => void | Promise<void>;
};

const LOCAL = 'http://127.0.0.1:7420';
const STEP_NAMES = ['Welcome', 'Connect', 'First teammate'];

const kicker = 'font-mono text-[length:var(--type-overline-size)] leading-[var(--type-overline-line)] font-semibold uppercase tracking-wider text-[var(--accent)]';
const heading = 'font-display text-[length:var(--type-display-size)] font-semibold leading-[var(--type-display-line)] tracking-tight outline-none';
const lead = 'text-[length:var(--type-body-size)] leading-[var(--type-body-line)] text-[var(--ink-secondary)]';

export function Onboarding({ dark, onToggleDark, initial, nodes, onSwitchNode, onAddNode, onFinish }: Props) {
  const [pairing, setPairing] = useState<Pairing | null>(initial);
  const [step, setStep] = useState(0);
  const [where, setWhere] = useState<'local' | 'remote'>('local');
  const [probe, setProbe] = useState<'checking' | 'found' | 'missing'>('checking');
  const [daemonVersion, setDaemonVersion] = useState('');
  const [probeTick, setProbeTick] = useState(0);
  const [address, setAddress] = useState(initial?.origin || defaultNodeOrigin() || 'http://127.0.0.1:7420');
  const [code, setCode] = useState<string[]>(Array(6).fill(''));
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const [localTokenFailed, setLocalTokenFailed] = useState(false);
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
  const needsCode = where === 'remote' || !isTauri() || localTokenFailed;
  const canContinue = !approval && (where === 'local' ? probe === 'found' : Boolean(address.trim())) && (!needsCode || codeFull);

  function typeCode(i: number, value: string) {
    const chars = value.toUpperCase().replace(/[^A-Z0-9]/g, '');
    if (!chars) { setCode((c) => c.map((x, j) => (j === i ? '' : x))); return; }
    setCode((c) => c.map((x, j) => (j >= i && j < i + chars.length ? chars[j - i] : x)));
    codeRefs.current[Math.min(i + chars.length, 5)]?.focus();
  }

  useEffect(() => () => approvalAbort.current?.abort(), []);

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
    setPairing(credentials);
  }

  async function next() {
    setError('');
    setPending(true);
    try {
      const credentials = needsCode ? await pairNode(where === 'local' ? LOCAL : address, code.join('')) : await pairLocal(LOCAL);
      await finishPairing(credentials);
    } catch (err) {
      if (err instanceof LocalTokenError) {
        setLocalTokenFailed(true);
        setError(`Could not read the local token (${err.message}). Enter a pairing code instead.`);
      } else setError(errorText(err));
    } finally {
      setPending(false);
    }
  }

  if (pairing) {
    return (
      <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 flex flex-col bg-[var(--canvas)] text-[var(--ink)]">
        <FirstAgent pairing={pairing} dark={dark} onToggleDark={onToggleDark} onFinish={onFinish} />
        {initial && nodes && nodes.length > 1 && onSwitchNode && onAddNode && (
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

  let body: ReactNode;
  if (step === 0) {
    body = (
      <>
        <p className={kicker}>Welcome</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Hand off the work. Keep the decisions.</h1>
        <p className={lead}>Legos runs a small team of agents on your machine or your server. Tell them what done looks like. They plan, do the work, and stop when they need you.</p>
        <div className="grid gap-3 sm:grid-cols-3">
          {[
            ['01', 'Describe the goal', 'Code, a document, research, a decision, ops or data.'],
            ['02', 'Agents do the jobs', 'In the open. Watch, steer or walk away.'],
            ['03', 'You accept', 'Open the PR, publish, record, run, share.'],
          ].map(([n, t, d]) => (
            <div key={n} className="rounded-ds-lg border border-[var(--border-subtle)] p-4 text-[length:var(--type-body-sm-size)] leading-[var(--type-body-sm-line)] text-[var(--ink-secondary)]">
              <div className="font-mono text-[length:var(--type-mono-sm-size)] font-semibold text-[var(--accent)]">{n}</div>
              <div className="mt-1 font-semibold text-[var(--ink)]">{t}</div>
              {d}
            </div>
          ))}
        </div>
        <div className="flex items-center gap-3 pt-2">
          <Button variant="primary" trailing="arrowRight" onClick={() => setStep(1)}>Get started</Button>
          <button type="button" className="text-[length:var(--type-body-size)] text-[var(--accent)] underline underline-offset-2" onClick={() => { setWhere('remote'); setStep(1); }}>I have a pairing code</button>
        </div>
      </>
    );
  } else {
    body = (
      <>
        <p className={kicker}>Step 2 of 3</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Where should agents run?</h1>
        <p className={lead}>The daemon does the work and keeps your spaces. This app is a window onto it, so you can close the laptop and approve from your phone.</p>
        <Segmented label="Daemon location" value={where} onChange={(value) => setWhere(value === 'remote' ? 'remote' : 'local')} options={[{ value: 'local', label: 'This Mac' }, { value: 'remote', label: 'Remote server' }]} />
        <div className="space-y-4">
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
            <Field label="Server address" mono value={address} onChange={(e) => setAddress(e.target.value)} />
          )}
          {needsCode && <div>
            <p className="mb-2 text-label font-medium text-[var(--ink-secondary)]">Pairing code</p>
            <div className="flex gap-2">
              {code.map((c, i) => (
                <input data-ds-raw="ref and onKeyDown" key={i} ref={(el) => { codeRefs.current[i] = el; }} value={c} maxLength={6} autoComplete="off" spellCheck={false}
                  aria-label={`Code character ${i + 1}`} onChange={(e) => typeCode(i, e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Backspace' && !code[i]) codeRefs.current[i - 1]?.focus(); }}
                  className="h-11 w-10 rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] text-center font-mono text-[length:var(--type-title-size)] font-semibold text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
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

  return (
    <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 bg-[var(--canvas)] p-[var(--space-2)] text-[var(--ink)]">
      <div className="flex h-full flex-col overflow-hidden rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)]">
        <div className="flex min-h-0 flex-1 overflow-hidden">
          <aside className="hidden w-72 shrink-0 flex-col gap-8 bg-[var(--deep)] p-[var(--space-6)] text-[var(--on-deep)] md:flex" aria-label="Setup steps">
            <div className="font-display text-[length:var(--type-heading-size)] font-semibold">Legos Studio</div>
            <div className="rounded-ds-lg bg-[var(--surface)] p-2">
              <Stepper steps={STEP_NAMES} current={step} />
            </div>
            <p className="mt-auto text-[length:var(--type-label-size)] leading-[var(--type-body-sm-line)] text-[var(--deep-muted)]">Everything stays on your daemon. Engines use your own CLI sign-ins; Legos never sees your keys.</p>
          </aside>
          <div className="relative flex min-w-0 flex-1 justify-center overflow-y-auto">
            <form key={step} onSubmit={(e) => { e.preventDefault(); if (step === 1 && canContinue && !pending) void next(); }} className="animate-msg-rise flex w-full max-w-xl flex-col gap-5 px-8 pb-10 pt-16">
              {body}
              {error && <p role="alert" className="text-[length:var(--type-body-size)] text-[var(--danger)]">{error}</p>}
              {step === 1 && (
                <div className="flex items-center justify-between gap-2 pt-2">
                  <Button variant="ghost" icon="arrowLeft" disabled={pending || !!approval} onClick={() => { setError(''); setStep(0); }}>Back</Button>
                  <Button type="submit" variant="primary" trailing={pending ? 'spinner' : 'arrowRight'} disabled={pending || !canContinue}>{where === 'local' ? 'Use this Mac' : 'Pair'}</Button>
                </div>
              )}
            </form>
          </div>
        </div>
      </div>
    </div>
  );
}
