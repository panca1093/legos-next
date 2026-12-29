import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { inCopy } from './copy.mjs';

const root = mkdtempSync(join(tmpdir(), 'copy-test-'));
after(() => rmSync(root, { recursive: true }));
const git = (...args) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { cwd: root, encoding: 'utf8' });
git('init', '-q');
git('commit', '-q', '--allow-empty', '-m', 'one');

const until = async (what) => {
  for (let i = 0; i < 200 && !what(); i++) await new Promise((done) => setTimeout(done, 50));
  return Boolean(what());
};
const gone = (pid) => {
  try {
    process.kill(pid, 0);
    return false;
  } catch {
    return true;
  }
};
// Starts another program, writes its number down, and does not end.
const endless = (file) => `echo said; sleep 600 & echo $! > '${file}'; wait`;
const number = (file) => existsSync(file) && Number(readFileSync(file, 'utf8'));

test('copy: a program that does not end is stopped with all it started, and what it said is no result', async () => {
  const file = join(root, 'one');
  let copy;
  await inCopy(root, async (path, run) => {
    copy = path;
    assert.deepEqual(await run('sh', '-c', 'echo out; echo err >&2; exit 3'), { status: 3, stdout: 'out\n', stderr: 'err\n' });
    assert.deepEqual(await run('sh', '-c', endless(file)), { status: null, stdout: '', stderr: 'stopped after 1 seconds' });
    await assert.rejects(run('no-such-program'), /ENOENT/);
  }, 1000);
  assert.ok(await until(() => gone(number(file))), 'the program it started is stopped');
  assert.ok(!existsSync(copy), 'the copy is gone');
  assert.equal(git('worktree', 'list').trim().split('\n').length, 1);
});

// Runs `use` in a program of its own, sends Ctrl-C when `ready`, and gives what it said.
async function interrupted(use, ready) {
  const code = `import { inCopy } from ${JSON.stringify(join(import.meta.dirname, 'copy.mjs'))};
    await inCopy(${JSON.stringify(root)}, async (copy, run) => { console.log(copy); ${use}; console.log('went on'); });`;
  const child = spawn(process.execPath, ['--input-type=module', '-e', code]);
  const said = { out: '', err: '' };
  child.stdout.on('data', (part) => (said.out += part));
  child.stderr.on('data', (part) => (said.err += part));
  const ended = new Promise((done) => child.on('close', done));
  assert.ok(await until(() => ready(said)), 'it runs');
  child.kill('SIGINT');
  assert.equal(await ended, 1);
  assert.match(said.err, /stopped by Ctrl-C/);
  assert.doesNotMatch(said.out, /went on/);
  assert.ok(!existsSync(said.out.trim()), 'the copy is gone');
}

test('copy: Ctrl-C stops what runs and removes the copy', async () => {
  const file = join(root, 'two');
  await interrupted(`await run('sh', '-c', ${JSON.stringify(endless(file))})`, () => number(file));
  assert.ok(await until(() => gone(number(file))), 'the program it started is stopped');
});

test('copy: after Ctrl-C between two programs the next one does not start', async () => {
  const file = join(root, 'three');
  await interrupted(`await new Promise((done) => setTimeout(done, 1000)); await run('touch', '${file}')`, ({ out }) => out.includes('\n'));
  assert.ok(!existsSync(file));
});

test('copy: a missing program clears its timeout timer so Node exits at once', async () => {
  const code = `import { inCopy } from ${JSON.stringify(join(import.meta.dirname, 'copy.mjs'))};
    await inCopy(${JSON.stringify(root)}, async (_copy, run) => {
      try { await run('no-such-program-for-timer-test'); } catch {}
    }, 60_000);`;
  const start = Date.now();
  const child = spawn(process.execPath, ['--input-type=module', '-e', code]);
  const ended = new Promise((done) => child.on('close', done));
  const timer = setTimeout(() => child.kill('SIGKILL'), 5000);
  const status = await ended;
  clearTimeout(timer);
  assert.equal(status, 0);
  assert.ok(Date.now() - start < 4000, 'should exit immediately instead of waiting for the 60s timeout');
});

test('copy: a failed worktree add keeps its original error and cleans up dir and SIGINT listener', async () => {
  const notGit = mkdtempSync(join(tmpdir(), 'copy-not-git-'));
  const before = process.listenerCount('SIGINT');
  try {
    await assert.rejects(
      inCopy(notGit, async () => {}),
      (err) => {
        const msg = `${err.message} ${err.stderr ?? ''}`;
        assert.doesNotMatch(msg, /is not a working tree/, 'must not mask original error with worktree remove error');
        return true;
      },
    );
    assert.equal(process.listenerCount('SIGINT'), before, 'SIGINT listener must be removed');
  } finally {
    rmSync(notGit, { recursive: true, force: true });
  }
});
