import type { Schema } from './client.ts';
import type { BranchList, SessionTarget } from './conversations.ts';

type Repo = NonNullable<Schema['SpaceTree']['repos']>[number];

/** Studio names the branch of a chat after its id, which tells the owner nothing. */
export const branchLabel = (branch: string) => !branch ? 'No branch' : branch.startsWith('legos/ses_') ? 'Own branch' : branch;

/** How long ago, in one unit: seconds, minutes, hours, then days however many. */
export function age(since: string, now: number) {
  const seconds = Math.max(0, Math.floor((now - Date.parse(since)) / 1000));
  if (seconds < 60) return `${seconds}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m`;
  return seconds < 86_400 ? `${Math.floor(seconds / 3600)}h` : `${Math.floor(seconds / 86_400)}d`;
}

/** What the sidebar lists under a repository: its own folder, the worktrees with open chats, and the branches without one. */
export function repoTree(repo: Repo, catalog?: BranchList) {
  const worktrees = (repo.worktrees || []).map((worktree) => ({
    worktree,
    home: Boolean(worktree.external),
    branch: worktree.branch ?? '',
    chats: (worktree.sessions || []).filter((session) => !session.in_history),
  }));
  const own = worktrees.filter(({ home }) => !home);
  const homes = worktrees.filter(({ home }) => home);
  const homeBranch = catalog?.current_branch ?? homes[0]?.branch;
  const known = new Set([homeBranch, ...own.map(({ branch }) => branch)]);
  return {
    folders: [
      ...(homeBranch === undefined ? [] : [{ worktree: undefined, home: true, branch: homeBranch, chats: homes.flatMap(({ chats }) => chats) }]),
      ...own.filter(({ chats }) => chats.length > 0),
    ],
    others: [
      // Without an open chat it may go; the server still refuses one that is in use.
      ...own.filter(({ chats }) => !chats.length).map(({ worktree, branch }) => ({ worktree, branch, removable: worktree.id })),
      ...(catalog?.items || []).filter(({ name }) => !known.has(name)).map(({ name }) => ({ worktree: undefined, branch: name, removable: undefined })),
    ],
  };
}

/** Hands over the folder and not its branch: the name on the screen can be old, or missing. */
export const folderTarget = (worktree?: { id?: string; external?: boolean }): Pick<SessionTarget, 'worktreeId'> =>
  ({ worktreeId: worktree?.external ? undefined : worktree?.id });

type ChatStart = { mode: 'none' | 'checkout' | 'reuse' | 'existing'; branch?: string; worktreeId?: string } | { refused: string };

/** Where a new chat runs, given where it was started from. Nothing while the branches of the repository are not known. */
export function chatStart(sourceId: string, from: { worktreeId?: string; branch?: string }, catalog?: BranchList): ChatStart | undefined {
  if (!sourceId) return { mode: 'none' };
  if (from.worktreeId) return { mode: 'reuse', worktreeId: from.worktreeId };
  if (!catalog) return undefined;
  const current = catalog.current_branch || undefined;
  if (!from.branch || from.branch === current) return { mode: 'checkout', branch: current };
  const found = catalog.items?.find(({ name }) => name === from.branch);
  if (!found) return { refused: 'This branch is no longer available. Reopen it from the workspace tree.' };
  if (found.worktree_id) return { mode: 'reuse', worktreeId: found.worktree_id };
  if (found.checked_out_elsewhere) return { refused: `${from.branch} is checked out in another folder, so a chat cannot start on it here.` };
  return { mode: 'existing', branch: from.branch };
}
