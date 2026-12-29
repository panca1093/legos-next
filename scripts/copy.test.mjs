import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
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
    assert.deepEqual(await run('sh', '-c', 'touch new; echo out; echo err >&2; exit 3'), { status: 3, stdout: 'out\n', stderr: 'err\n' });
    assert.deepEqual(await run('sh', '-c', endless(file)), { status: null, stdout: '', stderr: 'stopped after 1 seconds' });
    await assert.rejects(run('no-such-program'), /ENOENT/);
    assert.equal((await run('sh', '-c', `sleep 600 >/dev/null 2>&1 & echo $! > '${file}-after'`)).status, 0);
    assert.ok(await until(() => gone(number(`${file}-after`))), 'what a program leaves when it ends is stopped');
  }, 1000, 500);
  assert.ok(await until(() => gone(number(file))), 'the program it started is stopped');
  assert.ok(!existsSync(copy), 'the copy is gone');
  assert.equal(git('worktree', 'list').trim().split('\n').length, 1);
});

// A git that takes its time for one part of the work, and writes down when that starts.
const slowGit = (part) => {
  const bin = mkdtempSync(join(root, 'bin-'));
  const real = execFileSync('which', ['git'], { encoding: 'utf8' }).trim();
  writeFileSync(join(bin, 'git'), `#!/bin/sh\nif [ "$2" = ${part} ]; then touch '${bin}/slow'; sleep 1; fi\nexec '${real}' "$@"\n`);
  chmodSync(join(bin, 'git'), 0o755);
  return bin;
};

// Runs `use` in a program of its own, sends the signals to all of its group as a terminal does, each when it is `ready`, and gives what it said.
async function interrupted(use, ready, { signal = 'SIGINT', bin = root, grace = 1000 } = {}) {
  const code = `import { inCopy } from ${JSON.stringify(join(import.meta.dirname, 'copy.mjs'))};
    await inCopy(${JSON.stringify(root)}, async (copy, run) => { console.log(copy); ${use}; console.log('went on'); }, 60_000, ${grace});`;
  const temp = mkdtempSync(join(root, 'temp-'));
  const child = spawn(process.execPath, ['--input-type=module', '-e', code], { detached: true, env: { ...process.env, TMPDIR: temp, PATH: `${bin}:${process.env.PATH}` } });
  const said = { out: '', err: '' };
  child.stdout.on('data', (part) => (said.out += part));
  child.stderr.on('data', (part) => (said.err += part));
  const ended = new Promise((done) => child.on('close', done));
  for (const when of [ready].flat()) {
    assert.ok(await until(() => when(said)), `it runs: ${said.err}`);
    process.kill(-child.pid, signal);
  }
  assert.equal(await ended, 1);
  assert.match(said.err, /stopped from outside/);
  assert.doesNotMatch(said.out, /went on/);
  assert.deepEqual(readdirSync(temp), [], 'the copy is gone');
  assert.ok(!git('worktree', 'list', '--porcelain').includes(temp), 'its record is gone');
  return said;
}

for (const signal of ['SIGINT', 'SIGHUP', 'SIGTERM', 'SIGQUIT'])
  test(`copy: one signal, ${signal}, stops what runs and removes the copy`, async () => {
    const file = join(root, signal);
    await interrupted(`await run('sh', '-c', ${JSON.stringify(endless(file))})`, () => number(file), { signal });
    assert.ok(await until(() => gone(number(file))), 'the program it started is stopped');
  });

test('copy: a program with a browser in a group of its own gets time to clean up', async () => {
  const file = join(root, 'browser');
  const program = `const browser = require('node:child_process').spawn('sleep', ['600'], { detached: true, stdio: 'ignore' });
    process.on('SIGINT', () => setTimeout(() => { browser.kill(); process.exit(1); }, 300));
    require('node:fs').writeFileSync(${JSON.stringify(file)}, String(browser.pid));
    setInterval(() => {}, 1000);`;
  await interrupted(`await run(process.execPath, '-e', ${JSON.stringify(program)})`, () => number(file));
  assert.ok(await until(() => gone(number(file))), 'the browser is closed');
});

test('copy: what a stopped program leaves in its group is stopped too', async () => {
  const file = join(root, 'left');
  await interrupted(`await run('sh', '-c', ${JSON.stringify(`trap 'exit 1' INT; sleep 600 >/dev/null 2>&1 & echo $! > '${file}'; wait`)})`, () => number(file));
  assert.ok(await until(() => gone(number(file))));
});

test('copy: a second Ctrl-C lets the clean-up finish', async () => {
  const file = join(root, 'twice');
  const bin = slowGit('remove');
  await interrupted(`await run('sh', '-c', ${JSON.stringify(endless(file))})`, [() => number(file), () => existsSync(join(bin, 'slow'))], { bin });
});

test('copy: after Ctrl-C while the copy is made nothing starts', async () => {
  const bin = slowGit('add');
  const { out } = await interrupted('', () => existsSync(join(bin, 'slow')), { bin });
  assert.equal(out, '');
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
  const count = () => [process.listenerCount('SIGINT'), process.stdout.listenerCount('error'), process.stderr.listenerCount('error')];
  const before = count();
  try {
    await assert.rejects(
      inCopy(notGit, async () => {}),
      (err) => {
        assert.match(err.message, /worktree add/, 'the first error, not one of the clean-up');
        return true;
      },
    );
    assert.deepEqual(count(), before, 'the listeners must be removed');
  } finally {
    rmSync(notGit, { recursive: true, force: true });
  }
  const hooked = mkdtempSync(join(root, 'hooked-'));
  const own = (...args) => git('-C', hooked, ...args);
  own('init', '-q');
  own('config', 'core.hooksPath', '.git/hooks');
  own('commit', '-q', '--allow-empty', '-m', 'one');
  writeFileSync(join(hooked, '.git/hooks/post-checkout'), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
  await assert.rejects(inCopy(hooked, async () => {}), /worktree add/);
  assert.equal(own('worktree', 'list').trim().split('\n').length, 1, 'its record is gone');
});

for (const name of ['stdout', 'stderr'])
  test(`copy: closed output, ${name}, stops the run and removes the copy`, async () => {
    const went = join(root, `went-${name}`);
    const print = name === 'stdout' ? 'log' : 'error';
    const code = `import { writeFileSync } from 'node:fs';
      import { inCopy } from ${JSON.stringify(join(import.meta.dirname, 'copy.mjs'))};
      await inCopy(${JSON.stringify(root)}, async (_copy, run) => {
        for (let i = 0; i < 100; i++) { console.${print}('line'); await run('sleep', '0.05'); }
        writeFileSync(${JSON.stringify(went)}, '');
      });`;
    const temp = mkdtempSync(join(root, 'temp-'));
    const child = spawn(process.execPath, ['--input-type=module', '-e', code], { env: { ...process.env, TMPDIR: temp } });
    child.stdout.resume();
    child.stderr.resume();
    child[name].once('data', () => child[name].destroy());
    assert.equal(await new Promise((done) => child.on('close', done)), 1);
    assert.ok(!existsSync(went), 'it did not go on');
    assert.deepEqual(readdirSync(temp), [], 'the copy is gone');
    assert.ok(!git('worktree', 'list', '--porcelain').includes(temp), 'its record is gone');
  });

// Starts a `sleep` in a group of its own that keeps the output, and does not end.
const holder = (file) => `const sleep = require('node:child_process').spawn('sleep', ['600'], { detached: true, stdio: 'inherit' });
  require('node:fs').writeFileSync(${JSON.stringify(file)}, String(sleep.pid));
  setInterval(() => {}, 1000);`;
const stopPid = (file) => {
  const pid = number(file);
  if (pid && !gone(pid)) process.kill(pid, 'SIGKILL');
};
// Kills the holder late, so that a run that waits for it fails instead of hanging.
async function held(file, run) {
  const watchdog = setTimeout(stopPid, 30_000, file);
  try {
    await run();
  } finally {
    clearTimeout(watchdog);
    stopPid(file);
  }
}

test('copy: a child that holds the output does not keep a run past its time limit', async () => {
  const file = join(root, 'holds-limit');
  await held(file, () =>
    inCopy(root, async (_copy, run) => {
      const from = Date.now();
      assert.equal((await run(process.execPath, '-e', holder(file))).status, null);
      assert.ok(Date.now() - from < 2000 + 500 + 10_000, 'ends after the limit and the grace');
    }, 2000, 500),
  );
});

test('copy: a child that holds the output does not keep a run past a signal', async () => {
  const file = join(root, 'holds-signal');
  let from;
  await held(file, async () => {
    await interrupted(`await run(process.execPath, '-e', ${JSON.stringify(holder(file))})`, () => number(file) && (from = Date.now()));
    assert.ok(Date.now() - from < 1000 + 10_000, 'ends after the grace');
  });
});

test('copy: a second Ctrl-C while a program cleans up does not reach it', async () => {
  const file = join(root, 'slow-browser');
  const program = `const browser = require('node:child_process').spawn('sleep', ['600'], { detached: true, stdio: 'ignore' });
    let signals = 0;
    process.on('SIGINT', () => { if (signals++) process.exit(1); setTimeout(() => { browser.kill(); process.exit(1); }, 800); });
    require('node:fs').writeFileSync(${JSON.stringify(file)}, String(browser.pid));
    setInterval(() => {}, 1000);`;
  let first;
  try {
    const ready = [() => number(file) && (first = Date.now()), () => Date.now() - first >= 300];
    await interrupted(`await run(process.execPath, '-e', ${JSON.stringify(program)})`, ready, { grace: 20_000 });
    assert.ok(await until(() => gone(number(file))), 'the browser is closed');
  } finally {
    stopPid(file);
  }
});

test('copy: a program that stops at once does not keep node for the grace time', async () => {
  const code = `import { inCopy } from ${JSON.stringify(join(import.meta.dirname, 'copy.mjs'))};
    await inCopy(${JSON.stringify(root)}, async (_copy, run) => { await run('sleep', '600'); }, 500, 60_000);`;
  const child = spawn(process.execPath, ['--input-type=module', '-e', code]);
  const timer = setTimeout(() => child.kill('SIGKILL'), 30_000);
  assert.equal(await new Promise((done) => child.on('close', done)), 0);
  clearTimeout(timer);
});

test('copy: a worktree that cannot be removed is an error', async () => {
  const bin = mkdtempSync(join(root, 'bin-'));
  const real = execFileSync('which', ['git'], { encoding: 'utf8' }).trim();
  writeFileSync(join(bin, 'git'), `#!/bin/sh\n[ "$2" = remove ] && exit 1\nexec '${real}' "$@"\n`, { mode: 0o755 });
  const path = process.env.PATH;
  process.env.PATH = `${bin}:${path}`;
  try {
    await assert.rejects(inCopy(root, async () => {}), /worktree remove/);
  } finally {
    process.env.PATH = path;
    git('worktree', 'prune');
  }
});
