import { useCallback, useLayoutEffect, useMemo, useState } from 'react';
import type { ReviewNote } from './CodeEditor';
import type { TerminalTarget } from './TerminalWorkspace';
import { type InspectorTab } from '../app/WorkbenchBar';
import { Client, errorText, type Schema } from '../../lib/client';
import { isCodeTab, type SessionTarget, type Tab } from '../../lib/conversations';
import { locateFile, type FileLink } from '../../lib/fileLinks';
import { previewUrl, usePreview, type WorktreeDiff } from '../../lib/code';
import { upsert, type Goal } from '../../lib/goals';
import { useWorkspace } from '../app/useWorkspace';
import { useLiveData } from '../app/useLiveData';
import { type StudioTab } from '../app/tabs';

type Deps = Pick<ReturnType<typeof useWorkspace>, 'trees' | 'agents' | 'worktrees'> & Pick<ReturnType<typeof useLiveData>, 'goals' | 'setGoals' | 'codeTick'> & {
  api: Client;
  conversation: Extract<Tab, { kind: 'agent' | 'session' }> | undefined;
  tab: Tab | undefined;
  tabScope: string;
  activeTabScope: string | null;
  activeSession: Schema['SessionSummary'] | undefined;
  activeSpaceId: string | undefined;
  explorerChoice: Record<string, string>;
  inspectorTab: InspectorTab;
  right: boolean;
  fullTerminal: boolean;
  open: (next: StudioTab | null) => void;
  setError: (message: string) => void;
};

export function useCode({ api, trees, agents, worktrees, goals, setGoals, codeTick, conversation, tab, tabScope, activeTabScope, activeSession, activeSpaceId, explorerChoice, inspectorTab, right, fullTerminal, open, setError }: Deps) {
  const [terminalEntryId, setTerminalEntryId] = useState<string>();
  const [draftTarget, setDraftTarget] = useState<SessionTarget | null>();
  const sessionTarget = tab?.kind === 'new' ? draftTarget : undefined;
  const activeCheckout = conversation?.kind === 'session'
    ? worktrees.find(({ sessions }) => sessions?.some(({ id }) => id === conversation.id))?.worktree : undefined;
  const choices = !isCodeTab(tab) && conversation?.kind === 'session' && activeSpaceId
    ? worktrees.filter(({ spaceId }) => spaceId === activeSpaceId).map(({ worktree }) => worktree)
    : [];
  const worktree = isCodeTab(tab)
    ? worktrees.find(({ worktree }) => worktree.id === tab.id)?.worktree || tab.worktree
    : choices.find(({ id }) => id === explorerChoice[conversation?.id || '']) || activeCheckout || choices[0];
  const terminalTargets: TerminalTarget[] = [
    ...worktrees.map(({ worktree, spaceId }): TerminalTarget => ({
      id: worktree.id, label: [worktree.repo, worktree.branch].filter(Boolean).join(' · '), kind: 'worktree_id', spaceId,
    })),
    ...trees.flatMap(({ space, repos, other_sources }) => [
      ...(repos || []).flatMap(({ source }) => source ? [source] : []),
      ...(other_sources || []).filter(({ kind }) => kind === 'folder'),
    ].flatMap((source): TerminalTarget[] => source.id && source.path ? [{
      id: source.id, label: source.name || source.path, kind: 'source_id', spaceId: space?.id,
    }] : [])),
  ];
  const terminalScope = sessionTarget?.spaceId || activeSession?.space_id || activeTabScope || tabScope;
  const scopedTerminalTargets = terminalScope === 'direct' ? terminalTargets : terminalTargets.filter(({ spaceId }) => spaceId === terminalScope);
  const draftTargetId = sessionTarget?.worktreeId || sessionTarget?.sourceId;
  const preferredTerminal = sessionTarget === null ? undefined : draftTargetId
    ? scopedTerminalTargets.find(({ id }) => id === draftTargetId)
    : scopedTerminalTargets.find(({ id }) => id === worktree?.id) || scopedTerminalTargets[0];

  const terminalBlocked = sessionTarget === null || (!!draftTargetId && !preferredTerminal);
  useLayoutEffect(() => {
    if (!fullTerminal) setTerminalEntryId(preferredTerminal?.id);
  }, [fullTerminal, preferredTerminal?.id]);
  const terminalEntryTarget = terminalTargets.find(({ id }) => id === terminalEntryId);

  const explorerEntry = worktrees.find((entry) => entry.worktree.id === worktree?.id);
  const explorerSpace = trees.find(({ space }) => space?.id === explorerEntry?.spaceId);
  const otherSources = explorerSpace ? [
    ...(explorerSpace.other_sources || []),
    ...(explorerSpace.repos || []).flatMap(({ source }) => source && source.id !== explorerEntry?.sourceId ? [source] : []),
  ] : [];
  const codeGoal = isCodeTab(tab) && tab.kind === 'diff' ? goals.find(({ id }) => id === tab.goalId) : undefined;
  // In the folder of the open chat, its own changes; elsewhere those of the folder.
  const ownSession = conversation?.kind === 'session' && worktree?.id === activeCheckout?.id ? { session_id: conversation.id } : undefined;
  const diff = usePreview<WorktreeDiff>(api,
    worktree && (inspectorTab === 'explorer' && right || isCodeTab(tab)) ? previewUrl(worktree.id, 'diff', tab?.kind === 'diff' ? { candidate: 'true' } : ownSession) : undefined,
    `${codeTick}:${codeGoal?.candidate?.sha || ''}`);

  function openFile(path: string, target = worktree, line?: number) {
    if (!target) return;
    open({ kind: 'file', id: target.id, key: `file:${target.id}:${path}`,
      path, line, label: path.split('/').at(-1) || path, worktree: target, spaceId: worktrees.find((entry) => entry.worktree.id === target.id)?.spaceId || activeSpaceId, origin: isCodeTab(tab) ? tab.origin : tab?.key });
  }

  function fileOpener(file: FileLink) {
    const found = locateFile(file.path, worktrees.map(({ worktree }) => worktree));
    return found && (() => openFile(found.path, found.root, file.line));
  }

  function openDiff(goal: Goal) {
    const id = goal.candidate?.worktree_id;
    if (!goal.id || !id) return;
    const checkout = worktrees.find(({ worktree }) => worktree.id === id)?.worktree;
    const source = trees.flatMap(({ repos }) => repos || []).find(({ source }) => source?.id === goal.candidate?.source_id)?.source;
    open({ kind: 'diff', id, key: `diff:${id}`, goalId: goal.id, label: 'Diff', spaceId: goal.space_id || activeSpaceId, origin: tab?.key,
      worktree: checkout || { id, repo: source?.name || 'Repository', branch: goal.candidate?.branch } });
  }

  const reviewGoal = tab?.kind === 'file' ? goals.find(({ candidate }) => candidate?.worktree_id === tab.id) : undefined;
  const reviewPath = tab?.kind === 'file' ? tab.path : undefined;
  const fixReviewNote = useCallback(async (goalId: string, noteId: string, agentId: string) => {
    try {
      await api.request(`/goals/${goalId}/review-notes/${noteId}/resolve`, 'POST', { action: 'fix', agent_id: agentId });
      const { data } = await api.request<Goal>(`/goals/${goalId}`);
      setGoals((items) => upsert(items, data));
      return true;
    } catch (reason) {
      setError(errorText(reason));
      return false;
    }
  }, [api]);
  const reviewNotes = useMemo((): ReviewNote[] | undefined => {
    if (!reviewGoal?.id) return undefined;
    const goalId = reviewGoal.id;
    const editor = reviewGoal.issues?.slice().reverse().find(({ kind, status }) => kind === 'edit' && status === 'done')?.agent_id;
    const fixer = agents.find(({ id }) => id === editor)?.name;
    return reviewGoal.issues?.flatMap((issue) => {
      const author = agents.find(({ id }) => id === issue.agent_id)?.name || 'Reviewer';
      return (issue.review_notes || []).flatMap(({ id, file, line, text, state }) => {
        if (!id || file !== reviewPath || !line || !text || state !== 'open') return [];
        return [{ id, line, text, author, fixer, onFix: editor && reviewGoal.status === 'review'
          ? () => fixReviewNote(goalId, id, editor) : undefined }];
      });
    });
  }, [reviewGoal, reviewPath, agents, fixReviewNote]);
  return { setDraftTarget, activeCheckout, choices, worktree, terminalTargets, preferredTerminal, terminalBlocked, terminalEntryTarget, otherSources, codeGoal, diff, openFile, fileOpener, openDiff, reviewPath, reviewNotes };
}
