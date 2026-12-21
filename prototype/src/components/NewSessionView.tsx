import { useEffect, useMemo, useState } from 'react';
import { Code2, FolderGit2, GitBranch, Layers, MessageSquare, Plus } from 'lucide-react';
import { AgentIcon } from './AgentIcon';
import { ENGINES } from '../data/initialData';
import { Composer, ComposerMenu } from './Composer';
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

export function NewSessionView({
  spaces,
  agents,
  initialTarget,
  onOpenAddSpace,
  onCreateSession,
}: NewSessionViewProps) {
  const presets = useMemo(() => spaces.flatMap((space) => [
    { id: `${space.id}:`, spaceId: space.id, label: space.name, note: 'No repository', repoName: undefined, branches: [] },
    ...space.repos.map((repo) => ({
      id: `${space.id}:${repo.name}`,
      spaceId: space.id,
      label: repo.name,
      note: space.name,
      repoName: repo.name,
      branches: [...new Set([repo.defaultBranch, ...repo.activeWorktrees])],
    })),
  ]), [spaces]);
  const defaultPreset = presets.find((item) => item.spaceId === initialTarget?.spaceId && item.repoName === initialTarget?.repoName) || presets[0];
  const [presetId, setPresetId] = useState(defaultPreset?.id || '');
  const [branch, setBranch] = useState(initialTarget?.branch || defaultPreset?.branches[0] || '');
  const [mode, setMode] = useState(initialTarget?.attachExisting ? 'existing' : 'new');
  const [leadAgentId, setLeadAgentId] = useState(agents[0]?.id || '');
  const [prompt, setPrompt] = useState('');

  useEffect(() => {
    setPresetId(defaultPreset?.id || '');
    setBranch(initialTarget?.branch || defaultPreset?.branches[0] || '');
    setMode(initialTarget?.attachExisting ? 'existing' : 'new');
  }, [defaultPreset, initialTarget]);

  const preset = presets.find((item) => item.id === presetId);
  const spaceName = spaces.find((space) => space.id === preset?.spaceId)?.name;
  const branches = [...new Set([...(preset?.branches || []), ...(preset?.id === defaultPreset?.id && initialTarget?.branch ? [initialTarget.branch] : [])])];

  function start(text: string) {
    if (!preset || !leadAgentId) return;
    const title = text.length > 42 ? `${text.slice(0, 42).trim()}…` : text || 'New session';
    onCreateSession({
      title, spaceId: preset.spaceId, repoName: preset.repoName,
      branch: preset.repoName ? (mode === 'existing' ? branch : `job/${title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'task'}`) : undefined,
      leadAgentId, initialPrompt: text,
    });
  }

  const lead = agents.find((agent) => agent.id === leadAgentId);
  const scopeControl = 'h-control-md border border-[var(--line)] bg-[var(--surface-2)]';
  const selectPreset = (id: string) => {
    setPresetId(id);
    setBranch(presets.find((item) => item.id === id)?.branches[0] || '');
    setMode('new');
  };

  return (
    <div className="flex min-h-0 flex-1 overflow-y-auto px-6 py-6">
      <div className="m-auto w-full" style={{ maxWidth: 'calc(var(--chat-measure) - var(--space-6) * 2)' }}>
        <header className="mb-4 grid gap-3">
          <strong className="text-body-sm font-semibold text-[var(--accent)]">New session</strong>
          <h1 className="text-display font-semibold text-[var(--ink)]">
            {preset?.repoName ? `What’s next for ${preset.repoName}?` : 'What are we working on?'}
          </h1>
          <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Session scope">
            <ComposerMenu className={scopeControl} icon={Layers} title="Space" label={spaceName}
              value={preset?.spaceId || ''} options={spaces.map((space) => ({ id: space.id, label: space.name }))}
              onChange={(id) => { if (id !== preset?.spaceId) selectPreset(`${id}:`); }} />
            <ComposerMenu className={scopeControl} icon={preset?.repoName ? FolderGit2 : MessageSquare} title="Repository" label={preset?.repoName || 'No repository'}
              value={presetId} options={presets.filter((item) => item.spaceId === preset?.spaceId).map((item) => ({ ...item, label: item.repoName || 'No repository' }))}
              onChange={selectPreset} />
            {preset?.repoName && <>
              <ComposerMenu className={scopeControl} icon={GitBranch} title="Worktree mode" label={mode === 'new' ? 'New worktree' : 'On branch'}
                value={mode} options={[{ id: 'new', label: 'New worktree' }, { id: 'existing', label: 'On branch' }]} onChange={setMode} />
              <ComposerMenu className={scopeControl} title={mode === 'new' ? 'Base branch' : 'Branch'} label={<span className="font-mono text-mono-sm">{branch}</span>} value={branch}
                options={branches.map((name) => ({ id: name, label: name }))} onChange={setBranch} />
            </>}
          </div>
          <p className="text-body-sm text-[var(--muted)]">
            {preset?.repoName ? mode === 'new' ? `Start in an isolated worktree from ${branch}.` : `Continue on ${branch} in an existing branch or worktree.` : 'Use workspace memory without a repository.'}
          </p>
        </header>
        <Composer studio autoGrow label="First message" sendLabel="Start session" placeholder="Describe the task or ask a question…"
          value={prompt} onChange={setPrompt} onSend={() => start(prompt.trim())}
          context={<>
            <ComposerMenu title="Lead agent" label={lead
              ? <span className="flex items-center gap-1"><AgentIcon agent={lead} size="sm" showTooltip={false} />{lead.name}</span>
              : 'No lead agent'}
              value={leadAgentId} options={agents.map((agent) => ({ id: agent.id, label: agent.name }))} onChange={setLeadAgentId} />
            <button type="button" onClick={onOpenAddSpace}
              className="flex items-center gap-1 rounded-ds-sm px-2 py-1 text-body-sm text-[var(--ink-2)] hover:bg-[var(--surface-3)]">
              <Plus size={14} />Add repository
            </button>
          </>}
          model={lead && <span className="flex items-center gap-1 px-2 text-body-sm text-[var(--ink-2)]">
            <Code2 size={14} className="text-[var(--accent)]" aria-hidden />{ENGINES[lead.engine].name}
          </span>} />
        <footer className="mt-2 flex flex-wrap items-center justify-between gap-2 text-label text-[var(--muted)]">
          <span>{prompt.trim() ? 'First message sets the session title' : 'Start empty or send a first message'}</span>
          {!prompt.trim() && <button type="button" onClick={() => start('')}
            className="rounded-ds-sm px-2 py-1 text-body-sm text-[var(--ink-2)] hover:bg-[var(--surface-3)]">Start empty session</button>}
        </footer>
      </div>
    </div>
  );
}
