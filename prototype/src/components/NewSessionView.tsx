import { useEffect, useMemo, useState } from 'react';
import { FolderGit2, GitBranch, MessageSquare, Plus } from 'lucide-react';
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

  return (
    <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto px-5 py-8">
      <div className="w-full max-w-2xl">
        <h1 className="mb-4 text-display font-semibold text-[var(--ink)]">
          {preset?.repoName ? `What’s next for ${preset.repoName}?` : spaceName ? `What should we look into in ${spaceName}?` : 'New session'}
        </h1>
        <Composer studio autoGrow label="First message" sendLabel="Start session" placeholder="Describe the task or ask a question…"
          value={prompt} onChange={setPrompt} onSend={() => start(prompt.trim())} onStartEmpty={() => start('')}
          context={<>
            <ComposerMenu title="Lead agent" label={agents.find((agent) => agent.id === leadAgentId)?.name || 'No lead agent'}
              value={leadAgentId} options={agents.map((agent) => ({ id: agent.id, label: agent.name }))} onChange={setLeadAgentId} />
            <ComposerMenu icon={preset?.repoName ? FolderGit2 : MessageSquare} title="Repository or space" label={spaceName}
              detail={preset?.repoName || 'No repo'} value={presetId} options={presets}
              onChange={(id) => {
                setPresetId(id);
                setBranch(presets.find((item) => item.id === id)?.branches[0] || '');
                setMode('new');
              }} />
            {preset?.repoName && <>
              <ComposerMenu icon={GitBranch} title="Worktree mode" label={mode === 'new' ? 'New worktree' : 'On branch'}
                value={mode} options={[{ id: 'new', label: 'New worktree' }, { id: 'existing', label: 'On branch' }]} onChange={setMode} />
              <ComposerMenu title={mode === 'new' ? 'Base branch' : 'Branch'} label={branch} value={branch}
                options={branches.map((name) => ({ id: name, label: name }))} onChange={setBranch} />
            </>}
          </>} />
        <button type="button" onClick={onOpenAddSpace}
          className="mt-2 flex items-center gap-1 rounded-ds-sm px-2 py-1 text-body-sm text-[var(--ink-2)] hover:bg-[var(--surface-3)]">
          <Plus size={14} />Add space / repo
        </button>
      </div>
    </div>
  );
}
