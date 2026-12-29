import type { Schema } from './client.ts';
import type { BranchList } from './conversations.ts';

type Repo = NonNullable<Schema['SpaceTree']['repos']>[number];

/** Studio names the branch of a chat after its id, which tells the owner nothing. */
export const branchLabel = (branch: string) => !branch ? 'No branch' : branch.startsWith('legos/ses_') ? 'Own branch' : branch;

/** What the sidebar lists under a repository: the open chats of each folder, and the branches without one. */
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
    homeBranch,
    homeChats: homes.flatMap(({ chats }) => chats),
    folders: own.filter(({ chats }) => chats.length > 0),
    others: [
      ...own.filter(({ chats }) => !chats.length).map(({ worktree, branch }) => ({ worktree, branch })),
      ...(catalog?.items || []).filter(({ name }) => !known.has(name)).map(({ name }) => ({ worktree: undefined, branch: name })),
    ],
  };
}
