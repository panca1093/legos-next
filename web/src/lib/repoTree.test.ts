import assert from 'node:assert/strict';
import test from 'node:test';
import { branchLabel, repoTree } from './repoTree.ts';

type Repo = Parameters<typeof repoTree>[0];
const chat = (id: string, in_history = false) => ({ id, title: id, in_history });
const repo = (...worktrees: object[]) => ({ source: { id: 'src', name: 'app', base_branch: 'old' }, worktrees }) as unknown as Repo;
const catalog = (current_branch: string, ...names: string[]) => ({ current_branch, items: names.map((name) => ({ name, current: name === current_branch })) }) as unknown as Parameters<typeof repoTree>[1];
const seen = (found: ReturnType<typeof repoTree>) => ({
  home: found.homeBranch,
  chats: found.chats.map(({ session, branch }) => `${session.id} on ${branch}`),
  others: found.others.map(({ branch }) => branch),
});

test('open chats stand under the repo, everything else is one of the other branches', () => {
  const own = { id: 'wt_own', branch: 'legos/ses_1', external: false, sessions: [chat('own')] };
  const goal = { id: 'wt_goal', branch: 'goal/ship', external: false, sessions: [] };
  const closed = { id: 'wt_closed', branch: 'legos/ses_2', external: false, sessions: [chat('closed', true)] };
  const home = { id: 'wt_home', branch: 'main', external: true, sessions: [chat('home')] };
  const names = ['main', 'feat/a', 'old', 'goal/ship', 'legos/ses_1', 'legos/ses_2'];
  for (const [what, found, want] of [
    ['a switch in the repo is followed, and the old name is only a branch', repoTree(repo(own, goal, closed, home), catalog('feat/a', ...names)),
      { home: 'feat/a', chats: ['home on feat/a', 'own on legos/ses_1'], others: ['goal/ship', 'legos/ses_2', 'main', 'old'] }],
    ['no branch in the repo', repoTree(repo(home), catalog('', 'main')), { home: '', chats: ['home on '], others: ['main'] }],
    ['no chat in the repo folder', repoTree(repo(goal, { ...home, sessions: [] }), catalog('main', 'main', 'goal/ship')), { home: 'main', chats: [], others: ['goal/ship'] }],
    ['git has not answered yet', repoTree(repo(own, home)), { home: 'main', chats: ['home on main', 'own on legos/ses_1'], others: [] }],
    ['nothing known', repoTree(repo()), { home: undefined, chats: [], others: [] }],
  ] as const) assert.deepEqual(seen(found), want, what);
});

test('a branch that Studio named is not shown by its id', () => {
  assert.deepEqual(['', 'legos/ses_01M', 'feat/a'].map(branchLabel), ['No branch', 'Own branch', 'feat/a']);
});
