import { useEffect, useMemo, useState } from 'react';
import { ArrowUpRight, Bug, Plus, FolderGit2, GitBranch, Lightbulb, ListChecks, MessageSquare, Search, Wrench } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { AgentFigure } from './AgentFigure';
import { Composer, ComposerChip, ComposerMenu } from './Composer';
import { ENGINES } from '../data/initialData';
import type { NewSessionTarget } from './WorkspaceSidebar';
import type { AgentProfile, WorkspaceSpace } from '../types/studio';

interface NewSessionViewProps {
  spaces: WorkspaceSpace[];
  agents: AgentProfile[];
  initialTarget?: NewSessionTarget | null;
  onOpenAddSpace: () => void;
  onCreateSession: (config: {
    title: string;
    spaceId: string;
    repoName?: string;
    branch?: string;
    leadAgentId: string;
    initialPrompt: string;
  }) => void;
}

type Place = { id: string; label: string; detail: string; spaceId: string; repoName?: string; defaultBranch?: string; icon: LucideIcon };
type Starter = { icon: LucideIcon; label: string; sample: string };

const NEW_WORKTREE = 'new';
const direct: Starter[] = [
  { icon: Lightbulb, label: 'Think together', sample: 'Should onboarding ask people to name their agent?' },
  { icon: ListChecks, label: 'Make a plan', sample: 'Plan a safer payments launch' },
  { icon: Wrench, label: 'Give me a task', sample: 'Draft an on-call runbook' },
];
const repo = (name: string): Starter[] => [
  { icon: Search, label: 'Audit this repo', sample: `Audit ${name} and propose a focused goal with verification checks` },
  { icon: Bug, label: 'Fix a bug', sample: 'Stop duplicate repayments' },
  { icon: ListChecks, label: 'Plan a change', sample: `Plan the next change to ${name}` },
];
const research: Starter[] = [
  { icon: Search, label: 'Summarize what we know', sample: 'Synthesize the key open questions in this space' },
  { icon: Lightbulb, label: 'Think together', sample: 'What would make us abandon this idea?' },
  { icon: ListChecks, label: 'Make a plan', sample: 'Plan the next two weeks of research' },
];

const slug = (text: string) => text.toLowerCase().replace(/[^a-z0-9]+/g, '-').split('-').filter(Boolean).slice(0, 4).join('-') || 'task';

export function NewSessionView({ spaces, agents, initialTarget, onOpenAddSpace, onCreateSession }: NewSessionViewProps) {
  const places = useMemo(() => {
    const list: Place[] = [{ id: 'direct', label: 'Just chat', detail: 'No repo', spaceId: 'direct', icon: MessageSquare }];
    for (const sp of spaces) {
      if (sp.repos.length) {
        for (const rp of sp.repos) {
          list.push({ id: `${sp.id}:${rp.name}`, label: rp.name, detail: `${sp.name} · base ${rp.defaultBranch}`, spaceId: sp.id, repoName: rp.name, defaultBranch: rp.defaultBranch, icon: FolderGit2 });
        }
      } else {
        list.push({ id: `${sp.id}:talk`, label: `${sp.name} · research`, detail: 'No repo', spaceId: sp.id, icon: MessageSquare });
      }
    }
    return list;
  }, [spaces]);

  const placeFor = (t?: NewSessionTarget | null) =>
    (t && (places.find((p) => p.spaceId === t.spaceId && p.repoName === t.repoName) || places.find((p) => p.spaceId === t.spaceId)))?.id || 'direct';
  const [placeId, setPlaceId] = useState(() => placeFor(initialTarget));
  const [branch, setBranch] = useState(initialTarget?.attachExisting && initialTarget.branch ? initialTarget.branch : NEW_WORKTREE);
  const [agentId, setAgentId] = useState(initialTarget?.agentId || agents[0]?.id || 'rhea');
  const [prompt, setPrompt] = useState('');

  useEffect(() => {
    if (!initialTarget) return;
    setPlaceId(placeFor(initialTarget));
    setBranch(initialTarget.attachExisting && initialTarget.branch ? initialTarget.branch : NEW_WORKTREE);
    setAgentId(initialTarget.agentId || agents[0]?.id || 'rhea');
  }, [initialTarget, places]);

  const place = places.find((p) => p.id === placeId) || places[0];
  const agent = agents.find((a) => a.id === agentId) || agents[0];
  const branches = useMemo(() => {
    const rp = spaces.find((s) => s.id === place.spaceId)?.repos.find((r) => r.name === place.repoName);
    return rp ? Array.from(new Set([rp.defaultBranch, ...rp.activeWorktrees, ...(initialTarget?.branch ? [initialTarget.branch] : [])])) : [];
  }, [place, spaces, initialTarget?.branch]);
  const worktree = `job/${slug(prompt)}`;
  const finalBranch = !place.repoName ? undefined : branch === NEW_WORKTREE || !branches.includes(branch) ? worktree : branch;

  const starters = place.repoName ? repo(place.repoName) : place.spaceId === 'direct' ? direct : research;
  const space = spaces.find((s) => s.id === place.spaceId);
  const rp = space?.repos.find((r) => r.name === place.repoName);
  const headline = place.repoName ? `What’s next for ${place.repoName}?`
    : space ? `What should we look into in ${space.name}?`
    : 'What are we working on, Panca?';
  const sub = rp ? `Base ${rp.defaultBranch} · ${rp.activeWorktrees.length} worktrees in flight. ${agent.name} works in an isolated worktree and stops for your review.`
    : space ? `${space.docCount} docs · ${space.linkCount} links. Share links or questions and ${agent.name} will use the space memory.`
    : 'Bring a rough idea or a specific task. We can figure out the rest together.';
  const eyebrow = rp ? `${space?.name} · repo` : space ? 'Space' : `${agent.name} · ${ENGINES[agent.engine].name}`;

  const send = (raw: string) => {
    const text = raw.trim();
    if (!text) return;
    onCreateSession({
      title: text.length > 42 ? `${text.slice(0, 42).trim()}…` : text,
      spaceId: place.spaceId, repoName: place.repoName, branch: finalBranch, leadAgentId: agent.id, initialPrompt: text,
    });
  };

  const where = <>
    <ComposerMenu icon={place.icon} title="Where this runs" label={place.label} detail={place.repoName ? undefined : place.detail} value={placeId} onChange={(id) => { setPlaceId(id); setBranch(NEW_WORKTREE); }}
      options={places.map((p) => ({ id: p.id, label: p.label, note: p.detail }))} />
    {place.repoName && <ComposerMenu icon={GitBranch} title="Branch" label={branch === NEW_WORKTREE || !branches.includes(branch) ? 'New worktree' : branch} detail={branch === NEW_WORKTREE || !branches.includes(branch) ? worktree : undefined}
      value={branch} onChange={setBranch}
      options={[{ id: NEW_WORKTREE, label: 'New worktree', note: 'Isolated, so agents never collide' }, ...branches.map((b) => ({ id: b, label: b, note: 'Attach to existing' }))]} />}
  </>;

  return (
    <div className="flex min-h-0 flex-1 overflow-y-auto px-5 py-8">
      <div className="mx-auto my-auto w-full min-w-0 max-w-chat space-y-6">
        <div className="flex items-center gap-4">
          {space
            ? <span aria-hidden className="flex h-24 w-24 shrink-0 items-center justify-center rounded-ds-lg bg-[var(--accent-tint)] text-[var(--accent)]">{place.repoName ? <FolderGit2 className="h-10 w-10" /> : <MessageSquare className="h-10 w-10" />}</span>
            : <AgentFigure outfit={agent.character} className="h-24 w-24 rounded-full bg-[var(--accent-tint)]" />}
          <div>
            <p className="mb-1 text-heading text-[var(--accent)]">{eyebrow}</p>
            <h1 className="text-display">{headline}</h1>
            <p className="mt-1 text-body text-[var(--muted)]">{sub}</p>
          </div>
        </div>
        <Composer value={prompt} onChange={setPrompt} onSend={() => send(prompt)} label={`Message ${agent.name}`} placeholder="What’s on your mind?"
          context={where}
          model={<ComposerMenu title="Lead agent" label={agent.name} detail={ENGINES[agent.engine].name} value={agentId} onChange={setAgentId}
            options={agents.map((a) => ({ id: a.id, label: a.name, note: `${a.role} · ${ENGINES[a.engine].name}` }))} />}
          access={<ComposerChip label="Ask before starting" chevron={false} disabled />} />
        <div className="grid gap-3 lg:grid-cols-3">
          {starters.map(({ icon: Icon, label, sample }) => (
            <button key={label} className="group flex flex-col items-start gap-3 rounded-ds-lg border border-[var(--line)] p-4 text-left transition-colors hover:border-[var(--accent)] hover:bg-[var(--surface-2)]" onClick={() => send(sample)}>
              <div className="flex w-full items-center justify-between"><Icon className="h-5 w-5 text-[var(--accent)]" /><ArrowUpRight className="h-4 w-4 text-[var(--muted)]" /></div>
              <div><span className="block text-heading">{label}</span><span className="mt-1 block text-body-sm text-[var(--muted)]">{sample}</span></div>
            </button>
          ))}
        </div>
        <div className="flex items-center justify-between">
          <button className="inline-flex h-control-sm items-center gap-2 rounded-ds-sm px-2 text-body-sm text-[var(--accent)] hover:bg-[var(--surface-3)]" onClick={onOpenAddSpace}><Plus className="h-4 w-4" />Add space / repo</button>
          <span className="text-label text-[var(--muted)]">Space memory, MCP servers and approval guardrails attach automatically.</span>
        </div>
      </div>
    </div>
  );
}
