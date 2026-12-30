import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

// Ctrl-C, a closed terminal, `kill`, and Ctrl-\.
const SIGNALS = ['SIGINT', 'SIGHUP', 'SIGTERM', 'SIGQUIT'];
const INTERRUPTED = new Error('stopped from outside');

// Starts a program in a group of its own: a signal of the terminal does not reach it, and `stop` reaches everything it started.
function start(program, args, { grace, ...options }) {
  const child = spawn(program, args, { ...options, detached: true, stdio: ['ignore', 'pipe', 'pipe'] });
  const kill = (signal) => {
    try {
      process.kill(-child.pid, signal);
    } catch {}
  };
  let last;
  let drain;
  const cut = () => {
    kill('SIGKILL');
    // A child in a group of its own may hold the output, and `close` waits for it.
    child.stdout.destroy();
    child.stderr.destroy();
  };
  // First as Ctrl-C does, because only the program itself can close a browser that has its own group.
  const stop = () => {
    if (last) return;
    kill('SIGINT');
    last = setTimeout(cut, grace);
  };
  const said = { stdout: '', stderr: '' };
  for (const name of ['stdout', 'stderr']) child[name].setEncoding('utf8').on('data', (part) => (said[name] += part));
  const ended = new Promise((done, fail) => {
    child.on('error', fail);
    // What the program left running may hold the output for ever.
    child.on('exit', () => (drain = setTimeout(cut, grace)));
    child.on('close', (status) => {
      clearTimeout(last);
      clearTimeout(drain);
      kill('SIGKILL');
      done({ status, ...said });
    });
  });
  return { child, stop, ended };
}

// Gives `use` a throw-away copy of HEAD, ready to build, and removes it afterwards.
export async function inCopy(root, use, limit = 15 * 60_000, grace = 5_000) {
  const copy = join(mkdtempSync(join(tmpdir(), 'legos-faults-')), 'repo');
  let running;
  let stopped = false;
  const interrupt = () => {
    stopped = true;
    running?.stop();
  };
  for (const signal of SIGNALS) process.on(signal, interrupt);
  // Closed output, as after `| head -1`.
  for (const stream of [process.stdout, process.stderr]) stream.on('error', interrupt);
  // Runs a program that a signal and the time limit stop.
  const stoppable = async (program, args, options) => {
    if (stopped) throw INTERRUPTED;
    const mine = (running = start(program, args, { ...options, grace }));
    let late = false;
    const timer = setTimeout(() => {
      late = true;
      mine.stop();
    }, limit);
    // A program that ended in time is not late, whatever still holds its output.
    mine.child.on('exit', () => clearTimeout(timer));
    try {
      const result = await mine.ended;
      if (stopped) throw INTERRUPTED;
      // What a program said before it was stopped is no result.
      return late ? { status: null, stdout: '', stderr: `stopped after ${limit / 1000} seconds` } : result;
    } finally {
      clearTimeout(timer);
      running = undefined;
    }
  };
  const git = async (args, how = stoppable) => {
    const { status, stderr } = await how('git', args, { cwd: root });
    if (status !== 0) throw new Error(`git ${args.join(' ')} failed: ${stderr.trim()}`);
  };
  const unstoppable = (program, args, options) => start(program, args, { ...options, grace }).ended;
  const run = (program, ...args) => {
    // Without NODE_TEST_CONTEXT, which a test runner started by a test takes as its own.
    const env = { ...process.env, NODE_TEST_CONTEXT: undefined, CARGO_TARGET_DIR: join(copy, 'server/target') };
    return stoppable(program, args, { cwd: copy, env });
  };
  let added = false;
  try {
    await git(['worktree', 'add', '--detach', copy, 'HEAD']);
    added = true;
    // On a Mac this copy takes no space and saves building the packages again; elsewhere it fails and they are built.
    if (existsSync(join(root, 'server/target'))) await stoppable('cp', ['-cR', join(root, 'server/target'), join(copy, 'server/target')], { cwd: root });
    if (existsSync(join(root, 'web/node_modules'))) symlinkSync(join(root, 'web/node_modules'), join(copy, 'web/node_modules'));
    await use(copy, run);
  } finally {
    try {
      // A killed `add` can leave a locked record, and a folder that git refuses to remove.
      if (!added) rmSync(copy, { recursive: true, force: true });
      await git(['worktree', 'remove', '--force', '--force', copy], unstoppable).catch((error) => {
        if (added) throw error;
      });
    } finally {
      rmSync(resolve(copy, '..'), { recursive: true, force: true });
      for (const signal of SIGNALS) process.off(signal, interrupt);
      for (const stream of [process.stdout, process.stderr]) stream.off('error', interrupt);
    }
  }
}
