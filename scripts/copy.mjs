import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const INTERRUPTED = new Error('stopped by Ctrl-C');

// Gives `use` a throw-away copy of HEAD, ready to build, and removes it afterwards.
export async function inCopy(root, use, limit = 15 * 60_000) {
  const copy = join(mkdtempSync(join(tmpdir(), 'legos-faults-')), 'repo');
  const git = (...args) => execFileSync('git', args, { cwd: root, stdio: 'pipe' });
  let running;
  let stopped = false;
  // A group of its own, so that a program that hangs is stopped with everything it started.
  const stop = () => {
    if (!running?.pid) return;
    try {
      process.kill(-running.pid, 'SIGKILL');
    } catch {}
  };
  const interrupt = () => {
    stopped = true;
    stop();
  };
  process.on('SIGINT', interrupt);
  const run = (program, ...args) =>
    new Promise((done, fail) => {
      if (stopped) return fail(INTERRUPTED);
      // Without NODE_TEST_CONTEXT, which a test runner started by a test takes as its own.
      const child = spawn(program, args, { cwd: copy, detached: true, stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, NODE_TEST_CONTEXT: undefined, CARGO_TARGET_DIR: join(copy, 'server/target') } });
      running = child;
      let late = false;
      const timer = setTimeout(() => {
        late = true;
        stop();
      }, limit);
      const finish = () => {
        clearTimeout(timer);
        if (running === child) running = undefined;
      };
      const said = { stdout: '', stderr: '' };
      for (const name of ['stdout', 'stderr']) child[name].setEncoding('utf8').on('data', (part) => (said[name] += part));
      child.on('error', (err) => {
        finish();
        fail(err);
      });
      child.on('close', (status) => {
        finish();
        if (stopped) fail(INTERRUPTED);
        // What a program said before it was stopped is no result.
        else done(late ? { status, stdout: '', stderr: `stopped after ${limit / 1000} seconds` } : { status, ...said });
      });
    });
  let added = false;
  try {
    git('worktree', 'add', '--detach', copy, 'HEAD');
    added = true;
    // On a Mac this copy takes no space and saves building the packages again; elsewhere it fails and they are built.
    if (existsSync(join(root, 'server/target'))) spawnSync('cp', ['-cR', join(root, 'server/target'), join(copy, 'server/target')]);
    if (existsSync(join(root, 'web/node_modules'))) symlinkSync(join(root, 'web/node_modules'), join(copy, 'web/node_modules'));
    await use(copy, run);
  } finally {
    try {
      if (added) git('worktree', 'remove', '--force', copy);
    } finally {
      rmSync(resolve(copy, '..'), { recursive: true, force: true });
      process.off('SIGINT', interrupt);
    }
  }
}
