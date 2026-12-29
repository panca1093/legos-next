import type { Schema } from './client.ts';
import type { BranchList } from './conversations.ts';

type Repo = NonNullable<Schema['SpaceTree']['repos']>[number];

/** Studio names the branch of a chat after its id, which tells the owner nothing. */
export const branchLabel = (branch: string) => !branch ? 'No branch' : branch.startsWith('legos/ses_') ? 'Own branch' : branch;

/** What the sidebar lists under a repository: its open chats, and the branches without one. */
export function repoTree(repo: Repo, catalog?: BranchList) {
  const worktrees = (repo.worktrees || []).map((worktree) => ({
    worktree,
    home: Boolean(worktree.external),
    branch: (worktree.external ? catalog?.current_branch : undefined) ?? worktree.branch ?? '',
    sessions: (worktree.sessions || []).filter((session) => !session.in_history),
  }));
  const homeBranch = catalog?.current_branch ?? worktrees.find(({ home }) => home)?.branch;
  const chats = worktrees
    .flatMap(({ worktree, home, branch, sessions }) => sessions.map((session) => ({ session, worktree, home, branch })))
    .sort((a, b) => Number(b.home) - Number(a.home));
  const known = new Set([homeBranch, ...worktrees.map(({ branch }) => branch)]);
  const others = [
    ...worktrees.filter(({ home, sessions }) => !home && !sessions.length).map(({ worktree, branch }) => ({ worktree, branch })),
    ...(catalog?.items || []).filter(({ name }) => !known.has(name)).map(({ name }) => ({ worktree: undefined, branch: name })),
  ];
  return { homeBranch, chats, others };
}
