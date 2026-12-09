import { useCallback, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { getCurrent, onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { isTauri } from '@tauri-apps/api/core';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  BookOpen,
  Check,
  Copy,
  FileText,
  Folder,
  Link2,
  Loader2,
  RefreshCw,
  Server,
  ShieldCheck,
  Terminal as TerminalIcon,
} from 'lucide-react';
import { defaultNodeOrigin } from '../lib/pwa';
import { attachRepository, Client, daemonUrl, errorText, LocalTokenError, pairByApproval, pairLocal, pairNode, savePairing, type Page, type PairedNode, type Pairing, type Schema } from '../lib/client';
import { TYPE_NAME, type GoalType } from '../lib/goals';
import { GoalTypeIcon } from './GoalTypeIcon';
import { NodeSwitcher } from './StatusBar';

type Props = {
  initial: PairedNode | null;
  nodes?: PairedNode[];
  onSwitchNode?: (nodeId: string) => void;
  onAddNode?: (node: PairedNode) => Promise<void>;
  onFinish: (pairing: Pairing, agentId?: string) => void;
};
type Created<T> = T & { id: string };
type DoctorReport = Schema['DoctorReport'];
type SourceKind = 'repo' | 'docs' | 'links' | 'files';

const LOCAL = 'http://127.0.0.1:7420';
const STEP_NAMES = ["What you'll hand off", 'Connect', 'Engines', 'First space'];
const GOAL_TYPES: GoalType[] = ['code', 'doc', 'research', 'decision', 'ops', 'data'];
const TYPE_BLURB: Record<GoalType, string> = {
  code: 'Changes that end in a pull request.',
  doc: 'Runbooks, RFCs, specs, release notes.',
  research: 'Answers with sources you can check.',
  decision: 'Options, trade-offs, a recorded call.',
  ops: 'Tickets, messages, rotations, cleanups.',
  data: 'Read-only queries, tables, charts.',
};
const SOURCES: { id: SourceKind; label: string; hint: string; icon: ReactNode }[] = [
  { id: 'repo', label: 'A repo', hint: 'Code goals get a worktree each', icon: <Folder className="h-4 w-4" /> },
  { id: 'docs', label: 'Docs', hint: 'Notion, Confluence, markdown', icon: <BookOpen className="h-4 w-4" /> },
  { id: 'links', label: 'Links', hint: 'Channels, dashboards', icon: <Link2 className="h-4 w-4" /> },
  { id: 'files', label: 'Files', hint: 'PDFs, CSVs, contracts', icon: <FileText className="h-4 w-4" /> },
];

const field =
  'h-9 w-full rounded-[var(--ds-radius-radius-md)] border border-[var(--border-strong)] bg-[var(--surface)] px-3 text-[length:var(--type-body-size)] text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none';
const primary =
  'inline-flex items-center gap-1.5 rounded-[var(--ds-radius-radius-md)] bg-[var(--primary)] px-4 py-2 text-[length:var(--type-body-size)] font-medium text-[var(--on-primary)] transition-opacity hover:opacity-90 disabled:opacity-40 dark:bg-[var(--accent)] dark:text-[var(--on-accent)]';
const ghost =
  'inline-flex items-center gap-1.5 rounded-[var(--ds-radius-radius-md)] px-3 py-2 text-[length:var(--type-body-size)] font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]';
const kicker = 'font-mono text-[length:var(--type-overline-size)] leading-[var(--type-overline-line)] font-semibold uppercase tracking-wider text-[var(--accent)]';
const heading = 'font-display text-[length:var(--type-display-size)] font-semibold leading-[var(--type-display-line)] tracking-tight outline-none';
const lead = 'text-[length:var(--type-body-size)] leading-[var(--type-body-line)] text-[var(--ink-secondary)]';

function Choice({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" aria-pressed={on} onClick={onClick}
      className={`rounded-[var(--ds-radius-radius-lg)] border p-3 text-left transition-colors ${on ? 'border-[var(--accent)] bg-[var(--accent-soft)] ring-1 ring-[var(--accent)]' : 'border-[var(--border-strong)] bg-[var(--surface)] hover:bg-[var(--surface-hover)]'}`}>
      {children}
    </button>
  );
}

function Segment<T extends string>({ label, value, onChange, options }: { label: string; value: T; onChange: (v: T) => void; options: { id: T; label: string }[] }) {
  return (
    <div role="group" aria-label={label} className="inline-flex gap-0.5 rounded-[var(--ds-radius-radius-pill)] border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-0.5">
      {options.map((o) => (
        <button key={o.id} type="button" aria-pressed={value === o.id} onClick={() => onChange(o.id)}
          className={`rounded-[var(--ds-radius-radius-pill)] px-3 py-1 text-[length:var(--type-label-size)] font-medium transition-colors ${value === o.id ? 'bg-[var(--surface)] text-[var(--ink)] shadow-2xs ring-1 ring-[var(--border-subtle)]' : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Label({ children }: { children: ReactNode }) {
  return <div className="mb-1.5 text-[length:var(--type-label-size)] font-medium text-[var(--ink-secondary)]">{children}</div>;
}

function PrerequisiteNotices({ report, onRecheck, checking }: { report: DoctorReport | null; onRecheck?: () => void; checking?: boolean }) {
  const failures = report?.checks.filter((check) => check.status === 'fail') || [];
  if (!failures.length) return null;
  return (
    <div role="status" aria-label="Prerequisite checks" className="space-y-1.5 rounded-[var(--ds-radius-radius-lg)] border border-[var(--warn)]/30 bg-[var(--warn-tint)] p-3">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[length:var(--type-label-size)] font-semibold text-[var(--warn)]">
          Prerequisites needing attention
        </span>
        {onRecheck && (
          <button type="button" onClick={onRecheck} disabled={checking}
            className="inline-flex items-center gap-1 rounded-[var(--ds-radius-radius-sm)] px-2 py-0.5 text-[length:var(--type-label-size)] font-medium text-[var(--warn)] hover:bg-[var(--surface)]/50">
            <RefreshCw className={`h-3 w-3 ${checking ? 'animate-spin' : ''}`} /> Re-check
          </button>
        )}
      </div>
      <ul className="space-y-1">
        {failures.map((check) => (
          <li key={check.id} data-doctor-check={check.id} className="flex items-start gap-2 font-mono text-[length:var(--type-mono-sm-size)] leading-[var(--type-mono-sm-line)] text-[var(--ink)]">
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--warn)]" />
            <span title={check.message} className="min-w-0 flex-1 break-words">{check.message}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function labelFromPath(raw: string): string {
  const trimmed = raw.trim();
  return trimmed.split('/').filter(Boolean).at(-1) || trimmed;
}

export function Onboarding({ initial, nodes, onSwitchNode, onAddNode, onFinish }: Props) {
  const [pairing, setPairing] = useState<Pairing | null>(initial);
  const [step, setStep] = useState(initial ? 3 : 0);
  const [types, setTypes] = useState<GoalType[]>(['code', 'doc']);
  const [where, setWhere] = useState<'local' | 'remote'>('local');
  const [probe, setProbe] = useState<'checking' | 'found' | 'missing'>('checking');
  const [daemonVersion, setDaemonVersion] = useState('');
  const [probeTick, setProbeTick] = useState(0);
  const [address, setAddress] = useState(initial?.origin || defaultNodeOrigin() || 'http://127.0.0.1:7420');
  const [code, setCode] = useState<string[]>(Array(6).fill(''));
  const [engines, setEngines] = useState<Schema['Engine'][]>([]);
  const [enabledEngines, setEnabledEngines] = useState<Record<string, boolean>>({});
  const [copiedId, setCopiedId] = useState('');
  const [doctor, setDoctor] = useState<DoctorReport | null>(null);
  const [doctorLoading, setDoctorLoading] = useState(false);
  const [spaceName, setSpaceName] = useState('My first space');
  const [sources, setSources] = useState<SourceKind[]>([]);
  const [repo, setRepo] = useState('');
  const [docPath, setDocPath] = useState('');
  const [linkUrl, setLinkUrl] = useState('');
  const [folderPath, setFolderPath] = useState('');
  const [attachedKinds, setAttachedKinds] = useState<SourceKind[]>([]);
  const [spaceId, setSpaceId] = useState('');
  const [leadAgentId, setLeadAgentId] = useState('');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const [localTokenFailed, setLocalTokenFailed] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [approval, setApproval] = useState<{ code: string } | null>(null);
  const approvalAbort = useRef<AbortController | undefined>(undefined);
  const codeRefs = useRef<(HTMLInputElement | null)[]>([]);
  const doctorReqId = useRef(0);

  const applyEngines = useCallback((items: Schema['Engine'][]) => {
    setEngines(items);
    setEnabledEngines((prev) => {
      const next: Record<string, boolean> = {};
      for (const e of items) {
        const id = e.id || '';
        next[id] = e.installed ? (prev[id] ?? Boolean(e.capabilities?.read_only_mode)) : false;
      }
      return next;
    });
  }, []);

  const runDoctor = useCallback(async (creds: Pairing, repoPath?: string) => {
    const reqId = ++doctorReqId.current;
    setDoctorLoading(true);
    try {
      const qs = repoPath?.trim() ? `?repo_path=${encodeURIComponent(repoPath.trim())}` : '';
      const res = await new Client(creds.origin, creds.token).request<DoctorReport>(`/node/doctor${qs}`);
      if (reqId === doctorReqId.current) setDoctor(res.data);
    } catch {
      // Doctor failure should not block the wizard if the endpoint is unreachable
    } finally {
      if (reqId === doctorReqId.current) setDoctorLoading(false);
    }
  }, []);

  const refreshEngines = useCallback(async (creds: Pairing) => {
    const reqId = ++doctorReqId.current;
    setDoctorLoading(true);
    try {
      const api = new Client(creds.origin, creds.token);
      const [list, doc] = await Promise.all([
        api.request<Page<Schema['Engine']>>('/engines'),
        api.request<DoctorReport>('/node/doctor').catch(() => null),
      ]);
      if (reqId !== doctorReqId.current) return;
      applyEngines(list.data.items || []);
      if (doc) setDoctor(doc.data);
    } catch (reason) {
      if (reqId === doctorReqId.current) setError(errorText(reason));
    } finally {
      if (reqId === doctorReqId.current) setDoctorLoading(false);
    }
  }, [applyEngines]);

  function copyHint(id: string, command: string) {
    void navigator.clipboard?.writeText(command).catch(() => undefined);
    setCopiedId(id);
    window.setTimeout(() => setCopiedId((curr) => (curr === id ? '' : curr)), 1800);
  }

  useEffect(() => headingRef.current?.focus(), [step]);

  useEffect(() => {
    if (step !== 2 || where !== 'local') return;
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
    if (step !== 3 || !pairing || engines.length) return;
    let alive = true;
    new Client(pairing.origin, pairing.token).request<Page<Schema['Engine']>>('/engines')
      .then((list) => { if (alive) applyEngines(list.data.items || []); })
      .catch((reason) => { if (alive) setError(errorText(reason)); });
    return () => { alive = false; };
  }, [step, pairing, engines.length, applyEngines]);

  useEffect(() => {
    if (step !== 3 || !pairing) return;
    void runDoctor(pairing);
  }, [step, pairing, runDoctor]);

  const withRepo = sources.includes('repo');

  useEffect(() => {
    if (step !== 4 || !pairing) return;
    if (!withRepo || !repo.trim()) {
      void runDoctor(pairing);
      return;
    }
    const timer = window.setTimeout(() => { void runDoctor(pairing, repo); }, 250);
    return () => window.clearTimeout(timer);
  }, [step, pairing, withRepo, repo, runDoctor]);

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
          setStep(2);
        } catch (err) { setError(errorText(err)); }
      }
    };
    void getCurrent().then((urls) => { if (urls) accept(urls); }).catch(() => undefined);
    const unlisten = onOpenUrl(accept);
    return () => { alive = false; void unlisten.then((stop) => stop()).catch(() => undefined); };
  }, [initial]);

  const usable = engines.filter((engine) => engine.installed);
  const enabledUsable = usable.filter((engine) => enabledEngines[engine.id || ''] !== false);
  const activeEngineId = enabledUsable[0]?.id || '';
  const engineName = engines.find((engine) => engine.id === activeEngineId)?.name || '';
  const codeFull = code.every(Boolean);
  const needsCode = where === 'remote' || !isTauri() || localTokenFailed;
  const toggleItem = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

  const sourcesValid =
    (!sources.includes('repo') || Boolean(repo.trim())) &&
    (!sources.includes('docs') || Boolean(docPath.trim())) &&
    (!sources.includes('links') || Boolean(linkUrl.trim())) &&
    (!sources.includes('files') || Boolean(folderPath.trim()));

  const canContinue =
    (step === 1 && types.length > 0) ||
    (step === 2 && (where === 'local' ? probe === 'found' : Boolean(address.trim())) && (!needsCode || codeFull)) ||
    (step === 3 && enabledUsable.length > 0) ||
    (step === 4 && Boolean(spaceName.trim()) && sourcesValid);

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
    setPairing(credentials);
    await savePairing(credentials);
    const list = await new Client(credentials.origin, credentials.token).request<Page<Schema['Engine']>>('/engines');
    applyEngines(list.data.items || []);
    setStep(3);
  }

  async function next() {
    setError('');
    setPending(true);
    try {
      if (step === 1) {
        setStep(2);
        return;
      }
      if (step === 2) {
        const credentials = needsCode ? await pairNode(where === 'local' ? LOCAL : address, code.join('')) : await pairLocal(LOCAL);
        await finishPairing(credentials);
        return;
      }
      if (!pairing) throw new Error('Pair a daemon first');
      const api = new Client(pairing.origin, pairing.token);
      if (step === 3 && !engines.length) {
        const list = await api.request<Page<Schema['Engine']>>('/engines');
        applyEngines(list.data.items || []);
      }
      if (step < 4) { setStep(step + 1); return; }
      if (step === 4) {
        let space = spaceId;
        if (!space) {
          space = (await api.request<Created<Schema['Space']>>('/spaces', 'POST', { name: spaceName.trim() })).data.id;
          setSpaceId(space);
        }
        const attached = new Set(attachedKinds);
        if (sources.includes('repo') && repo.trim() && !attached.has('repo')) {
          await attachRepository(api, space, repo);
          attached.add('repo');
        }
        if (sources.includes('docs') && docPath.trim() && !attached.has('docs')) {
          await api.request(`/spaces/${space}/sources`, 'POST', { kind: 'doc', path: docPath.trim(), name: labelFromPath(docPath) });
          attached.add('docs');
        }
        if (sources.includes('links') && linkUrl.trim() && !attached.has('links')) {
          const url = linkUrl.trim();
          await api.request(`/spaces/${space}/sources`, 'POST', { kind: 'link', url, name: url.replace(/^https?:\/\//, '') });
          attached.add('links');
        }
        if (sources.includes('files') && folderPath.trim() && !attached.has('files')) {
          await api.request(`/spaces/${space}/sources`, 'POST', { kind: 'folder', path: folderPath.trim(), name: labelFromPath(folderPath) });
          attached.add('files');
        }
        setAttachedKinds([...attached]);
        let lead = leadAgentId;
        if (!lead) {
          for (const engine of enabledUsable) {
            const agent = (await api.request<Created<Schema['Agent']>>(`/engines/${engine.id}/agent`, 'POST', { space_id: space })).data.id;
            lead ||= agent;
          }
          setLeadAgentId(lead);
        }
        await api.request(`/engines/${activeEngineId}/test`, 'POST', { agent_id: lead, space_id: space });
        void runDoctor(pairing);
        setStep(5);
        return;
      }
      onFinish(pairing, leadAgentId);
    } catch (err) {
      if (err instanceof LocalTokenError) {
        setLocalTokenFailed(true);
        setError(`Could not read the local token (${err.message}). Enter a pairing code instead.`);
      } else setError(errorText(err));
    } finally {
      setPending(false);
    }
  }

  let body: ReactNode;
  if (step === 0) {
    body = (
      <>
        <p className={kicker}>Welcome</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Hand off the work. Keep the decisions.</h1>
        <p className={lead}>Legos runs a small team of agents on your machine or your server. Tell them what done looks like. They plan, do the work, and stop when they need you.</p>
        <div className="grid gap-2.5 sm:grid-cols-3">
          {[
            ['01', 'Describe the goal', 'Code, a document, research, a decision, ops or data.'],
            ['02', 'Agents do the jobs', 'In the open. Watch, steer or walk away.'],
            ['03', 'You accept', 'Open the PR, publish, record, run, share.'],
          ].map(([n, t, d]) => (
            <div key={n} className="rounded-[var(--ds-radius-radius-lg)] border border-[var(--border-subtle)] p-3.5 text-[length:var(--type-body-sm-size)] leading-[var(--type-body-sm-line)] text-[var(--ink-secondary)]">
              <div className="font-mono text-[length:var(--type-mono-sm-size)] font-semibold text-[var(--accent)]">{n}</div>
              <div className="mt-1 font-semibold text-[var(--ink)]">{t}</div>
              {d}
            </div>
          ))}
        </div>
        <div className="flex items-center gap-3 pt-2">
          <button type="button" className={primary} onClick={() => setStep(1)}>Get started <ArrowRight className="h-4 w-4" /></button>
          <button type="button" className="text-[length:var(--type-body-size)] text-[var(--accent)] underline underline-offset-2" onClick={() => { setWhere('remote'); setStep(2); }}>I have a pairing code</button>
        </div>
      </>
    );
  } else if (step === 1) {
    body = (
      <>
        <p className={kicker}>Step 1 of 4</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>What will you hand off?</h1>
        <p className={lead}>Pick any. We&apos;ll suggest examples to match. You can change this later.</p>
        <div className="grid gap-2.5 sm:grid-cols-3">
          {GOAL_TYPES.map((t) => (
            <Choice key={t} on={types.includes(t)} onClick={() => setTypes((l) => toggleItem(l, t))}>
              <span className="text-[var(--ink-muted)]"><GoalTypeIcon type={t} size={16} /></span>
              <div className="mt-2 text-[length:var(--type-body-sm-size)] font-semibold text-[var(--ink)]">{TYPE_NAME[t]}</div>
              <div className="text-[length:var(--type-label-size)] leading-[var(--type-label-line)] text-[var(--ink-muted)]">{TYPE_BLURB[t]}</div>
            </Choice>
          ))}
        </div>
      </>
    );
  } else if (step === 2) {
    body = (
      <>
        <p className={kicker}>Step 2 of 4</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Where should agents run?</h1>
        <p className={lead}>The daemon does the work and keeps your spaces. This app is a window onto it, so you can close the laptop and approve from your phone.</p>
        <Segment<'local' | 'remote'> label="Daemon location" value={where} onChange={setWhere} options={[{ id: 'local', label: 'This Mac' }, { id: 'remote', label: 'Remote server' }]} />
        <div className="space-y-4">
          {where === 'local' ? (
            <div className="flex items-center gap-3 rounded-[var(--ds-radius-radius-lg)] border border-[var(--border-subtle)] p-3">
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
            <div><Label>Server address</Label><input className={`${field} font-mono`} value={address} onChange={(e) => setAddress(e.target.value)} aria-label="Server address" /></div>
          )}
          {needsCode && <div>
            <Label>Pairing code</Label>
            <div className="flex gap-1.5">
              {code.map((c, i) => (
                <input key={i} ref={(el) => { codeRefs.current[i] = el; }} value={c} maxLength={6} autoComplete="off" spellCheck={false}
                  aria-label={`Code character ${i + 1}`} onChange={(e) => typeCode(i, e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Backspace' && !code[i]) codeRefs.current[i - 1]?.focus(); }}
                  className="h-11 w-10 rounded-[var(--ds-radius-radius-md)] border border-[var(--border-strong)] bg-[var(--surface)] text-center font-mono text-[length:var(--type-title-size)] font-semibold text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none" />
              ))}
            </div>
            <p className="mt-1.5 text-[length:var(--type-label-size)] text-[var(--ink-muted)]">Run <span className="font-mono">studio init</span> on the daemon. Codes expire after 10 minutes.</p>
            <div className="mt-3">
              {approval ? (
                <div role="status" className="rounded-[var(--ds-radius-radius-lg)] border border-[var(--border-subtle)] p-3 text-center">
                  <div className="font-mono text-[length:var(--type-display-size)] font-semibold tracking-widest text-[var(--ink)]" aria-label={`Approval code ${approval.code.split('').join(' ')}`}>{approval.code || '····'}</div>
                  <p className="text-[length:var(--type-body-sm-size)] text-[var(--ink-secondary)]">Approve this code on a device that is already paired</p>
                  <button type="button" onClick={() => { approvalAbort.current?.abort(); setApproval(null); }} className="mt-2 text-[length:var(--type-label-size)] font-medium text-[var(--accent)] underline underline-offset-2">Cancel</button>
                </div>
              ) : (
                <button type="button" onClick={() => void askExistingDevice()} disabled={where === 'remote' && !address.trim()} className="text-[length:var(--type-body-size)] text-[var(--accent)] underline underline-offset-2 disabled:opacity-50">{error ? 'Retry: ask an existing device' : 'Ask an existing device'}</button>
              )}
            </div>
          </div>}
        </div>
      </>
    );
  } else if (step === 3) {
    body = (
      <>
        <p className={kicker}>Step 3 of 4</p>
        <div className="flex items-start justify-between gap-3">
          <h1 ref={headingRef} tabIndex={-1} className={heading}>Engines we found</h1>
          {pairing && (
            <button type="button" onClick={() => void refreshEngines(pairing)} disabled={doctorLoading}
              className="mt-1 inline-flex items-center gap-1.5 rounded-[var(--ds-radius-radius-md)] border border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-2.5 py-1 text-[length:var(--type-label-size)] font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]">
              <RefreshCw className={`h-3.5 w-3.5 ${doctorLoading ? 'animate-spin' : ''}`} /> Re-check
            </button>
          )}
        </div>
        <p className={lead}>Engines are the CLIs agents think with, spoken to over ACP. They use your own sign-ins. Any agent can swap engine later.</p>
        <div className="space-y-2">
          {engines.map((e) => {
            const id = e.id || e.key || '';
            const selectable = Boolean(e.installed);
            const asksFirst = selectable && !e.capabilities?.read_only_mode;
            const on = selectable && enabledEngines[id] !== false;
            const hint = !e.installed ? e.install_hint : undefined;
            const cmd = (e.command || '').split('/').pop() || e.command || '';
            const note = e.status_note || (e.status === 'ready' ? 'Ready' : '');
            return (
              <div key={id} className="rounded-[var(--ds-radius-radius-lg)] border border-[var(--border-subtle)] p-3">
                <div className="flex items-center gap-3">
                  <TerminalIcon className="h-4 w-4 shrink-0 text-[var(--ink-muted)]" />
                  <div className="min-w-0 flex-1">
                    <div className="text-[length:var(--type-body-sm-size)] font-semibold text-[var(--ink)]">{e.name}</div>
                    <div className="truncate font-mono text-[length:var(--type-mono-sm-size)] text-[var(--ink-muted)]">{cmd}{note ? ` · ${note}` : ''}</div>
                  </div>
                  <span className={`shrink-0 text-[length:var(--type-label-size)] font-medium ${e.status === 'ready' ? 'text-[var(--ok)]' : 'text-[var(--warn)]'}`}>
                    {e.status === 'ready' ? 'Detected' : e.status === 'degraded' ? 'Degraded' : 'Not installed'}
                  </span>
                  <button
                    type="button"
                    role="switch"
                    disabled={!selectable}
                    aria-checked={on}
                    aria-label={`Use ${e.name}`}
                    onClick={() => setEnabledEngines((s) => ({ ...s, [id]: !on }))}
                    className={`relative h-5 w-9 shrink-0 rounded-[var(--ds-radius-radius-pill)] transition-colors ${on ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'}`}
                  >
                    <span className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-[var(--surface)] transition-transform ${on ? 'translate-x-4' : 'translate-x-0'}`} />
                  </button>
                </div>
                {asksFirst && <p className="mt-2 text-[length:var(--type-label-size)] text-[var(--ink-muted)]">Cannot enforce read-only mode, so it asks before every change. Off by default.</p>}
                {hint && (
                  <div className="mt-2 flex items-center justify-between gap-2 rounded-[var(--ds-radius-radius-md)] bg-[var(--surface-subtle)] px-2.5 py-1.5">
                    <code className="truncate font-mono text-[length:var(--type-mono-sm-size)] text-[var(--ink-secondary)]">{hint}</code>
                    <button type="button" onClick={() => copyHint(id, hint)} aria-label={`Copy install command for ${e.name}`}
                      className="inline-flex shrink-0 items-center gap-1 rounded-[var(--ds-radius-radius-sm)] px-2 py-0.5 text-[length:var(--type-label-size)] font-medium text-[var(--accent)] hover:bg-[var(--surface-hover)]">
                      {copiedId === id ? <><Check className="h-3 w-3" /> Copied</> : <><Copy className="h-3 w-3" /> Copy</>}
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </div>
        <PrerequisiteNotices report={doctor} checking={doctorLoading} onRecheck={pairing ? () => void refreshEngines(pairing) : undefined} />
        {!usable.length && !doctor?.checks.some((c) => c.id === 'engines' && c.status === 'fail') && (
          <p className="text-[length:var(--type-label-size)] text-[var(--warn)]">Install an ACP engine on the daemon, then click Re-check.</p>
        )}
      </>
    );
  } else if (step === 4) {
    body = (
      <>
        <p className={kicker}>Step 4 of 4</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Open a space</h1>
        <p className={lead}>A space is a working context: whatever agents may read for one area of work. A repo, docs, links and files, or nothing at all.</p>
        <div><Label>Space name</Label><input className={field} value={spaceName} maxLength={64} readOnly={!!spaceId} onChange={(e) => setSpaceName(e.target.value)} aria-label="Space name" /></div>
        <div>
          <Label>Sources (optional)</Label>
          <div className="grid gap-2.5 sm:grid-cols-4">
            {SOURCES.map((s) => (
              <Choice key={s.id} on={sources.includes(s.id)} onClick={() => setSources((l) => toggleItem(l, s.id))}>
                <span className="text-[var(--ink-muted)]">{s.icon}</span>
                <div className="mt-1.5 text-[length:var(--type-body-sm-size)] font-semibold text-[var(--ink)]">{s.label}</div>
                <div className="text-[length:var(--type-mono-sm-size)] leading-[var(--type-mono-sm-line)] text-[var(--ink-muted)]">{s.hint}</div>
              </Choice>
            ))}
          </div>
        </div>
        {sources.includes('repo') && <div><Label>Repository path</Label><input className={`${field} font-mono`} value={repo} onChange={(e) => setRepo(e.target.value)} placeholder="~/projects/my-repo" aria-label="Repository path" /></div>}
        {sources.includes('docs') && <div><Label>Document path</Label><input className={`${field} font-mono`} value={docPath} onChange={(e) => setDocPath(e.target.value)} placeholder="~/docs/runbook.md" aria-label="Document path" /></div>}
        {sources.includes('links') && <div><Label>Link URL</Label><input className={`${field} font-mono`} value={linkUrl} onChange={(e) => setLinkUrl(e.target.value)} placeholder="https://grafana.internal/d/..." aria-label="Link URL" /></div>}
        {sources.includes('files') && <div><Label>Folder path</Label><input className={`${field} font-mono`} value={folderPath} onChange={(e) => setFolderPath(e.target.value)} placeholder="~/projects/assets" aria-label="Folder path" /></div>}
        <PrerequisiteNotices report={doctor} checking={doctorLoading} onRecheck={pairing ? () => void runDoctor(pairing, withRepo ? repo : undefined) : undefined} />
        <p className="flex items-start gap-2 text-[length:var(--type-label-size)] text-[var(--ink-muted)]"><ShieldCheck className="mt-0.5 h-3.5 w-3.5 shrink-0" />Code goals work in their own worktree, so main stays untouched until a PR is merged.</p>
      </>
    );
  } else {
    body = (
      <>
        <p className={kicker}>Ready</p>
        <h1 ref={headingRef} tabIndex={-1} className={heading}>Your studio is set up.</h1>
        <ul className="divide-y divide-[var(--border-subtle)] rounded-[var(--ds-radius-radius-lg)] border border-[var(--border-subtle)] text-[length:var(--type-body-sm-size)]">
          {[
            [`Daemon ${where === 'local' ? 'on this Mac' : 'paired'}`, pairing?.origin.replace(/^https?:\/\//, '') || ''],
            [`${enabledUsable.length} ${enabledUsable.length === 1 ? 'engine' : 'engines'}`, enabledUsable.map((e) => e.name).join(' · ') || engineName],
            [`${engineName} leads`, 'first ready engine'],
            [`Space ${spaceName}`, attachedKinds.length ? attachedKinds.join(' · ') : 'empty, for planning'],
          ].map(([a, b]) => (
            <li key={a} className="flex items-center gap-2.5 px-3.5 py-2.5">
              <Check className="h-4 w-4 shrink-0 text-[var(--ok)]" />
              <span className="font-medium text-[var(--ink)]">{a}</span>
              <span className="ml-auto truncate font-mono text-[length:var(--type-mono-sm-size)] text-[var(--ink-muted)]">{b}</span>
            </li>
          ))}
        </ul>
        <PrerequisiteNotices report={doctor} />
        <p className={lead}>You&apos;ll land in a direct chat with {engineName}. Say hello.</p>
      </>
    );
  }

  const label = [
    '',
    'Continue',
    where === 'local' ? 'Use this Mac' : 'Pair',
    'Continue',
    error ? 'Retry engine test' : (sources.length ? 'Create space' : 'Create empty space'),
    `Open ${engineName}`,
  ][step];
  const minBackStep = initial ? 3 : 1;

  return (
    <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 bg-[var(--canvas)] p-[var(--space-2)] text-[var(--ink)]">
      <div className="flex h-full flex-col overflow-hidden rounded-[var(--ds-radius-radius-lg)] border border-[var(--border-subtle)] bg-[var(--surface)]">
        <div className="flex min-h-0 flex-1 overflow-hidden">
          <aside className="hidden w-72 shrink-0 flex-col gap-8 bg-[var(--deep)] p-[var(--space-6)] text-[var(--on-deep)] md:flex" aria-label="Setup steps">
            <div className="font-display text-[length:var(--type-heading-size)] font-semibold">Legos Studio</div>
            <ol className="space-y-1">
              {STEP_NAMES.map((n, i) => {
                const state = step === 5 || step - 1 > i ? 'done' : step - 1 === i ? 'current' : 'todo';
                const target = i + 1;
                const clickable = state === 'done' && step < 5 && target >= minBackStep && !spaceId && !(pairing && target < 3);
                return (
                  <li key={n}>
                    <button
                      type="button"
                      disabled={!clickable}
                      onClick={() => clickable && setStep(target)}
                      aria-current={state === 'current' ? 'step' : undefined}
                      className={`flex w-full items-center gap-2.5 rounded-[var(--ds-radius-radius-md)] px-2.5 py-1.5 text-left text-[length:var(--type-body-sm-size)] transition-colors disabled:cursor-default ${
                        state === 'current' ? 'bg-[var(--on-deep)]/10 text-[var(--on-deep)]' : 'text-[var(--deep-muted)]'
                      }`}
                    >
                      <span className={`flex h-5 w-5 items-center justify-center rounded-full border text-[length:var(--type-overline-size)] font-semibold ${state === 'done' ? 'border-[var(--deep-muted)] bg-[var(--deep-muted)] text-[var(--deep)]' : 'border-[var(--deep-muted)]'}`}>
                        {state === 'done' ? <Check className="h-3 w-3" strokeWidth={3} /> : i + 1}
                      </span>
                      {n}
                    </button>
                  </li>
                );
              })}
            </ol>
            <p className="mt-auto text-[length:var(--type-label-size)] leading-[var(--type-body-sm-line)] text-[var(--deep-muted)]">Everything stays on your daemon. Engines use your own CLI sign-ins; Legos never sees your keys.</p>
          </aside>
          <div className="relative flex min-w-0 flex-1 justify-center overflow-y-auto">
            <form key={step} onSubmit={(e) => { e.preventDefault(); if ((step > 0 && canContinue) || step === 5) void next(); }} className="animate-msg-rise flex w-full max-w-xl flex-col gap-5 px-8 pb-10 pt-16">
              {body}
              {error && <p role="alert" className="text-[length:var(--type-body-size)] text-[var(--danger)]">{error}</p>}
              {step > 0 && (
                <div className="flex items-center gap-2 pt-2">
                  {step < 5 && !(step === 3 && initial) && !(step === 3 && pairing) && (
                    <button type="button" className={ghost} onClick={() => { if (step === 4) setLeadAgentId(''); setStep(step - 1); }}><ArrowLeft className="h-4 w-4" /> Back</button>
                  )}
                  <span className="flex-1" />
                  <button type="submit" className={primary} disabled={pending || (step < 5 && !canContinue)}>
                    {label} {pending ? <Loader2 className="h-4 w-4 animate-spin" /> : <ArrowRight className="h-4 w-4" />}
                  </button>
                </div>
              )}
            </form>
          </div>
        </div>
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
    </div>
  );
}
