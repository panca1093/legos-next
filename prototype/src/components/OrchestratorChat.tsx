import { useContext, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { AlertCircle, Check, ExternalLink, FolderGit2, FolderOpen, GitPullRequest, HelpCircle, ListChecks, Loader2, MessageSquareText, Monitor, Server, Shield, Sparkles, Target, TerminalSquare, X } from 'lucide-react';
import { AgentFigure, FigureOutfitContext } from './AgentFigure';
import { Composer, ComposerChip, ComposerMenu, QuickReplies } from './Composer';
import { BTN } from './OnboardingV3';

export type Client = 'app' | 'web';
export type ChatState = 'greeting' | 'task' | 'about' | 'proposal' | 'revise' | 'repo' | 'repo-picked' | 'agent' | 'approval' | 'done';
/** What the opening chat hands to the studio on exit: the goal it started, and whether to run the studio tour. */
export interface OpeningResult {
  goal?: { title: string; space: string; repo: string; reviewer: boolean };
  tour?: boolean;
}

interface Proposal {
  title: string;
  outcome: string;
  scope: string[];
  done: string[];
  needsRepo: boolean;
  space: string;
}
type Status = 'open' | 'revising' | 'accepted' | 'revised' | 'declined';
type Entry =
  | { id: number; kind: 'agent'; text: ReactNode }
  | { id: number; kind: 'user'; text: string }
  | { id: number; kind: 'choices'; status: Status; taskOpen: boolean }
  | { id: number; kind: 'approval'; status: Status; command: string; where: string }
  | { id: number; kind: 'result'; p: Proposal; reviewer: boolean }
  | { id: number; kind: 'proposal'; p: Proposal; status: Status; repo: string }
  | { id: number; kind: 'suggest'; status: Status }
  | { id: number; kind: 'event'; text: string };

const GREETING = "Hi. I plan the work with you and run it. Nothing starts until you accept a plan, so ask anything. Where do you want to start?";

const CODE: Proposal = {
  title: 'Stop duplicate repayments',
  outcome: 'A repeated POST /repayments returns the first response instead of charging twice.',
  scope: ['Idempotency keys on POST /repayments', 'A migration for the key table', 'Tests for retries and races'],
  done: ['A repeated POST returns the first response', 'go test ./... passes', 'A pull request is open for review'],
  needsRepo: true,
  space: 'billing-service',
};
const DOC: Proposal = {
  title: 'On-call runbook for repayment failures',
  outcome: 'On-call can find and fix a stuck repayment without asking anyone.',
  scope: ['The three alerts that fire today', 'What to check, in order', 'When to escalate'],
  done: ['Every alert has a section', 'Each step names the dashboard or command', 'A draft is ready to publish'],
  needsRepo: false,
  space: 'payments-ops',
};
const INTERVIEW_REPLIES = ['Duplicate repayments stop', 'On-call has a runbook'];

let nextId = 1;
type NewEntry = Entry extends infer X ? (X extends Entry ? Omit<X, 'id'> : never) : never;
const e = (x: NewEntry) => ({ ...x, id: nextId++ }) as Entry;

/** Builds the transcript a deep-linked state starts from. */
function seed(start: ChatState): Entry[] {
  const base: Entry[] = [e({ kind: 'agent', text: GREETING })];
  if (start === 'greeting' || start === 'task') return [...base, e({ kind: 'choices', status: 'open', taskOpen: start === 'task' })];
  const chosen = [...base, e({ kind: 'choices', status: 'accepted', taskOpen: false })];
  if (start === 'about') return [...chosen, e({ kind: 'user', text: 'What can Legos do?' }), aboutEntry(), e({ kind: 'choices', status: 'open', taskOpen: false })];
  const asked = [...chosen, e({ kind: 'user', text: 'Duplicate repayments keep happening when the client retries.' }), e({ kind: 'agent', text: "Here's what I'd do. Nothing starts until you accept." })];
  if (start === 'proposal') return [...chosen, e({ kind: 'user', text: 'Write a runbook for repayment failures.' }), e({ kind: 'agent', text: "Here's what I'd do. Nothing starts until you accept." }), e({ kind: 'proposal', p: DOC, status: 'open', repo: '' })];
  if (start === 'revise') return [...asked, e({ kind: 'proposal', p: CODE, status: 'revising', repo: '' })];
  if (start === 'repo') return [...asked, e({ kind: 'proposal', p: CODE, status: 'open', repo: '' })];
  if (start === 'repo-picked') return [...asked, e({ kind: 'proposal', p: CODE, status: 'open', repo: '~/code/billing-service' })];
  const accepted = [...asked, e({ kind: 'proposal', p: CODE, status: 'accepted', repo: '~/code/billing-service' }), ...afterAccept(CODE)];
  if (start === 'agent') return [...accepted, e({ kind: 'suggest', status: 'open' })];
  const added = [...accepted, e({ kind: 'suggest', status: 'accepted' }), ...working(CODE)];
  if (start === 'approval') return added;
  return [...added.map((x) => (x.kind === 'approval' ? { ...x, status: 'accepted' as Status } : x)), ...finished(CODE, true)];
}

const WORKTREE = (p: Proposal) => `goal/${p.title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')}`;

function working(p: Proposal): Entry[] {
  if (!p.needsRepo) return [e({ kind: 'event', text: `Drafting in space ${p.space}` })];
  return [
    e({ kind: 'event', text: `Working in a fresh worktree · ${WORKTREE(p)}` }),
    e({ kind: 'agent', text: 'The change and its tests are written. I need to run the test suite.' }),
    e({ kind: 'approval', status: 'open', command: 'go test ./...', where: WORKTREE(p) }),
  ];
}

function finished(p: Proposal, reviewer: boolean): Entry[] {
  return [
    ...(p.needsRepo ? [e({ kind: 'event', text: 'go test ./... passed · 3 files changed' })] : []),
    ...(reviewer ? [e({ kind: 'event', text: `Iris reviewed the ${p.needsRepo ? 'diff' : 'draft'} · no blocking notes` })] : []),
    e({ kind: 'agent', text: p.needsRepo ? 'Done. The pull request is open for your review on GitHub; Legos never merges.' : 'Done. The draft is ready for you to read before it is published.' }),
    e({ kind: 'result', p, reviewer }),
  ];
}

function aboutEntry(): Entry {
  return e({
    kind: 'agent',
    text: (
      <>
        <p>I turn what you want into goals and run them on this machine. A goal can end in a pull request, a document, research with sources, a recorded decision, ops actions or a data answer.</p>
        <p className="mt-2">For example, “retries charge customers twice” becomes a goal with checks like “a repeated POST returns the first response”, worked in its own branch and ending in a pull request you review on GitHub.</p>
      </>
    ),
  });
}

function afterAccept(p: Proposal): Entry[] {
  return [e({ kind: 'event', text: `Goal created · ${p.title} · space ${p.space}` }), e({ kind: 'agent', text: "Started. I'll report back here and stop when I need you." })];
}

type Access = 'plan' | 'accept' | 'full';
const ACCESS: { id: Access; label: string; note: string }[] = [
  { id: 'plan', label: 'Plan', note: 'Reads and proposes; changes nothing' },
  { id: 'accept', label: 'Accept edits', note: 'Edits files; asks before commands' },
  { id: 'full', label: 'Full access', note: 'Edits and runs commands without asking' },
];

type Stage = 'none' | 'interview' | 'started' | 'approval' | 'stopped' | 'done';

const INITIAL_STAGE: Partial<Record<ChatState, Stage>> = { agent: 'started', approval: 'approval', done: 'done' };

export function OrchestratorChat({ start, client, name, meta, onExit }: { start: ChatState; client: Client; name: string; meta: string; onExit: (result?: OpeningResult) => void }) {
  const [entries, setEntries] = useState<Entry[]>(() => seed(start));
  const [typing, setTyping] = useState(false);
  const [draft, setDraft] = useState('');
  const [access, setAccess] = useState<Access>('accept');
  const [stage, setStage] = useState<Stage>(INITIAL_STAGE[start] ?? 'none');
  const [goal, setGoal] = useState<{ p: Proposal; repo: string } | null>(() => (INITIAL_STAGE[start] ? { p: CODE, repo: '~/code/billing-service' } : null));
  const [reviewer, setReviewer] = useState(start === 'approval' || start === 'done');
  // Questions already answered are not offered again; options that start new work stay.
  const [asked, setAsked] = useState<Set<string>>(() => new Set(start === 'about' ? ['about'] : ['greeting', 'task'].includes(start) ? [] : ['task']));
  const markAsked = (key: string) => setAsked((s) => new Set(s).add(key));
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' });
  }, [entries.length, typing]);

  const update = (id: number, patch: Partial<Entry>) => setEntries((l) => l.map((x) => (x.id === id ? ({ ...x, ...patch } as Entry) : x)));
  const closeOpen = () => setEntries((l) => l.map((x) => (x.kind === 'choices' && x.status === 'open' ? { ...x, status: 'accepted' } : x)));
  const later = (then: () => Entry[], next: Stage, ms = 700) => {
    setStage('none');
    setTyping(true);
    window.setTimeout(() => {
      setTyping(false);
      setEntries((l) => [...l, ...then()]);
      setStage(next);
    }, ms);
  };
  const reply = (user: string, then: () => Entry[], next: Stage = 'none') => {
    closeOpen();
    setEntries((l) => [...l, e({ kind: 'user', text: user })]);
    later(then, next);
  };
  const exit = () => onExit(goal ? { goal: { title: goal.p.title, space: goal.p.space, repo: goal.repo, reviewer } } : undefined);

  const propose = (p: Proposal) => [e({ kind: 'agent', text: "Here's what I'd do. Nothing starts until you accept." }), e({ kind: 'proposal', p, status: 'open', repo: '' })];
  const task = (text: string) => {
    markAsked('task');
    reply(text, () => propose({ ...CODE, title: text.length < 60 ? text.replace(/\.$/, '') : CODE.title }));
  };
  const interview = () => {
    markAsked('interview');
    reply('Interview me and propose a plan', () => [e({ kind: 'agent', text: 'A few questions, then a plan. First: what should be true when this is done?' })], 'interview');
  };
  const about = () => {
    markAsked('about');
    reply('What can Legos do?', () => [aboutEntry(), e({ kind: 'choices', status: 'open', taskOpen: false })]);
  };
  const planAnother = () =>
    reply('Plan another goal', () => [
      e({ kind: 'agent', text: `${goal ? `Sure. ${goal.p.title} keeps running in ${goal.p.space}.` : 'Sure.'} What's the next one? Type it below${['interview', 'about'].some((k) => !asked.has(k)) ? ', or pick another way to start' : ''}.` }),
      e({ kind: 'choices', status: 'open', taskOpen: false }),
    ]);

  const accept = (x: Extract<Entry, { kind: 'proposal' }>) => {
    if (x.status !== 'open') return;
    update(x.id, { status: 'accepted' });
    setGoal({ p: x.p, repo: x.repo });
    setEntries((l) => [...l, ...afterAccept(x.p)]);
    later(() => [e({ kind: 'suggest', status: 'open' })], 'started', 900);
  };
  const revise = (x: Extract<Entry, { kind: 'proposal' }>, reason: string) => {
    update(x.id, { status: 'revised' });
    reply(reason, () => [e({ kind: 'agent', text: 'Updated.' }), e({ kind: 'proposal', p: { ...x.p, scope: [...x.p.scope, reason] }, status: 'open', repo: x.repo })]);
  };
  const decideAgent = (id: number, added: boolean) => {
    if (!goal) return;
    update(id, { status: added ? 'accepted' : 'declined' });
    setReviewer(added);
    if (goal.p.needsRepo) later(() => working(goal.p), 'approval', 900);
    else later(() => [...working(goal.p), ...finished(goal.p, added)], 'done', 1200);
  };
  const openApproval = () => [...entries].reverse().find((x): x is Extract<Entry, { kind: 'approval' }> => x.kind === 'approval' && x.status === 'open');
  const allow = (id: number) => {
    if (!goal) return;
    update(id, { status: 'accepted' });
    later(() => finished(goal.p, reviewer), 'done', 1100);
  };
  const reject = (id: number) => {
    update(id, { status: 'declined' });
    later(() => [e({ kind: 'agent', text: 'Stopped before running anything. Tell me what to run instead.' })], 'stopped');
  };

  // Every turn that ends a step offers what can come next: shortcuts for typing, never a way around Accept, never a copy of a card's buttons.
  const nexts = (): { label: string; onClick: () => void }[] => {
    const say = (label: string, text: string, keep: Stage) => ({ label, onClick: () => { markAsked(label); reply(label, () => [e({ kind: 'agent', text })], keep); } });
    const approval = openApproval();
    switch (stage) {
      case 'interview':
        return INTERVIEW_REPLIES.map((o, i) => ({ label: o, onClick: () => reply(o, () => propose(i === 0 ? CODE : DOC)) }));
      case 'started':
        return [
          { label: 'Watch it in the studio', onClick: exit },
          say('What happens next?', goal?.p.needsRepo
            ? 'I write the change in a fresh worktree and ask before running commands. Then the pull request opens and you review and merge it on GitHub.'
            : `I draft it in ${goal?.p.space ?? 'the space'} and stop when it is ready for you to read. Nothing is published until you say so.`, 'started'),
          { label: 'Plan another goal', onClick: planAnother },
        ];
      case 'approval':
        return approval
          ? [
              say('Why is this needed?', 'The tests prove a repeated POST returns the first response. Accept edits asks before any command; nothing else runs.', 'approval'),
            ]
          : [];
      case 'stopped':
        return [
          { label: 'Run only the handler tests', onClick: () => reply('Run only the handler tests', () => [e({ kind: 'approval', status: 'open', command: 'go test ./handlers/...', where: WORKTREE(goal?.p ?? CODE) })], 'approval') },
          { label: 'Plan another goal', onClick: planAnother },
        ];
      case 'done':
        return [
          say('What did this cost?', 'This goal used about 38k tokens, $0.41 of your monthly budget.', 'done'),
          { label: 'Plan another goal', onClick: planAnother },
          { label: 'Go to the studio', onClick: exit },
        ];
      default:
        return [];
    }
  };
  const offered = () => nexts().filter((o) => !asked.has(o.label));

  const send = () => {
    const text = draft.trim();
    if (!text) return;
    setDraft('');
    task(text);
  };

  return (
    <div role="main" aria-label="Orchestrator chat" className="fixed inset-0 z-50 bg-[var(--canvas)] p-3 text-[var(--ink)]">
      <div className="flex h-full flex-col overflow-hidden rounded-ds-lg border border-[var(--line)] bg-[var(--surface)] shadow-[var(--shadow-frame)]">
        <header className="flex items-center gap-3 border-b border-[var(--line)] px-6 py-3">
          <AgentFigure size="sm" />
          <h1 className="text-title">{name}</h1>
          <span className="text-body-sm text-[var(--muted)]">Orchestrator</span>
          <span className="font-mono text-mono-sm text-[var(--muted)]">{meta}</span>
          <span className="flex-1" />
          <button type="button" className={BTN.ghost} onClick={exit}>Go to studio <X className="h-3.5 w-3.5" /></button>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">
          <div className="mx-auto max-w-chat space-y-6">
            {entries.map((x) => {
              if (x.kind === 'user') {
                return (
                  <div key={x.id} className="animate-msg-rise flex justify-end">
                    <div className="max-w-[78%] rounded-ds-lg bg-[var(--surface-2)] px-4 py-2 text-body text-[var(--ink)]">{x.text}</div>
                  </div>
                );
              }
              if (x.kind === 'agent') return <Said key={x.id} name={name}>{x.text}</Said>;
              if (x.kind === 'event') {
                return (
                  <div key={x.id} className="animate-msg-rise flex items-center gap-2 pl-10 text-body-sm text-[var(--muted)]">
                    <Check className="h-3.5 w-3.5 text-[var(--ok)]" /> {x.text}
                  </div>
                );
              }
              if (x.kind === 'choices') {
                return x.status === 'open' && ['interview', 'task', 'about'].some((k) => !asked.has(k)) ? (
                  <Indent key={x.id}>
                    <Choices taskOpen={x.taskOpen} hide={asked} onTaskOpen={() => update(x.id, { taskOpen: true })} onInterview={interview} onTask={task} onAbout={about} />
                  </Indent>
                ) : null;
              }
              if (x.kind === 'proposal') {
                return (
                  <Indent key={x.id}>
                    <ProposalCard entry={x} client={client} onRepo={(repo) => update(x.id, { repo })} onAccept={() => accept(x)} onRevise={() => update(x.id, { status: 'revising' })} onReason={(r) => revise(x, r)} onCancelRevise={() => update(x.id, { status: 'open' })} />
                  </Indent>
                );
              }
              if (x.kind === 'approval') {
                return (
                  <Indent key={x.id}>
                    <ApprovalCard entry={x} name={name} onAllow={() => allow(x.id)} onReject={() => reject(x.id)} />
                  </Indent>
                );
              }
              if (x.kind === 'result') {
                return (
                  <Indent key={x.id}>
                    <ResultCard p={x.p} reviewer={x.reviewer} />
                  </Indent>
                );
              }
              return (
                <Indent key={x.id}>
                  <SuggestCard status={x.status} meta={meta} onAccept={() => decideAgent(x.id, true)} onDecline={() => decideAgent(x.id, false)} />
                </Indent>
              );
            })}
            {typing ? (
              <div className="flex items-center gap-3 text-body-sm text-[var(--muted)]">
                <span className="flex w-control-sm shrink-0 justify-center"><AgentFigure size="sm" /></span>
                <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" /> {name} is working…
              </div>
            ) : null}
            <div ref={endRef} />
          </div>
        </div>

        <div className="px-6 pb-5 pt-2">
          <div className="mx-auto max-w-chat space-y-3">
            {typing ? null : <QuickReplies options={offered()} />}
            <Composer
              value={draft}
              onChange={setDraft}
              onSend={send}
              label={`Message ${name}`}
              placeholder={`Ask ${name} anything, or describe what you want done`}
              context={<ComposerChip icon={client === 'app' ? Monitor : Server} label={client === 'app' ? 'This computer' : 'Daemon'} chevron={false} />}
              model={<ComposerChip icon={Sparkles} label={meta.split(' · ')[0]} detail={meta.split(' · ')[1]} chevron={false} />}
              access={<ComposerMenu icon={Shield} title="Access level" label={ACCESS.find((a) => a.id === access)!.label} options={ACCESS} value={access} onChange={setAccess} align="right" />}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

function Said({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="animate-msg-rise flex items-start gap-3">
      <span className="flex w-control-sm shrink-0 justify-center"><AgentFigure size="sm" still /></span>
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex items-center justify-between text-label">
          <span className="font-semibold text-[var(--ink)]">{name}</span>
          <span className="font-mono text-mono-sm text-[var(--muted)]">09:41</span>
        </div>
        <div className="text-body text-[var(--ink-2)]">{children}</div>
      </div>
    </div>
  );
}

function Indent({ children }: { children: ReactNode }) {
  return <div className="animate-msg-rise pl-10">{children}</div>;
}

const FIELD = `w-full rounded-ds-sm border border-[var(--line-strong)] bg-[var(--surface)] px-3 py-2 text-body text-[var(--ink)] placeholder:text-[var(--muted)] focus:border-[var(--accent)] focus:outline-none focus:ring-4 focus:ring-[var(--accent-tint)]`;

function Choices({ taskOpen, hide, onTaskOpen, onInterview, onTask, onAbout }: { taskOpen: boolean; hide: Set<string>; onTaskOpen: () => void; onInterview: () => void; onTask: (t: string) => void; onAbout: () => void }) {
  const [text, setText] = useState('');
  const row = `flex w-full items-start gap-3 px-4 py-3 text-left transition-colors hover:bg-[var(--surface-3)] focus-visible:outline-none focus-visible:bg-[var(--surface-3)] focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[var(--accent)]`;
  const item = (icon: ReactNode, title: string, note: string, onClick: () => void, expanded?: boolean) => (
    <button type="button" className={row} onClick={onClick} aria-expanded={expanded}>
      <span className="mt-1 text-[var(--muted)]">{icon}</span>
      <span>
        <span className="block text-heading text-[var(--ink)]">{title}</span>
        <span className="block text-body-sm text-[var(--muted)]">{note}</span>
      </span>
    </button>
  );
  return (
    <div role="group" aria-label="How to start" className="divide-y divide-[var(--line)] overflow-hidden rounded-ds-md border border-[var(--line)]">
      {hide.has('interview') ? null : item(<ListChecks className="h-4 w-4" />, 'Interview me and propose a plan', 'A few questions about the goal, limits and what done looks like.', onInterview)}
      {hide.has('task') ? null : <div>
        {item(<MessageSquareText className="h-4 w-4" />, 'I have a task in mind', 'Say it in your words. I ask only what is missing.', onTaskOpen, taskOpen)}
        {taskOpen ? (
          <div className="space-y-2 px-4 pb-4 pl-11">
            <textarea autoFocus rows={2} aria-label="Your task" value={text} onChange={(ev) => setText(ev.target.value)} placeholder="Retries charge customers twice. Make them safe." className={`${FIELD} resize-none`} />
            <button type="button" className={BTN.accent} disabled={!text.trim()} onClick={() => onTask(text.trim())}>Send task</button>
          </div>
        ) : null}
      </div>}
      {!hide.has('about') ? item(<HelpCircle className="h-4 w-4" />, 'What can Legos do?', 'A short overview with one example.', onAbout) : null}
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="space-y-1">
      <div className="text-label text-[var(--ink-2)]">{title}</div>
      {children}
    </div>
  );
}

function StatusChip({ status, done, other }: { status: Status; done: string; other: string }) {
  if (status === 'open' || status === 'revising') {
    return <span className="inline-flex shrink-0 items-center gap-2 text-label text-[var(--warn)]"><AlertCircle className="h-3.5 w-3.5" /> Needs you</span>;
  }
  return status === 'accepted'
    ? <span className="inline-flex shrink-0 items-center gap-2 text-label text-[var(--ok)]"><Check className="h-3.5 w-3.5" /> {done}</span>
    : <span className="shrink-0 text-label text-[var(--muted)]">{other}</span>;
}

// Mirrors the design system's GoalCard/ApprovalCard: head, body, grey foot; warn border while it waits on you.
function DecisionCard({ icon, title, status, chip, foot, children }: { icon: ReactNode; title: string; status: Status; chip: ReactNode; foot?: ReactNode; children: ReactNode }) {
  const needs = status === 'open' || status === 'revising';
  return (
    <div className={`overflow-hidden rounded-ds-md border bg-[var(--surface)] ${needs ? 'border-[var(--warn)]' : 'border-[var(--line)]'} ${status === 'revised' || status === 'declined' ? 'opacity-60' : ''}`}>
      <div className={`flex items-center gap-2 border-b px-3 py-3 ${needs ? 'border-transparent bg-[var(--warn-tint)]' : 'border-[var(--line)]'}`}>
        <span className="flex shrink-0 text-[var(--muted)]">{icon}</span>
        <span className="min-w-0 flex-1 text-heading text-[var(--ink)]">{title}</span>
        {chip}
      </div>
      <div className="flex flex-col gap-3 p-3">{children}</div>
      {needs && foot ? <div className="flex flex-wrap items-center gap-2 border-t border-[var(--line)] bg-[var(--surface-2)] px-3 py-3">{foot}</div> : null}
    </div>
  );
}

function ProposalCard({ entry, client, onRepo, onAccept, onRevise, onReason, onCancelRevise }: {
  entry: Extract<Entry, { kind: 'proposal' }>;
  client: Client;
  onRepo: (repo: string) => void;
  onAccept: () => void;
  onRevise: () => void;
  onReason: (r: string) => void;
  onCancelRevise: () => void;
}) {
  const { p, status, repo } = entry;
  const [reason, setReason] = useState('');
  const [path, setPath] = useState('');
  const open = status === 'open' || status === 'revising';
  const foot = status === 'revising' ? (
    <form className="flex w-full flex-col gap-2" onSubmit={(ev) => { ev.preventDefault(); if (reason.trim()) onReason(reason.trim()); }}>
      <label className="block">
        <span className="mb-2 block text-label text-[var(--ink-2)]">What should change?</span>
        <input autoFocus value={reason} onChange={(ev) => setReason(ev.target.value)} placeholder="Leave the migration for a second goal" className={FIELD} />
      </label>
      <div className="flex gap-2">
        <button type="submit" className={BTN.accent} disabled={!reason.trim()}>Send</button>
        <button type="button" className={BTN.ghost} onClick={onCancelRevise}>Cancel</button>
      </div>
    </form>
  ) : (
    <>
      <button type="button" className={BTN.accent} disabled={p.needsRepo && !repo} onClick={onAccept}><Check className="h-3.5 w-3.5" /> Accept</button>
      <button type="button" className={BTN.quiet} onClick={onRevise}>Revise</button>
      {p.needsRepo && !repo ? <span className="text-body-sm text-[var(--muted)]">Choose the repo to accept.</span> : null}
    </>
  );
  return (
    <DecisionCard icon={<Target className="h-4 w-4" />} title={p.title} status={status} chip={<StatusChip status={status} done="Accepted" other="Revised below" />} foot={foot}>
      <p className="text-body text-[var(--ink-2)]">{p.outcome}</p>
      <Section title="Scope">
        <ul className="list-disc space-y-1 pl-5 text-body text-[var(--ink-2)]">{p.scope.map((s) => <li key={s}>{s}</li>)}</ul>
      </Section>
      <Section title="Done when">
        <ul className="space-y-1">
          {p.done.map((d) => (
            <li key={d} className="flex items-center gap-2 py-1 text-body text-[var(--ink)]">
              <span className="h-4 w-4 shrink-0 rounded-ds-xs border border-[var(--line-strong)]" aria-hidden="true" />
              {d}
            </li>
          ))}
        </ul>
      </Section>

      {p.needsRepo ? (
        <Section title="Repo">
          {repo ? (
            <div className="flex items-center gap-2">
              <FolderGit2 className="h-4 w-4 text-[var(--muted)]" />
              <span className="font-mono text-mono text-[var(--ink)]">{repo}</span>
              {open ? <button type="button" className={BTN.link} onClick={() => onRepo('')}>Change</button> : null}
            </div>
          ) : client === 'app' ? (
            <div className="flex flex-wrap items-center gap-3">
              <p className="text-body text-[var(--ink-2)]">This goal changes code. Which folder is the repo?</p>
              <button type="button" className={BTN.quiet} onClick={() => onRepo('~/code/billing-service')}>
                <FolderOpen className="h-3.5 w-3.5" /> Choose folder
              </button>
            </div>
          ) : (
            <form className="space-y-2" onSubmit={(ev) => { ev.preventDefault(); if (path.trim()) onRepo(path.trim()); }}>
              <p className="text-body text-[var(--ink-2)]">This goal changes code. Where is the repo?</p>
              <div className="flex gap-2">
                <input aria-label="Repo path" value={path} onChange={(ev) => setPath(ev.target.value)} placeholder="~/code/billing-service" className={`${FIELD} font-mono`} />
                <button type="submit" className={BTN.quiet} disabled={!path.trim()}>Use path</button>
              </div>
              <p className="text-label font-normal text-[var(--muted)]">A folder on the machine the daemon runs on.</p>
            </form>
          )}
        </Section>
      ) : null}
    </DecisionCard>
  );
}

function SuggestCard({ status, meta, onAccept, onDecline }: { status: Status; meta: string; onAccept: () => void; onDecline: () => void }) {
  const rows: [string, string][] = [
    ['Name', 'Iris'],
    ['Purpose', 'Reviews every pull request before it reaches you'],
    ['Engine', meta.split(' · ')[0]],
    ['Model', 'Default'],
  ];
  const rhea = useContext(FigureOutfitContext);
  const iris = rhea === 'flyer' ? 'mechanic' : 'flyer';
  return (
    <DecisionCard
      icon={<AgentFigure outfit={iris} size="sm" />}
      title="Add a reviewer agent"
      status={status}
      chip={<StatusChip status={status} done="Added" other="Not added" />}
      foot={<>
        <button type="button" className={BTN.accent} onClick={onAccept}><Check className="h-3.5 w-3.5" /> Accept</button>
        <button type="button" className={BTN.quiet} onClick={onDecline}>Not now</button>
      </>}
    >
      <p className="text-body text-[var(--ink-2)]">A separate reviewer would catch problems before the pull request reaches you.</p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-body">
        {rows.map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="text-[var(--muted)]">{k}</dt>
            <dd className="text-[var(--ink)]">{v}</dd>
          </div>
        ))}
      </dl>
    </DecisionCard>
  );
}

function ApprovalCard({ entry, name, onAllow, onReject }: { entry: Extract<Entry, { kind: 'approval' }>; name: string; onAllow: () => void; onReject: () => void }) {
  return (
    <DecisionCard
      icon={<TerminalSquare className="h-4 w-4" />}
      title={`Allow ${name} to run a command?`}
      status={entry.status}
      chip={<StatusChip status={entry.status} done="Allowed" other="Rejected" />}
      foot={<>
        <button type="button" className={BTN.accent} onClick={onAllow}><Check className="h-3.5 w-3.5" /> Allow once</button>
        <button type="button" className={BTN.quiet} onClick={onReject}>Reject</button>
      </>}
    >
      <div className="flex items-center justify-between gap-3 rounded-ds-sm bg-[var(--surface-2)] px-3 py-2">
        <span className="font-mono text-mono text-[var(--ink)]">$ {entry.command}</span>
        <span className="truncate font-mono text-mono-sm text-[var(--muted)]">{entry.where}</span>
      </div>
    </DecisionCard>
  );
}

function ResultCard({ p, reviewer }: { p: Proposal; reviewer: boolean }) {
  return (
    <DecisionCard
      icon={p.needsRepo ? <GitPullRequest className="h-4 w-4" /> : <Target className="h-4 w-4" />}
      title={p.needsRepo ? `Pull request #1 · ${p.title}` : p.title}
      status="accepted"
      chip={<StatusChip status="accepted" done={p.needsRepo ? 'Ready for review' : 'Draft ready'} other="" />}
    >
      <Section title="Done when">
        <ul className="space-y-1">
          {p.done.map((d) => (
            <li key={d} className="flex items-center gap-2 py-1 text-body text-[var(--ink)]">
              <Check className="h-4 w-4 shrink-0 text-[var(--ok)]" aria-hidden="true" />
              {d}
            </li>
          ))}
        </ul>
      </Section>
      <div className="flex flex-wrap items-center gap-3 text-body-sm text-[var(--muted)]">
        <span>{p.needsRepo ? `${WORKTREE(p)} → main` : `space ${p.space}`}</span>
        {reviewer ? <span>Reviewed by Iris</span> : null}
        <a className={`${BTN.link} inline-flex items-center gap-1 whitespace-nowrap`} href="#" onClick={(ev) => ev.preventDefault()}>{p.needsRepo ? 'Open on GitHub' : 'Open the draft'} <ExternalLink className="h-3.5 w-3.5" /></a>
      </div>
    </DecisionCard>
  );
}
