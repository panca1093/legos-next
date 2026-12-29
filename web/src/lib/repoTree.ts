import type { Schema } from './client.ts';
import type { BranchList } from './conversations.ts';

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
      ...own.filter(({ chats }) => !chats.length).map(({ worktree, branch }) => ({ worktree, branch })),
      ...(catalog?.items || []).filter(({ name }) => !known.has(name)).map(({ name }) => ({ worktree: undefined, branch: name })),
    ],
  };
}
