import { AlertTriangle, Check, FileCode2, Loader2, Server, Send, Flag } from 'lucide-react';
import type { ReactNode } from 'react';
import { AgentIcon } from './AgentIcon';
import { GoalTypeIcon } from './GoalTypeIcon';
import { DELIVERABLE_LABEL, OPS_ACTIONS, TYPE_NAME, slugify } from '../hooks/useGoalChats';
import type { AgentProfile, GoalEntry, SpaceGoal, WorkspaceSpace } from '../types/studio';

type QuestionEntry = Extract<GoalEntry, { kind: 'question' }>;

interface DeliverableTabProps {
  space: WorkspaceSpace;
  goal: SpaceGoal;
  agents: AgentProfile[];
  /** The goal's open question, if Rhea is waiting for an answer. */
  question?: QuestionEntry;
  onAnswer: (entryId: string, optionId: string) => void;
  onToggleAction: (key: string) => void;
  onOpenSession: () => void;
}

const TITLE: Record<SpaceGoal['type'], string> = {
  code: 'Changes',
  doc: 'Draft',
  research: 'Findings',
  decision: 'Options',
  ops: 'Actions',
  data: 'Result',
};

const card = 'rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)]';
const body = 'text-body leading-6 text-[var(--ink-secondary)]';

/* ---------- views, one per goal type ---------- */

function ChangesView({ goal }: { goal: SpaceGoal }) {
  const repo = goal.repoName ?? 'repo';
  const slug = slugify(goal.title);
  const files = [
    [`internal/${slug}.go`, '+38'],
    [`internal/${slug}_test.go`, '+27'],
    ['routes/api.go', '+1 −1'],
  ];
  const lines: [string, string, string][] = [
    ['41', ' ', 'func (h *Handler) Create(w http.ResponseWriter, r *http.Request) {'],
    ['42', '+', '\tkey := r.Header.Get("Idempotency-Key")'],
    ['43', '+', '\tif key != "" {'],
    ['44', '+', '\t\tif res, ok := h.keys.Get(r.Context(), key); ok {'],
    ['45', '+', '\t\t\treturn replay(w, res)'],
    ['46', '+', '\t\t}'],
    ['47', '+', '\t}'],
    ['48', '−', '\treq, err := decode(r)'],
    ['48', '+', '\treq, err := decode(r.Body)'],
  ];
  return (
    <div className="space-y-4">
      <div className={`${card} divide-y divide-[var(--border-subtle)]`}>
        {files.map(([f, n]) => (
          <div key={f} className="flex items-center gap-2 px-3 py-2 font-mono text-mono text-[var(--ink-secondary)]">
            <FileCode2 className="h-3.5 w-3.5 text-[var(--ink-muted)]" />
            <span className="min-w-0 flex-1 truncate">{repo}/{f}</span>
            <span className="text-[var(--ok)]">{n}</span>
          </div>
        ))}
      </div>
      <div className={`${card} overflow-hidden font-mono text-mono leading-5`}>
        <div className="border-b border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-3 py-2 text-label text-[var(--ink)]">
          {repo}/internal/{slug}.go
        </div>
        {lines.map(([n, sign, code], i) => (
          <div
            key={i}
            className={`flex whitespace-pre ${sign === '+' ? 'bg-[var(--ok-soft)]' : sign === '−' ? 'bg-[var(--err-soft)]' : ''}`}
          >
            <span className="w-9 shrink-0 select-none pr-2 text-right text-[var(--ink-muted)]">{n}</span>
            <span className={`w-4 shrink-0 select-none ${sign === '+' ? 'text-[var(--ok)]' : sign === '−' ? 'text-[var(--err)]' : 'text-[var(--ink-muted)]'}`}>{sign}</span>
            <span className="text-[var(--ink)]">{code}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function DraftView({ goal, space, agents }: { goal: SpaceGoal; space: WorkspaceSpace; agents: AgentProfile[] }) {
  const iris = agents.find((a) => a.id === 'iris') ?? agents[0];
  return (
    <article className={`${card} space-y-3 p-6`}>
      <h3 className="font-display text-title font-semibold text-[var(--ink)]">{goal.title}</h3>
      <p className={body}>
        For <b className="font-semibold text-[var(--ink)]">on-call engineers</b> in {space.name}. Use this when the alert fires or a customer reports the problem after 2 hours.
      </p>
      <h4 className="pt-1 text-body font-semibold text-[var(--ink)]">1. Detect</h4>
      <p className={body}>
        Open the dashboard. Above 2% failures for 10 minutes is an incident; below that, handle it per case.
      </p>
      <h4 className="pt-1 text-body font-semibold text-[var(--ink)]">2. Act</h4>
      <ol className={`${body} list-decimal space-y-1 pl-5`}>
        <li>
          Check the partner status page. If it is degraded,{' '}
          <del className="text-[var(--ink-muted)] decoration-[var(--err)]">wait</del>{' '}
          <ins className="border-b border-[var(--ok)] bg-[var(--ok-soft)] no-underline">pause the queue</ins> and post in the incident channel.
        </li>
        <li>Retry once per item. Never retry an item in an unknown state; escalate it.</li>
      </ol>
      <div className="flex gap-3 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-body leading-5 text-[var(--ink-secondary)]">
        <AgentIcon agent={iris} size="xs" showTooltip={false} />
        <span>
          <b className="font-semibold text-[var(--ink)]">Iris:</b> Step 2.2 is the one people get wrong, so I moved it up from the appendix.
        </span>
      </div>
      <h4 className="pt-1 text-body font-semibold text-[var(--ink)]">3. Escalate</h4>
      <p className={body}>
        Owner: on-call → partner contact → head of the team after 60 minutes.{' '}
        <ins className="border-b border-[var(--ok)] bg-[var(--ok-soft)] no-underline">Post updates every 30 minutes.</ins>
      </p>
    </article>
  );
}

function FindingsView() {
  const rows: [string, string, string, number[]][] = [
    ['Mandiri', 'Supports real-time payout', 'High', [1, 3]],
    ['BCA', 'Supports real-time payout', 'High', [2, 3]],
    ['BNI', 'Supports real-time payout, lower limit', 'Medium', [3]],
    ['Bank Jago', 'Not on the participant list', 'Unknown', []],
  ];
  return (
    <div className="space-y-4">
      <div className={`${card} overflow-hidden`}>
        <table className="w-full text-left text-body">
          <thead className="bg-[var(--surface-subtle)] text-label text-[var(--ink-muted)]">
            <tr>
              <th className="px-3 py-2 font-medium">Partner</th>
              <th className="px-3 py-2 font-medium">Finding</th>
              <th className="px-3 py-2 font-medium">Confidence</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {rows.map(([a, b, c, srcs]) => (
              <tr key={a}>
                <td className="px-3 py-2 font-semibold text-[var(--ink)]">{a}</td>
                <td className="px-3 py-2 text-[var(--ink-secondary)]">
                  {b}
                  {srcs.map((n) => (
                    <span key={n} className="ml-1 rounded-ds-xs bg-[var(--accent-soft)] px-1 font-mono text-mono-sm font-semibold text-[var(--accent)]">{n}</span>
                  ))}
                </td>
                <td className={`px-3 py-2 ${c === 'Unknown' ? 'font-medium text-[var(--warn)]' : 'text-[var(--ink-secondary)]'}`}>{c}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="flex gap-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-body leading-5 text-[var(--ink-secondary)]">
        <AlertTriangle className="mt-1 h-3.5 w-3.5 shrink-0 text-[var(--warn)]" />
        <span>Bank Jago is not on the list I found and the contract does not mention it. I did not guess; ask their contact.</span>
      </div>
      <ol className="space-y-1 text-label text-[var(--ink-secondary)]">
        {['Partner contract §7.2 (space docs)', 'Partner API documentation', 'Central bank participant list'].map((s, i) => (
          <li key={s} className="flex gap-2">
            <span className="rounded-ds-xs bg-[var(--accent-soft)] px-1 font-mono text-mono-sm font-semibold text-[var(--accent)]">{i + 1}</span>
            {s}
          </li>
        ))}
      </ol>
    </div>
  );
}

function OptionsView() {
  const options: [string, string, [string, string][]][] = [
    ['Adopt the proposal', 'Recommended', [['Cost', '$380 / mo'], ['Ops load', 'Low: fully managed'], ['Effort', '~2 weeks, dual-write'], ['Way back', 'Keep the old path for 30 days']]],
    ['Keep the current approach', '', [['Cost', '$1,140 / mo'], ['Ops load', 'High: you run it'], ['Effort', 'None'], ['Way back', '—']]],
  ];
  return (
    <div className="space-y-4">
      <div className="grid gap-3 @xl:grid-cols-2">
        {options.map(([name, tag, rows]) => (
          <div key={name} className={`${card} space-y-3 p-4 ${tag ? 'ring-1 ring-[var(--accent)]' : ''}`}>
            <div className="flex flex-wrap items-center justify-between gap-1">
              <span className="text-body font-semibold text-[var(--ink)]">{name}</span>
              {tag ? <span className="font-mono text-overline font-semibold uppercase tracking-wide text-[var(--accent)]">{tag}</span> : null}
            </div>
            <dl className="space-y-2 text-body">
              {rows.map(([k, v]) => (
                <div key={k} className="flex justify-between gap-3">
                  <dt className="text-[var(--ink-muted)]">{k}</dt>
                  <dd className="text-right text-[var(--ink)]">{v}</dd>
                </div>
              ))}
            </dl>
          </div>
        ))}
      </div>
      <p className={body}>
        <b className="font-semibold text-[var(--ink)]">Deciding factor: operational load.</b> Two incidents last quarter cost about 9 engineer-hours and the current setup uses 4% of its capacity. Switch back if strict ordering becomes a requirement.
      </p>
    </div>
  );
}

function ActionsView({ goal, onToggle }: { goal: SpaceGoal; onToggle: (key: string) => void }) {
  const done = goal.status === 'done';
  const items: Record<string, { icon: ReactNode; title: string; detail?: string; preview?: string }> = {
    a1: { icon: <Server className="h-3.5 w-3.5" />, title: 'Apply the change in the target system', detail: 'Dry run passed · 3 resources · 0 conflicts' },
    a2: { icon: <Flag className="h-3.5 w-3.5" />, title: `Create a ticket to track: ${goal.title}`, detail: 'LOAN · assignee Kai · due in 2 days' },
    a3: { icon: <Send className="h-3.5 w-3.5" />, title: 'Tell the team in #billing-ops', preview: `Heads up: ${goal.title.toLowerCase()} runs today. No downtime expected. Ping @kai if anything looks off.` },
  };
  return (
    <div className={`${card} divide-y divide-[var(--border-subtle)]`}>
      {OPS_ACTIONS.map((k) => {
        const it = items[k];
        const on = !!goal.selection?.[k];
        return (
          <label key={k} className="flex cursor-pointer gap-3 px-4 py-3">
            {done ? (
              <span className={`mt-1 ${on ? 'text-[var(--ok)]' : 'text-[var(--ink-muted)]'}`} aria-label={on ? 'Ran' : 'Skipped'}>
                {on ? <Check className="h-4 w-4" /> : '–'}
              </span>
            ) : (
              <input type="checkbox" checked={on} onChange={() => onToggle(k)} aria-label={it.title} className="mt-1 accent-[var(--accent-bright)]" />
            )}
            <div className="min-w-0 flex-1 space-y-1">
              <div className="flex items-center gap-2 text-body font-semibold text-[var(--ink)]">
                <span className="text-[var(--ink-muted)]">{it.icon}</span>
                {it.title}
                {done ? <span className="ml-auto font-mono text-mono-sm font-normal text-[var(--ink-muted)]">{on ? 'ran' : 'skipped'}</span> : null}
              </div>
              {it.detail ? <div className="font-mono text-mono-sm text-[var(--ink-muted)]">{it.detail}</div> : null}
              {it.preview ? <div className="rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-3 text-body-sm leading-5 text-[var(--ink)]">{it.preview}</div> : null}
            </div>
          </label>
        );
      })}
    </div>
  );
}

function ResultView() {
  const rows: [string, number, number][] = [['Mandiri', 812.4, 3120], ['BCA', 604.2, 2388], ['BNI', 291.7, 1204], ['Bank Jago', 131.8, 566]];
  const max = rows[0][1];
  const total = rows.reduce((s, r) => s + r[1], 0);
  return (
    <div className="space-y-4">
      <pre className={`${card} overflow-x-auto p-3 font-mono text-mono leading-5 text-[var(--ink)]`}>
{`SELECT p.name AS partner, SUM(le.amount) AS total, COUNT(*) AS items
FROM ledger_entries le JOIN partners p ON p.id = le.partner_id
WHERE le.posted_at >= '2026-11-01' AND le.posted_at < '2026-12-01'
GROUP BY 1 ORDER BY 2 DESC;  -- read-only replica · 12.8 s`}
      </pre>
      <div className={`${card} space-y-2 p-4`} role="img" aria-label="Total by partner, bar chart">
        {rows.map(([name, v]) => (
          <div key={name} className="grid grid-cols-[88px_1fr_80px] items-center gap-3 text-label">
            <span className="text-[var(--ink-secondary)]">{name}</span>
            <span className="h-2.5 overflow-hidden rounded-ds-xs bg-[var(--surface-hover)]">
              <span className="block h-full rounded-ds-xs bg-[var(--accent-bright)]" style={{ width: `${(v / max) * 100}%` }} />
            </span>
            <span className="text-right font-mono tabular-nums text-[var(--ink)]">{v.toFixed(1)} m</span>
          </div>
        ))}
      </div>
      <div className={`${card} overflow-hidden`}>
        <table className="w-full text-body">
          <thead className="bg-[var(--surface-subtle)] text-label text-[var(--ink-muted)]">
            <tr>
              <th className="px-3 py-2 text-left font-medium">Partner</th>
              <th className="px-3 py-2 text-right font-medium">Total</th>
              <th className="px-3 py-2 text-right font-medium">Items</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)] font-mono tabular-nums">
            {rows.map(([n, v, c]) => (
              <tr key={n}>
                <td className="px-3 py-2 font-sans text-[var(--ink)]">{n}</td>
                <td className="px-3 py-2 text-right">{v.toFixed(1)} m</td>
                <td className="px-3 py-2 text-right">{c.toLocaleString('en')}</td>
              </tr>
            ))}
            <tr className="font-semibold">
              <td className="px-3 py-2 font-sans">Total</td>
              <td className="px-3 py-2 text-right">{total.toFixed(1)} m</td>
              <td className="px-3 py-2 text-right">7,278</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p className="text-label text-[var(--ink-muted)]">Matches the close report to the unit.</p>
    </div>
  );
}

/* ---------- the tab ---------- */

export function DeliverableTab({ space, goal, agents, question, onAnswer, onToggleAction, onOpenSession }: DeliverableTabProps) {
  const worker = agents.find((a) => a.id === goal.agentId) ?? agents[0];
  const live = goal.status === 'running';
  const waiting = goal.status === 'review';

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-6 py-3">
        <div className="flex min-w-0 items-center gap-3">
          <span className="text-[var(--ink-muted)]">
            <GoalTypeIcon type={goal.type} className="h-4 w-4" />
          </span>
          <h2 className="font-display truncate text-body font-semibold text-[var(--ink)]">
            {TITLE[goal.type]} · {goal.title}
          </h2>
        </div>
        <div className="flex items-center gap-3 text-label">
          {live ? (
            <span className="flex items-center gap-2 text-[var(--ink-muted)]">
              <Loader2 className="h-3 w-3 animate-spin text-[var(--accent)]" />
              {worker.name} is working · updates live
            </span>
          ) : waiting ? (
            <span className="font-medium text-[var(--warn)]">Ready for your review</span>
          ) : goal.status === 'done' ? (
            <span className="font-medium text-[var(--ok)]">Accepted</span>
          ) : (
            <span className="text-[var(--ink-muted)]">Not started</span>
          )}
          {goal.sessionId ? (
            <button type="button" onClick={onOpenSession} className="font-medium text-[var(--accent)] hover:underline">
              {worker.name}’s session
            </button>
          ) : null}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
        <div className={`@container mx-auto max-w-3xl ${live ? 'opacity-70' : ''}`}>
          {goal.status === 'proposed' || goal.status === 'discarded' ? (
            <div className={`${card} p-6 text-body text-[var(--ink-muted)]`}>
              The {DELIVERABLE_LABEL[goal.type]} appears here once {worker.name} starts. {TYPE_NAME[goal.type]} goals end with an accept step you control.
            </div>
          ) : goal.type === 'code' ? (
            <ChangesView goal={goal} />
          ) : goal.type === 'doc' ? (
            <DraftView goal={goal} space={space} agents={agents} />
          ) : goal.type === 'research' ? (
            <FindingsView />
          ) : goal.type === 'decision' ? (
            <OptionsView />
          ) : goal.type === 'ops' ? (
            <ActionsView goal={goal} onToggle={onToggleAction} />
          ) : (
            <ResultView />
          )}
        </div>
      </div>

      {question && !question.answeredId ? (
        <div className="flex flex-wrap items-center gap-2 border-t border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-6 py-3">
          <span className="mr-1 text-label font-medium text-[var(--warn)]">Waiting on you</span>
          {question.options.map((o) => (
            <button
              key={o.id}
              type="button"
              onClick={() => onAnswer(question.id, o.id)}
              className={
                o.recommended
                  ? 'rounded-ds-md bg-[var(--accent)] px-4 py-2 text-label font-medium text-[var(--on-accent)] transition-colors hover:bg-[var(--accent-bright)] dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]'
                  : 'rounded-ds-md border border-[var(--border-strong)] bg-[var(--surface)] px-3 py-2 text-label font-medium text-[var(--ink)] transition-colors hover:bg-[var(--surface-hover)]'
              }
            >
              {o.label}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
