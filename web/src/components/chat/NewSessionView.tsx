import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { FolderPlus } from 'lucide-react';
import { ChatAgentPicker, ChatEffortPicker, leadOptions } from './ChatAgentPicker';
import { Button, ComposerMenu, Icon } from 'virtual:legos-design-system';
import { AttachmentList, AttachmentPicker, encodeAttachments, useGrowingComposer, type FileSelection } from './ComposerAttachments';
import { accessLabel } from '../../lib/accessLevels';
import { lastEffort } from '../../lib/effort';
import { ApiError, errorText, type Client, type Schema } from '../../lib/client';
import type { BranchList, SessionTarget, Tab } from '../../lib/conversations';
import { sessionTab, type Tree } from '../app/WorkspaceSidebar';

type Mode = 'new' | 'direct';

export function NewSessionView({ api, trees, sessions, agents, engines, target, visible, onTerminalTarget, onAddSpace, onClose, onCreated }: {
  api: Client; trees: Tree[]; sessions: Schema['SessionSummary'][]; agents: Schema['Agent'][]; engines: Schema['Engine'][]; target: SessionTarget; visible: boolean; onAddSpace: () => void;
  onTerminalTarget: (selection: SessionTarget | null) => void; onClose: () => void; onCreated: (tab: Tab) => void;
}) {
  const [spaceId, setSpaceId] = useState(target.spaceId);
  const [sourceId, setSourceId] = useState(target.sourceId || (target.agentId ? '' : trees.find(({ space }) => space?.id === target.spaceId)?.repos[0]?.source?.id) || '');
  const [worktreeId, setWorktreeId] = useState(target.worktreeId || '');
  const [catalog, setCatalog] = useState<BranchList>();
  const [mode, setMode] = useState<Mode>('new');
  const [branch, setBranch] = useState('');
  const [leadId, setLeadId] = useState(target.agentId || '');
  const [effort, setEffort] = useState('');
  const [prompt, setPrompt] = useState('');
  const [created, setCreated] = useState<Tab>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [files, setFiles] = useState<FileSelection[]>([]);
  const field = useGrowingComposer(prompt);
  const inFlight = useRef(false);
  const sentPrompt = useRef<{ text: string; files: FileSelection[]; key: string } | null>(null);

  const tree = trees.find((tree) => tree.space?.id === spaceId);
  const repos = tree?.repos || [];
  const members = tree?.space?.agent_ids || [];
  const leads = leadOptions(agents, leadId, members);
  const lead = leads.find((agent) => agent.id === leadId)?.id || leads.find((agent) => agent.id === tree?.space?.lead_agent_id)?.id
    || leads.find((agent) => members.includes(agent.id || ''))?.id || leads[0]?.id || '';
  // The levels belong to the lead's engine, and the lead also changes with the space.
  useEffect(() => setEffort(''), [lead]);
  const refusedEffort = `legos.effort-refused.${lead}`;
  const remembered = lastEffort(sessions, leads.find((agent) => agent.id === lead), localStorage.getItem(refusedEffort));
  const branches = catalog?.items || [];
  const selectedBranch = branches.find((item) => item.name === branch);
  const repository = repos.find(({ source }) => source?.id === sourceId);
  const repo = repository?.source;
  const repoWorktrees = repository?.worktrees || [];
  const pinned = worktreeId ? repoWorktrees.find((item) => item.id === worktreeId) : undefined;
  const pinnedGone = !!worktreeId && !pinned;
  const apiMode = pinned ? 'reuse' : mode === 'new' ? 'branch'
    : selectedBranch?.worktree_id ? 'reuse'
      : selectedBranch?.name && selectedBranch.name === catalog?.current_branch ? 'checkout'
        : 'existing';
  const submitDisabled = saving || (!created && (!lead || pinnedGone || (!!sourceId && !pinned && (!catalog || !selectedBranch || (mode === 'direct' && Boolean(selectedBranch?.checked_out_elsewhere))))));
  const directBranch = mode === 'direct' ? branch : !catalog && sourceId === target.sourceId ? target.branch : undefined;
  const terminalWorktreeId = worktreeId || (directBranch
    ? selectedBranch?.worktree_id || repoWorktrees.find((item) => item.branch === directBranch && item.state === 'active'
      && (!item.external || directBranch === catalog?.current_branch))?.id
    : undefined);
  const missingCheckout = !!directBranch && !terminalWorktreeId && directBranch !== catalog?.current_branch;
  useLayoutEffect(() => {
    if (visible) onTerminalTarget(missingCheckout ? null : { spaceId, sourceId, worktreeId: terminalWorktreeId });
  }, [visible, onTerminalTarget, missingCheckout, spaceId, sourceId, terminalWorktreeId]);

  const repoWorktreeIds = repoWorktrees.map((wt) => wt.id).join(',');
  const spaceOptions = trees.flatMap(({ space }) => space?.id ? [{ id: space.id, label: space.name || '' }] : []);
  const repoOptions = [
    { id: '', label: 'No repository' },
    ...repos.flatMap(({ source }) => source?.id ? [{ id: source.id, label: source.name || '' }] : []),
  ];

  useEffect(() => {
    if (!sourceId) return;
    let running = true;
    api.request<BranchList>(`/sources/${sourceId}/branches`).then(({ data }) => {
      if (!running) return;
      const preset = sourceId === target.sourceId && !target.worktreeId ? target.branch : undefined;
      const selected = (data.items || []).find((item) => item.name === preset);
      if (preset && !selected) {
        setError('This branch is no longer available. Reopen it from the workspace tree.');
        return;
      }
      setCatalog(data);
      setBranch((current) => {
        if (current && (data.items || []).some((item) => item.name === current)) return current;
        return selected?.name || data.current_branch || data.items?.[0]?.name || '';
      });
      setMode((current) => {
        if (catalog) return current;
        return selected && !selected.checked_out_elsewhere ? 'direct' : 'new';
      });
    }).catch((error) => { if (running) setError(errorText(error)); });
    return () => { running = false; };
  }, [api, sourceId, target.branch, target.sourceId, repoWorktreeIds]);

  function switchSource(id: string) {
    setWorktreeId('');
    setSourceId(id);
    setCatalog(undefined);
    setBranch('');
    setMode('new');
    setError('');
  }

  function switchMode(next: Mode) {
    setMode(next);
    if (next === 'direct' && (!selectedBranch || selectedBranch.checked_out_elsewhere)) {
      const preferred = branches.find((item) => item.name === catalog?.current_branch && !item.checked_out_elsewhere)
        || branches.find((item) => !item.checked_out_elsewhere);
      setBranch(preferred?.name || '');
    } else if (next === 'new' && !branch) {
      setBranch(catalog?.current_branch || branches[0]?.name || '');
    }
  }

  async function submit(first = prompt) {
    if (!visible || inFlight.current || submitDisabled) return;
    inFlight.current = true;
    setSaving(true);
    setError('');
    try {
      const text = first.trim();
      const attachments = await encodeAttachments(files);
      let tab = created;
      if (!tab) {
        const resolvedMode = sourceId ? apiMode : 'none';
        const { data } = await api.request<Schema['Session']>(`/spaces/${spaceId}/sessions`, 'POST', {
          title: text.length > 42 ? `${text.slice(0, 42).trim()}…` : text, lead_agent_id: lead,
          mode: resolvedMode, source_id: sourceId || undefined,
          branch: resolvedMode === 'checkout' || resolvedMode === 'existing' ? branch : undefined,
          from_branch: resolvedMode === 'branch' ? branch : undefined,
          worktree_id: resolvedMode === 'reuse' ? worktreeId || selectedBranch?.worktree_id || undefined : undefined,
        });
        tab = sessionTab(data) || undefined;
        if (!tab) throw new Error('The daemon did not return a session ID');
        setCreated(tab);
      }
      // A retry still applies it, but not once the message was sent: the session may be busy with it.
      if ((effort || remembered) && !sentPrompt.current) {
        await api.request(`/sessions/${tab.id}/model`, 'POST', { effort_id: effort || remembered?.level }).catch((error) => {
          // Only a picked level is worth stopping for. One that the engine no longer offers is not offered here again.
          if (effort) throw error;
          if (remembered && error instanceof ApiError && error.status === 400) localStorage.setItem(refusedEffort, remembered.choice);
        });
      }
      if (text || attachments.length) {
        if (sentPrompt.current?.text !== text || sentPrompt.current.files !== files) {
          sentPrompt.current = { text, files, key: crypto.randomUUID() };
        }
        await api.request(`/sessions/${tab.id}/messages`, 'POST', { ...(text ? { text } : {}), ...(attachments.length ? { attachments } : {}) }, { 'Idempotency-Key': sentPrompt.current.key });
      }
      onCreated(tab);
    } catch (error) { setError(errorText(error)); }
    finally { inFlight.current = false; setSaving(false); }
  }

  function close() {
    if (saving) return;
    if (created) onCreated(created);
    else onClose();
  }

  const locked = saving || !!created;
  const spaceName = tree?.space?.name || '';
  const modes = [
    { id: 'new' as const, label: 'New worktree', note: 'Fresh isolated branch', disabled: false },
    { id: 'direct' as const, label: 'On branch', note: 'Reuse worktree or local checkout', disabled: !branches.some((item) => !item.checked_out_elsewhere) },
  ];
  const branchOptions = branches.map((item) => ({
    id: item.name || '',
    label: item.name || '',
    disabled: mode === 'direct' && Boolean(item.checked_out_elsewhere),
    note: mode === 'direct'
      ? (item.worktree_id ? 'reuse worktree' : item.name === catalog?.current_branch ? 'local checkout' : item.checked_out_elsewhere ? 'other worktree' : 'new worktree')
      : (item.name === catalog?.current_branch ? 'local' : undefined),
  }));
  const leadAgent = leads.find((agent) => agent.id === lead);
  const agentStart = !!target.agentId && !sourceId;
  const accessTitle = leadAgent?.access_level ? `Chat access · ${accessLabel(leadAgent.access_level)}` : 'Chat access · Default';

  const scopeDescription = repo
    ? pinned ? `Continue in the selected ${pinned.branch || 'detached'} worktree.`
      : !catalog ? '' : mode === 'new' ? `Start in an isolated worktree from ${branch}.`
        : apiMode === 'checkout' ? `Continue on ${branch} in the current checkout.`
          : `Continue on ${branch} in an existing branch or worktree.`
    : agentStart ? `Start a private session with ${leadAgent?.name || 'the lead agent'}.`
      : 'Use workspace memory without a repository.';

  return (
    <div className="workbench-main flex min-h-0 flex-1 overflow-y-auto px-5 py-8" hidden={!visible} inert={!visible}>
      <div className="new-session-launch">
        <header className="new-session-head">
          <strong className="new-session-eyebrow">New session</strong>
          <h1 className="new-session-title">
            {repo ? `What’s next for ${repo.name}?` : 'What are we working on?'}
          </h1>
          <div className="new-session-scope" role="group" aria-label="Session scope">
            <ComposerMenu icon="spaces" title="Space" label={spaceName || 'Space'} disabled={locked || !spaceOptions.length}
              value={spaceId} options={spaceOptions}
              onChange={(nextSpaceId) => {
                if (nextSpaceId === spaceId) return;
                setSpaceId(nextSpaceId);
                setLeadId(target.agentId || '');
                const nextRepos = trees.find((item) => item.space?.id === nextSpaceId)?.repos || [];
                switchSource(target.agentId ? '' : nextRepos[0]?.source?.id || '');
              }} />
            <ComposerMenu icon={repo ? 'repo' : 'chat'} title="Repository" label={repo?.name || 'No repository'} disabled={locked}
              value={sourceId} options={repoOptions}
              onChange={(nextSourceId) => {
                if (nextSourceId === sourceId) { setWorktreeId(''); return; }
                switchSource(nextSourceId);
              }} />
            {sourceId && catalog && !worktreeId && <>
              <ComposerMenu icon="branch" title="Worktree mode" label={modes.find((item) => item.id === mode)?.label || ''} disabled={locked}
                value={mode} options={modes} onChange={(id) => switchMode(id as Mode)} />
              <ComposerMenu title={mode === 'new' ? 'Base branch' : 'Branch'}
                label={<span className="new-session-branch">{branch}</span>}
                disabled={locked} value={branch} options={branchOptions} onChange={setBranch} />
            </>}
            {pinned && <span className="new-session-pinned" title={pinned.branch || 'Detached worktree'}>
              <Icon name="branch" size={14} />
              <span className="new-session-branch">{pinned.branch || 'Detached worktree'}</span>
            </span>}
          </div>
          <p className="new-session-sub">{scopeDescription}</p>
        </header>

        <form className="lx-composer lx-composer-grow studio-composer" onSubmit={(event) => { event.preventDefault(); void submit(); }}>
          <div className="lx-composer-card">
            <AttachmentList files={files} disabled={saving} onChange={setFiles} />
            <textarea ref={field} data-ds-raw="multiline composer" value={prompt} onChange={(event) => setPrompt(event.target.value)}
              placeholder="Describe the task or ask a question…" aria-label="First message" rows={1} maxLength={20_000}
              autoFocus={visible} disabled={saving} onKeyDown={(event) => {
                if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
                event.preventDefault();
                if (prompt.trim() || files.length) void submit();
              }} />
            <div className="lx-composer-bar composer-toolbar">
              <AttachmentPicker files={files} disabled={saving} onChange={setFiles} onError={setError} />
              <div className="composer-actions">
                <button type="submit" className="lx-send" disabled={submitDisabled || (!prompt.trim() && !files.length)}
                  aria-label={created ? 'Retry message' : 'Start session'} title={created ? 'Retry message' : 'Start session (Enter)'}>
                  <Icon name="arrowUp" size={17} />
                </button>
              </div>
            </div>
          </div>
          <div className="composer-meta">
            <div className="composer-scope">
              <ChatAgentPicker agents={agents} engines={engines} value={lead}
                spaceName={spaceName} spaceAgentIds={members} disabled={locked}
                onChange={setLeadId} />
              <button type="button" className="lx-chip new-session-add-repo" onClick={onAddSpace}>
                <FolderPlus size={14} aria-hidden />
                <span>Add repository</span>
              </button>
            </div>
            <div className="composer-pickers">
              <ChatEffortPicker key={lead} api={api} modelPath={`/agents/${lead}/chat/model`} disabled={locked || !lead}
                value={effort || remembered?.level} onPick={setEffort} />
              <span className="new-session-access" role="img" title={accessTitle} aria-label={accessTitle}>
                <Icon name="shield" size={14} />
              </span>
            </div>
          </div>
        </form>

        {!locked && leadAgent && !members.includes(lead) && <p className="new-session-sub">{leadAgent.name} will be added to {spaceName}.</p>}

        {(error || pinnedGone) && <p role="alert" className="form-error new-session-error">
          {error || 'This worktree is no longer available. Pick the repository again or reopen it from the workspace tree.'}
        </p>}
        {created && <div className="new-session-retry"><button type="button" className="ghost-button" onClick={close}>Open session</button></div>}

        <footer className="new-session-foot">
          <small>{prompt.trim() || files.length ? 'First message sets the session title' : 'Start empty or send a first message'}</small>
          {!locked && !prompt.trim() && files.length === 0 && (
            <Button variant="ghost" size="sm" disabled={submitDisabled} onClick={() => void submit('')}>Start empty session</Button>
          )}
        </footer>
      </div>
    </div>
  );
}
