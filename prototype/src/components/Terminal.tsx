import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { MessageSquare, SquareTerminal } from 'lucide-react';
import type { HealthzLogEntry, SessionRecord } from '../types/studio';

type Line = { tone?: 'prompt' | 'muted' | 'ok' | 'warn' | 'err'; text: string };

const TONE: Record<NonNullable<Line['tone']>, string> = {
  prompt: 'text-[var(--accent)]',
  muted: 'text-[var(--ink-muted)]',
  ok: 'text-[var(--ok)]',
  warn: 'text-[var(--warn)]',
  err: 'text-[var(--err)]',
};

function Lines({ lines }: { lines: Line[] }) {
  return (
    <>
      {lines.map((l, i) => (
        <div key={i} className={l.tone ? TONE[l.tone] : undefined}>
          {l.text || ' '}
        </div>
      ))}
    </>
  );
}

/* ---------- Chat | Terminal toggle ---------- */

export type SessionView = 'chat' | 'terminal';

export function ChatTerminalToggle({ value, onChange }: { value: SessionView; onChange: (v: SessionView) => void }) {
  const opts = [
    { id: 'chat' as const, label: 'Chat', Icon: MessageSquare },
    { id: 'terminal' as const, label: 'Terminal', Icon: SquareTerminal },
  ];
  return (
    <div role="group" aria-label="Session view" className="flex items-center rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-1">
      {opts.map(({ id, label, Icon }) => (
        <button
          key={id}
          type="button"
          aria-pressed={value === id}
          onClick={() => onChange(id)}
          title={`Show as ${label.toLowerCase()}`}
          className={`flex h-6 items-center gap-1 rounded-ds-sm px-2 text-label font-medium transition-colors ${
            value === id
              ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)] ring-1 ring-[var(--border-subtle)]'
              : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
          }`}
        >
          <Icon className="h-3 w-3" />
          {label}
        </button>
      ))}
    </div>
  );
}

/* ---------- a session shown as the agent's CLI output ---------- */

const HEALTHZ_LINES: Partial<Record<HealthzLogEntry['kind'], Line[]>> = {
  started: [{ tone: 'muted', text: '$ git worktree add .legos/wt/kai-healthz -b job/kai-healthz main' }, { text: 'Preparing worktree (new branch job/kai-healthz)' }],
  kaiWork: [
    { tone: 'muted', text: '$ codex --cd .legos/wt/kai-healthz' },
    { text: '› read handlers/router.go' },
    { text: '› edit handlers/health.go (+12)' },
    { text: '› write handlers/health_test.go (+38)' },
  ],
  approval: [{ tone: 'warn', text: '? Run `go test ./...` in job/kai-healthz   [waiting for approval in Legos]' }],
  kaiStopped: [{ tone: 'err', text: '✕ go test denied · Kai stopped and asked for direction' }],
  kaiTest: [{ tone: 'prompt', text: '$ go test ./...' }, { tone: 'ok', text: 'ok   payments-api/handlers   0.412s' }],
  irisReview: [{ tone: 'muted', text: '$ claude --read-only review job/kai-healthz' }, { text: '› note handlers/health.go:9 — 503 path untested' }],
  kaiFix: [{ text: '› edit handlers/health_test.go (+14)' }, { tone: 'ok', text: 'ok   payments-api/handlers   0.437s' }],
  goalMet: [{ tone: 'ok', text: '✓ goal met · all checks passed' }],
  merged: [{ tone: 'muted', text: '$ git merge --squash job/kai-healthz' }, { tone: 'ok', text: '✓ merged into main' }],
};

function sessionLines(session: SessionRecord, healthzLog: HealthzLogEntry[], agentName: string): Line[] {
  const lines: Line[] = [{ tone: 'muted', text: `# ${agentName} · ${session.repoName ?? 'direct'}${session.branch ? ` · ${session.branch}` : ''}` }];
  if (session.kind === 'healthz') {
    for (const entry of healthzLog) {
      if (entry.kind === 'user' && entry.text) lines.push({ tone: 'prompt', text: `> ${entry.text}` });
      lines.push(...(HEALTHZ_LINES[entry.kind] ?? []));
    }
    return lines;
  }
  for (const m of session.messages) {
    if (m.sender === 'user') lines.push({ tone: 'prompt', text: `> ${m.text}` });
    for (const t of m.tools ?? []) {
      lines.push({ tone: t.kind === 'execute' ? 'muted' : undefined, text: `${t.kind === 'execute' ? '$' : '›'} ${t.title}${t.duration ? `  (${t.duration})` : ''}` });
      if (t.output) lines.push({ text: t.output });
    }
    if (m.sender !== 'user') lines.push({ text: m.text }, { text: '' });
  }
  return lines;
}

interface SessionTerminalProps {
  session: SessionRecord;
  healthzLog: HealthzLogEntry[];
  agentName: string;
  toggle: ReactNode;
}

export function SessionTerminal({ session, healthzLog, agentName, toggle }: SessionTerminalProps) {
  const lines = useMemo(() => sessionLines(session, healthzLog, agentName), [session, healthzLog, agentName]);
  const endRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' });
  }, [lines.length]);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-6 py-3">
        <h2 className="font-display truncate text-body font-semibold text-[var(--ink)]">{session.title}</h2>
        {toggle}
      </div>
      <div className="min-h-0 flex-1 overflow-auto bg-[var(--surface)] px-5 py-4 font-mono text-mono leading-[var(--type-mono-line)] whitespace-pre-wrap text-[var(--ink)]">
        <Lines lines={lines} />
        <div ref={endRef} className="mt-1 inline-block h-3.5 w-2 animate-pulse bg-[var(--ink)] align-middle" />
      </div>
    </div>
  );
}
