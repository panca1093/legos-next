import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

// Gives `use` a throw-away copy of HEAD, ready to build, and removes it afterwards.
export async function inCopy(root, use) {
  // Ctrl-C also stops the program that runs now, which then throws, so `finally` cleans up.
  process.on('SIGINT', () => {});
  const copy = join(mkdtempSync(join(tmpdir(), 'legos-faults-')), 'repo');
  const git = (...args) => execFileSync('git', args, { cwd: root, stdio: 'pipe' });
  // Without NODE_TEST_CONTEXT, which a test runner started by a test takes as its own.
  const run = (program, ...args) => spawnSync(program, args, { cwd: copy, encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, NODE_TEST_CONTEXT: undefined, CARGO_TARGET_DIR: join(copy, 'server/target') } });
  try {
    git('worktree', 'add', '--detach', copy, 'HEAD');
    // On a Mac this copy takes no space and saves building the packages again; elsewhere it fails and they are built.
    if (existsSync(join(root, 'server/target'))) spawnSync('cp', ['-cR', join(root, 'server/target'), join(copy, 'server/target')]);
    if (existsSync(join(root, 'web/node_modules'))) symlinkSync(join(root, 'web/node_modules'), join(copy, 'web/node_modules'));
    await use(copy, run);
  } finally {
    git('worktree', 'remove', '--force', copy);
    rmSync(resolve(copy, '..'), { recursive: true, force: true });
  }
}
