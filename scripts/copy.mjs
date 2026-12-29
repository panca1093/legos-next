import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

// Ctrl-C, a closed terminal, and `kill`.
const SIGNALS = ['SIGINT', 'SIGHUP', 'SIGTERM'];
const INTERRUPTED = new Error('stopped from outside');

// Gives `use` a throw-away copy of HEAD, ready to build, and removes it afterwards.
export async function inCopy(root, use, limit = 15 * 60_000) {
  const copy = join(mkdtempSync(join(tmpdir(), 'legos-faults-')), 'repo');
  const git = (...args) => execFileSync('git', args, { cwd: root, stdio: 'pipe' });
  let running;
  let stopped = false;
  // A group of its own, so that a program that hangs is stopped with everything it started.
  const stop = () => {
    try {
      process.kill(-running.pid, 'SIGKILL');
    } catch {}
  };
  const interrupt = () => {
    stopped = true;
    stop();
  };
  for (const signal of SIGNALS) process.on(signal, interrupt);
  const run = (program, ...args) =>
    new Promise((done, fail) => {
      if (stopped) return fail(INTERRUPTED);
      // Without NODE_TEST_CONTEXT, which a test runner started by a test takes as its own.
      running = spawn(program, args, { cwd: copy, detached: true, stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, NODE_TEST_CONTEXT: undefined, CARGO_TARGET_DIR: join(copy, 'server/target') } });
      let late = false;
      const timer = setTimeout(() => {
        late = true;
        stop();
      }, limit);
      const said = { stdout: '', stderr: '' };
      for (const name of ['stdout', 'stderr']) running[name].setEncoding('utf8').on('data', (part) => (said[name] += part));
      running.on('error', fail);
      running.on('close', (status) => {
        clearTimeout(timer);
        if (stopped) fail(INTERRUPTED);
        // What a program said before it was stopped is no result.
        else done(late ? { status, stdout: '', stderr: `stopped after ${limit / 1000} seconds` } : { status, ...said });
      });
    });
  try {
    git('worktree', 'add', '--detach', copy, 'HEAD');
    // On a Mac this copy takes no space and saves building the packages again; elsewhere it fails and they are built.
    if (existsSync(join(root, 'server/target'))) spawnSync('cp', ['-cR', join(root, 'server/target'), join(copy, 'server/target')]);
    if (existsSync(join(root, 'web/node_modules'))) symlinkSync(join(root, 'web/node_modules'), join(copy, 'web/node_modules'));
    await use(copy, run);
  } finally {
    git('worktree', 'remove', '--force', copy);
    rmSync(resolve(copy, '..'), { recursive: true, force: true });
    for (const signal of SIGNALS) process.off(signal, interrupt);
  }
}
