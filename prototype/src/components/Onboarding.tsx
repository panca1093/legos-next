import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { ArrowLeft, ArrowRight, BookOpen, Check, FileText, Folder, Link2, Loader2, Server, ShieldCheck, Terminal as TerminalIcon, X } from 'lucide-react';
import { GoalTypeIcon } from './GoalTypeIcon';
import { ENGINES } from '../data/initialData';
import { GOAL_TYPES, TYPE_NAME } from '../hooks/useGoalChats';
import type { ApprovalPolicy, EngineId, GoalType } from '../types/studio';

export type AgentRole = 'Builder' | 'Writer' | 'Researcher';
export type SourceKind = 'repo' | 'docs' | 'links' | 'files';

export interface OnboardingResult {
  types: GoalType[];
  daemonHost: string;
  agent: { name: string; role: AgentRole; engine: EngineId; policy: ApprovalPolicy; budgetUsd: number };
  space: { name: string; sources: SourceKind[]; repoName: string };
}

interface OnboardingProps {
  onFinish: (result: OnboardingResult) => void;
  onSkip: () => void;
}

const TYPE_BLURB: Record<GoalType, string> = {
  code: 'Changes that end in a pull request.',
  doc: 'Runbooks, RFCs, specs, release notes.',
  research: 'Answers with sources you can check.',
  decision: 'Options, trade-offs, a recorded call.',
  ops: 'Tickets, messages, rotations, cleanups.',
  data: 'Read-only queries, tables, charts.',
};

const ROLES: { role: AgentRole; name: string; blurb: string }[] = [
  { role: 'Builder', name: 'Bo', blurb: 'Code and systems, in a worktree.' },
  { role: 'Writer', name: 'Wren', blurb: 'Docs for a named audience.' },
  { role: 'Researcher', name: 'Nia', blurb: 'Sources, data, findings.' },
];

const SOURCES: { id: SourceKind; label: string; hint: string; icon: ReactNode }[] = [
  { id: 'repo', label: 'A repo', hint: 'Code goals get a worktree each', icon: <Folder className="h-4 w-4" /> },
  { id: 'docs', label: 'Docs', hint: 'Notion, Confluence, markdown', icon: <BookOpen className="h-4 w-4" /> },
  { id: 'links', label: 'Links', hint: 'Channels, dashboards', icon: <Link2 className="h-4 w-4" /> },
  { id: 'files', label: 'Files', hint: 'PDFs, CSVs, contracts', icon: <FileText className="h-4 w-4" /> },
];

const STEP_NAMES = ["What you'll hand off", 'Connect', 'Engines', 'First agent', 'First space'];

const field =
  'h-9 w-full rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] px-3 text-body text-[var(--ink)] placeholder:text-[var(--ink-muted)] focus:border-[var(--accent)] focus:outline-none';
const primary =
  'inline-flex items-center gap-2 rounded-ds-md bg-[var(--primary)] px-4 py-2 text-body font-medium text-[var(--on-primary)] transition-opacity hover:opacity-90 disabled:opacity-40 dark:bg-[var(--accent)] dark:text-[var(--on-accent)]';
const ghost =
  'inline-flex items-center gap-2 rounded-ds-md px-3 py-2 text-body font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]';

function Choice({ on, onClick, children, className = '' }: { on: boolean; onClick: () => void; children: ReactNode; className?: string }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onClick}
      className={`rounded-ds-md border p-3 text-left transition-colors ${
        on ? 'border-[var(--accent)] bg-[var(--accent-soft)] ring-1 ring-[var(--accent)]' : 'border-[var(--border-strong)] bg-[var(--surface)] hover:bg-[var(--surface-hover)]'
      } ${className}`}
    >
      {children}
    </button>
  );
}

function Segment<T extends string>({ label, value, onChange, options }: { label: string; value: T; onChange: (v: T) => void; options: { id: T; label: string }[] }) {
  return (
    <div role="group" aria-label={label} className="inline-flex gap-1 rounded-full border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-1">
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          aria-pressed={value === o.id}
          onClick={() => onChange(o.id)}
          className={`rounded-full px-3 py-1 text-label font-medium transition-colors ${
            value === o.id ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)] ring-1 ring-[var(--border-subtle)]' : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Label({ children }: { children: ReactNode }) {
  return <div className="mb-2 text-label font-medium text-[var(--ink-secondary)]">{children}</div>;
}

export function Onboarding({ onFinish, onSkip }: OnboardingProps) {
  const [step, setStep] = useState(0);
  const [types, setTypes] = useState<GoalType[]>(['code', 'doc']);
  const [where, setWhere] = useState<'local' | 'remote'>('local');
  const [probe, setProbe] = useState<'checking' | 'found'>('checking');
  const [address, setAddress] = useState('devbox.tail0b2.ts.net:7420');
  const [code, setCode] = useState<string[]>(['', '', '', '', '', '']);
  const [engines, setEngines] = useState<Record<EngineId, boolean>>({ claude: true, codex: true, gemini: false, pi: false, antigravity: false });
  const [role, setRole] = useState<AgentRole>('Researcher');
  const [name, setName] = useState('Nia');
  const [engine, setEngine] = useState<EngineId>('claude');
  const [policy, setPolicy] = useState<ApprovalPolicy>('ask');
  const [budget, setBudget] = useState(2);
  const [spaceName, setSpaceName] = useState('My first space');
  const [sources, setSources] = useState<SourceKind[]>(['docs']);
  const [repoName, setRepoName] = useState('my-first-repo');
  const headingRef = useRef<HTMLHeadingElement>(null);
  const codeRefs = useRef<(HTMLInputElement | null)[]>([]);

  useEffect(() => headingRef.current?.focus(), [step]);
  useEffect(() => {
    if (step !== 2 || where !== 'local') return;
    setProbe('checking');
    const t = window.setTimeout(() => setProbe('found'), 1000);
    return () => window.clearTimeout(t);
  }, [step, where]);

  const enabled = (Object.keys(engines) as EngineId[]).filter((e) => engines[e]);
  const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);
  const codeFull = code.every(Boolean);

  const finish = () =>
    onFinish({
      types,
      daemonHost: where === 'local' ? '127.0.0.1:7420' : address.trim(),
      agent: { name: name.trim() || 'Nia', role, engine: enabled.includes(engine) ? engine : enabled[0] ?? 'claude', policy, budgetUsd: budget },
      space: { name: spaceName.trim() || 'My first space', sources, repoName: repoName.trim() || 'my-first-repo' },
    });

  let body: ReactNode;
  if (step === 0) {
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Welcome</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">Hand off the work. Keep the decisions.</h1>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">
          Legos runs a small team of agents on your machine or your server. Tell them what done looks like. They plan, do the work, and stop when they need you.
        </p>
        <div className="grid gap-3 sm:grid-cols-3">
          {[
            ['01', 'Describe the goal', 'Code, a document, research, a decision, ops or data.'],
            ['02', 'Agents do the jobs', 'In the open. Watch, steer or walk away.'],
            ['03', 'You accept', 'Open the PR, publish, record, run, share.'],
          ].map(([n, t, d]) => (
            <div key={n} className="rounded-ds-md border border-[var(--border-subtle)] p-4 text-body leading-5 text-[var(--ink-secondary)]">
              <div className="font-mono text-mono-sm font-semibold text-[var(--accent)]">{n}</div>
              <div className="mt-1 font-semibold text-[var(--ink)]">{t}</div>
              {d}
            </div>
          ))}
        </div>
        <div className="flex items-center gap-3 pt-2">
          <button type="button" className={primary} onClick={() => setStep(1)}>Get started <ArrowRight className="h-4 w-4" /></button>
          <button type="button" className="text-body text-[var(--accent)] underline underline-offset-2" onClick={() => { setWhere('remote'); setStep(2); }}>I have a pairing code</button>
        </div>
      </>
    );
  } else if (step === 1) {
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Step 1 of 5</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">What will you hand off?</h1>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">Pick any. We'll suggest agents and examples to match. You can change this later.</p>
        <div className="grid gap-3 sm:grid-cols-3">
          {GOAL_TYPES.map((t) => (
            <Choice key={t} on={types.includes(t)} onClick={() => setTypes((l) => toggle(l, t))}>
              <span className="text-[var(--ink-muted)]"><GoalTypeIcon type={t} className="h-4 w-4" /></span>
              <div className="mt-2 text-body font-semibold text-[var(--ink)]">{TYPE_NAME[t]}</div>
              <div className="text-label leading-4 text-[var(--ink-muted)]">{TYPE_BLURB[t]}</div>
            </Choice>
          ))}
        </div>
      </>
    );
  } else if (step === 2) {
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Step 2 of 5</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">Where should agents run?</h1>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">
          The daemon does the work and keeps your spaces. This app is a window onto it, so you can close the laptop and approve from your phone.
        </p>
        <Segment label="Daemon location" value={where} onChange={setWhere} options={[{ id: 'local', label: 'This Mac' }, { id: 'remote', label: 'Remote server' }]} />
        {where === 'local' ? (
          <div className="flex items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
            <Server className="h-5 w-5 text-[var(--ink-muted)]" />
            <div className="min-w-0 flex-1">
              <div className="text-body font-semibold text-[var(--ink)]">legos daemon</div>
              <div className="font-mono text-mono-sm text-[var(--ink-muted)]">{probe === 'found' ? '127.0.0.1:7420 · v0.4.2 · ~/.legos' : 'Looking on 127.0.0.1:7420…'}</div>
            </div>
            {probe === 'found' ? (
              <span className="flex items-center gap-1 text-label font-medium text-[var(--ok)]"><Check className="h-3.5 w-3.5" /> Running</span>
            ) : (
              <span className="flex items-center gap-1 text-label text-[var(--accent)]"><Loader2 className="h-3.5 w-3.5 animate-spin" /> Checking</span>
            )}
          </div>
        ) : (
          <div className="space-y-4">
            <div>
              <Label>Server address</Label>
              <input className={`${field} font-mono`} value={address} onChange={(e) => setAddress(e.target.value)} aria-label="Server address" />
            </div>
            <div>
              <Label>Pairing code</Label>
              <div className="flex gap-2">
                {code.map((c, i) => (
                  <input
                    key={i}
                    ref={(el) => { codeRefs.current[i] = el; }}
                    value={c}
                    maxLength={1}
                    aria-label={`Code character ${i + 1}`}
                    onChange={(e) => {
                      const next = [...code];
                      next[i] = e.target.value.toUpperCase();
                      setCode(next);
                      if (e.target.value) codeRefs.current[i + 1]?.focus();
                    }}
                    onKeyDown={(e) => { if (e.key === 'Backspace' && !code[i]) codeRefs.current[i - 1]?.focus(); }}
                    className="h-11 w-10 rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] text-center font-mono text-title font-semibold text-[var(--ink)] focus:border-[var(--accent)] focus:outline-none"
                  />
                ))}
              </div>
              <p className="mt-2 text-label text-[var(--ink-muted)]">Run <span className="font-mono">legos pair</span> on the server. Codes expire after 10 minutes.</p>
            </div>
          </div>
        )}
      </>
    );
  } else if (step === 3) {
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Step 3 of 5</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">Engines we found</h1>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">
          Engines are the CLIs agents think with, spoken to over ACP. They use your own sign-ins. Any agent can swap engine later.
        </p>
        <div className="space-y-2">
          {(Object.keys(ENGINES) as EngineId[]).map((id) => {
            const e = ENGINES[id];
            return (
              <div key={id} className="flex items-center gap-3 rounded-ds-md border border-[var(--border-subtle)] p-3">
                <TerminalIcon className="h-4 w-4 text-[var(--ink-muted)]" />
                <div className="min-w-0 flex-1">
                  <div className="text-body font-semibold text-[var(--ink)]">{e.name}</div>
                  <div className="font-mono text-mono-sm text-[var(--ink-muted)]">{e.cmd} · {e.statusNote}</div>
                </div>
                <span className={`text-label font-medium ${e.healthy ? 'text-[var(--ok)]' : 'text-[var(--warn)]'}`}>{e.healthy ? (e.beta ? 'Beta' : 'Detected') : 'Degraded'}</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={engines[id]}
                  aria-label={`Use ${e.name}`}
                  onClick={() => setEngines((s) => ({ ...s, [id]: !s[id] }))}
                  className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${engines[id] ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'}`}
                >
                  <span className={`absolute top-0.5 h-4 w-4 rounded-full bg-[var(--surface)] transition-[left] ${engines[id] ? 'left-[18px]' : 'left-0.5'}`} />
                </button>
              </div>
            );
          })}
        </div>
      </>
    );
  } else if (step === 4) {
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Step 4 of 5</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">Your first agent</h1>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">Rhea, the planner, comes with every space. Add someone to do the work.</p>
        <div className="grid gap-3 sm:grid-cols-3">
          {ROLES.map((r) => (
            <Choice key={r.role} on={role === r.role} onClick={() => { setRole(r.role); setName(r.name); }}>
              <div className="text-body font-semibold text-[var(--ink)]">{r.role}</div>
              <div className="text-label leading-4 text-[var(--ink-muted)]">{r.blurb}</div>
            </Choice>
          ))}
        </div>
        <div className="grid gap-4 sm:grid-cols-2">
          <div><Label>Name</Label><input className={field} value={name} onChange={(e) => setName(e.target.value)} aria-label="Agent name" /></div>
          <div>
            <Label>Engine</Label>
            <Segment label="Engine" value={engine} onChange={setEngine} options={(enabled.length ? enabled : (['claude'] as EngineId[])).map((id) => ({ id, label: ENGINES[id].name }))} />
          </div>
          <div>
            <Label>Before acting</Label>
            <Segment label="Policy" value={policy} onChange={setPolicy} options={[{ id: 'ask', label: 'Ask first' }, { id: 'allow-tests', label: 'Allow tests' }, { id: 'read-only', label: 'Read-only' }]} />
          </div>
          <div>
            <Label>Budget per goal</Label>
            <Segment label="Budget" value={String(budget)} onChange={(v) => setBudget(Number(v))} options={['1', '2', '5', '10'].map((v) => ({ id: v, label: `$${v}` }))} />
          </div>
        </div>
      </>
    );
  } else if (step === 5) {
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Step 5 of 5</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">Open a space</h1>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">
          A space is a working context: whatever agents may read for one area of work. A repo, docs, links and files, or nothing at all.
        </p>
        <div><Label>Space name</Label><input className={field} value={spaceName} onChange={(e) => setSpaceName(e.target.value)} aria-label="Space name" /></div>
        <div>
          <Label>Sources (optional)</Label>
          <div className="grid gap-3 sm:grid-cols-4">
            {SOURCES.map((s) => (
              <Choice key={s.id} on={sources.includes(s.id)} onClick={() => setSources((l) => toggle(l, s.id))}>
                <span className="text-[var(--ink-muted)]">{s.icon}</span>
                <div className="mt-2 text-body font-semibold text-[var(--ink)]">{s.label}</div>
                <div className="text-label leading-4 text-[var(--ink-muted)]">{s.hint}</div>
              </Choice>
            ))}
          </div>
        </div>
        {sources.includes('repo') ? (
          <div><Label>Repository name</Label><input className={`${field} font-mono`} value={repoName} onChange={(e) => setRepoName(e.target.value)} aria-label="Repository name" /></div>
        ) : null}
        <p className="flex items-start gap-2 text-label text-[var(--ink-muted)]"><ShieldCheck className="mt-1 h-3.5 w-3.5 shrink-0" />Code goals work in their own worktree, so main stays untouched until a PR is merged.</p>
      </>
    );
  } else {
    const picked = types.map((t) => TYPE_NAME[t].toLowerCase()).join(', ');
    body = (
      <>
        <p className="font-mono text-overline font-semibold uppercase tracking-wider text-[var(--accent)]">Ready</p>
        <h1 ref={headingRef} tabIndex={-1} className="font-display text-display font-semibold leading-9 tracking-tight outline-none">Your studio is set up.</h1>
        <ul className="divide-y divide-[var(--border-subtle)] rounded-ds-md border border-[var(--border-subtle)] text-body">
          {[
            [`Daemon ${where === 'local' ? 'on this Mac' : 'paired'}`, where === 'local' ? '127.0.0.1:7420' : address],
            [`${enabled.length} ${enabled.length === 1 ? 'engine' : 'engines'}`, enabled.map((e) => ENGINES[e].name).join(' · ')],
            [`${name || 'Nia'} (${role.toLowerCase()}) joins Rhea`, `${ENGINES[enabled.includes(engine) ? engine : enabled[0] ?? 'claude'].name} · $${budget} per goal`],
            [`Space ${spaceName || 'My first space'}`, sources.length ? sources.join(' · ') : 'empty, for planning'],
          ].map(([a, b]) => (
            <li key={a} className="flex items-center gap-3 px-4 py-3">
              <Check className="h-4 w-4 shrink-0 text-[var(--ok)]" />
              <span className="font-medium text-[var(--ink)]">{a}</span>
              <span className="ml-auto truncate font-mono text-mono-sm text-[var(--ink-muted)]">{b}</span>
            </li>
          ))}
        </ul>
        <p className="text-body leading-6 text-[var(--ink-secondary)]">
          You'll land in your chat with Rhea. Say what should be true in {spaceName || 'My first space'} when you're done: {picked || 'anything'}.
        </p>
      </>
    );
  }

  const canContinue =
    (step === 1 && types.length > 0) ||
    (step === 2 && (where === 'local' ? probe === 'found' : Boolean(address.trim()) && codeFull)) ||
    (step === 3 && enabled.length > 0) ||
    (step === 4 && Boolean(name.trim())) ||
    (step === 5 && Boolean(spaceName.trim()));

  return (
    <OnboardingFrame
      steps={STEP_NAMES.map((label, i) => ({
        label,
        state: step === 6 || step - 1 > i ? 'done' : step - 1 === i ? 'current' : 'todo',
        onClick: step === 6 ? undefined : () => setStep(i + 1),
      }))}
      note="Everything stays on your daemon. Engines use your own CLI sign-ins; Legos never sees your keys."
      onSkip={onSkip}
    >
          <div key={step} className="animate-msg-rise flex w-full max-w-xl flex-col gap-5 px-8 pb-10 pt-16">
            {body}
            {step > 0 ? (
              <div className="flex items-center gap-2 pt-2">
                {step < 6 ? (
                  <button type="button" className={ghost} onClick={() => setStep(step - 1)}><ArrowLeft className="h-4 w-4" /> Back</button>
                ) : null}
                <span className="flex-1" />
                {step < 5 ? (
                  <button type="button" className={primary} disabled={!canContinue} onClick={() => setStep(step + 1)}>
                    {step === 2 ? (where === 'local' ? 'Use this Mac' : 'Pair') : 'Continue'} <ArrowRight className="h-4 w-4" />
                  </button>
                ) : step === 5 ? (
                  <button type="button" className={primary} disabled={!canContinue} onClick={() => setStep(6)}>
                    {sources.length ? 'Create space' : 'Create empty space'} <ArrowRight className="h-4 w-4" />
                  </button>
                ) : (
                  <button type="button" className={primary} onClick={finish}>
                    Open {spaceName || 'My first space'} <ArrowRight className="h-4 w-4" />
                  </button>
                )}
              </div>
            ) : null}
          </div>
    </OnboardingFrame>
  );
}

export interface FrameStep {
  label: string;
  state: 'done' | 'current' | 'todo';
  onClick?: () => void;
}

/** The onboarding window: the deep step panel on the left, the step content on the right. */
export function OnboardingFrame({ steps, note, onSkip, children }: { steps: FrameStep[]; note: string; onSkip: () => void; children: ReactNode }) {
  return (
    <div role="dialog" aria-modal="true" aria-label="Set up Legos Studio" className="fixed inset-0 z-50 bg-[var(--canvas)] p-3 text-body text-[var(--ink)]">
      <div className="flex h-full overflow-hidden rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)]">
        <aside className="hidden w-72 shrink-0 flex-col gap-8 bg-[var(--deep)] p-6 text-[var(--on-deep)] md:flex">
          <div className="font-display text-body font-semibold">Legos Studio</div>
          <ol className="space-y-1">
            {steps.map(({ label, state, onClick }, i) => (
              <li key={label}>
                <button
                  type="button"
                  disabled={state === 'todo' || !onClick}
                  onClick={onClick}
                  aria-current={state === 'current' ? 'step' : undefined}
                  className={`flex w-full items-center gap-3 rounded-ds-md px-3 py-2 text-left text-body transition-colors disabled:cursor-default ${
                    state === 'current' ? 'bg-[color-mix(in_srgb,var(--on-deep)_10%,transparent)] text-[var(--on-deep)]' : 'text-[var(--deep-muted)]'
                  }`}
                >
                  <span className={`flex h-5 w-5 items-center justify-center rounded-full border text-label font-semibold ${state === 'done' ? 'border-[var(--deep-muted)] bg-[var(--deep-muted)] text-[var(--deep)]' : 'border-[var(--deep-muted)]'}`}>
                    {state === 'done' ? <Check className="h-3 w-3" strokeWidth={3} /> : i + 1}
                  </span>
                  {label}
                </button>
              </li>
            ))}
          </ol>
          <p className="mt-auto text-label leading-[var(--type-label-line)] text-[var(--deep-muted)]">{note}</p>
        </aside>

        <div className="relative flex min-w-0 flex-1 justify-center overflow-y-auto">
          <button type="button" onClick={onSkip} className="absolute right-4 top-4 inline-flex items-center gap-1 rounded-ds-md px-3 py-2 text-label font-medium text-[var(--ink-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)]">
            Skip for now <X className="h-3.5 w-3.5" />
          </button>
          {children}
        </div>
      </div>
    </div>
  );
}
