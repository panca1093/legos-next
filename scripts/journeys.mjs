#!/usr/bin/env node
// Runs the browser journeys in e2e/ with the fake engine, several at a time.
// Usage: node scripts/journeys.mjs [name ...] [--jobs 3]
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
export const LEFT_OUT = {
  'app-install.sh': 'needs the packaged Mac app',
  'studio-start.sh': 'needs the packaged release',
  'f10-ask-mode.py': 'spends real tokens',
  'f10-smoke.py': 'spends real tokens',
  'live_approval.py': 'spends real tokens',
  'f4.py': 'needs the memory model (118 MB)',
  'f4-ui.mjs': 'needs the memory model (118 MB)',
  'onboarding.mjs': 'a helper of other journeys',
  'skills-settings.mjs': 'a helper of other journeys',
};
// These use a node that verify-env.mjs starts; the others start their own.
const ON_VERIFY_NODE = ['external-history-ui.mjs', 'g11-memory.mjs', 'g11-ui.mjs', 'g12-ui.mjs', 'g13-files-ui.mjs'];
const EXTRA_ENV = {
  'g11-ui.mjs': { LEGOS_FAKE_MODELS: '[{"id":"small","name":"Small"},{"id":"large","name":"Large"}]' },
};
// Settings of the person who runs this: a test server would read their engine settings and sign-in.
const PERSONAL = ['XDG_CONFIG_HOME', 'CLAUDE_CONFIG_DIR', 'CODEX_HOME', 'GEMINI_CLI_HOME', 'COPILOT_HOME', 'KIMI_CODE_HOME', 'OPENCODE_CONFIG'];
const NO_OPTIONS = ['install.sh', 'pwa-cache.mjs'];
const LIMIT_MS = 6 * 60_000;

export const journeys = () =>
  readdirSync(join(root, 'e2e')).filter((file) => /\.(mjs|py|sh)$/.test(file) && !(file in LEFT_OUT)).sort();

const PROGRAM = { mjs: process.execPath, py: 'python3', sh: 'sh' };

const running = new Set();

function call(program, args, log, extra = {}) {
  return new Promise((done) => {
    const child = spawn(program, args, { cwd: root, detached: true, env: { ...process.env, ...Object.fromEntries(PERSONAL.map((name) => [name, undefined])), ...extra } });
    running.add(child.pid);
    const timer = setTimeout(() => {
      log.push(`stopped after ${LIMIT_MS / 60_000} minutes`);
      process.kill(-child.pid, 'SIGKILL');
    }, LIMIT_MS);
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (text) => log.push(String(text)));
    child.on('close', (code) => {
      clearTimeout(timer);
      running.delete(child.pid);
      done(code === 0);
    });
  });
}

async function run(file, shots) {
  const script = join('e2e', file);
  const program = PROGRAM[file.split('.').pop()];
  const log = [];
  const start = Date.now();
  let ok;
  if (ON_VERIFY_NODE.includes(file)) {
    const id = `journey-${process.pid}-${file.split('.')[0]}`;
    const node = (command) => call(process.execPath, ['.agents/skills/verify-legos/scripts/verify-env.mjs', command, '--run-id', id], log, EXTRA_ENV[file]);
    ok = await node('launch') && await call(program, [script, id], log);
    ok = await node('cleanup') && ok;
  } else {
    const options = ['--studio', 'daemon/target/debug/studio', '--fakeengine', 'daemon/target/fakeengine'];
    if (file.endsWith('.mjs')) options.push('--shots', join(shots, file.split('.')[0]));
    ok = await call(program, [script, ...(NO_OPTIONS.includes(file) ? [] : options)], log);
  }
  return { file, ok, seconds: Math.round((Date.now() - start) / 1000), log: log.join('') };
}

async function main(args) {
  const at = args.indexOf('--jobs');
  const jobs = at < 0 ? 3 : Number(args.splice(at, 2)[1]);
  for (const file of ['daemon/target/debug/studio', 'daemon/target/fakeengine', 'web/node_modules']) {
    if (!existsSync(join(root, file))) throw new Error(`missing ${file}: run scripts/check.sh journeys`);
  }
  const named = args.map((name) => journeys().find((file) => file.split('.')[0] === name.split('.')[0]) ?? `${name}?`);
  const unknown = named.filter((file) => file.endsWith('?'));
  if (unknown.length) throw new Error(`no such journey: ${unknown.join(' ')}`);
  const waiting = named.length ? named : journeys();
  const out = mkdtempSync(join(tmpdir(), 'legos-journeys-'));
  const results = [];
  let stopped = false;
  // The journeys that run now are stopped; a node of verify-env.mjs is then still cleaned up by run().
  for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, () => {
    stopped = true;
    waiting.length = 0;
    for (const pid of running) process.kill(-pid, 'SIGTERM');
  });
  await Promise.all(Array.from({ length: jobs }, async () => {
    for (let file = waiting.shift(); file; file = waiting.shift()) {
      const result = await run(file, out);
      results.push(result);
      writeFileSync(join(out, `${file}.log`), result.log);
      console.log(`${result.ok ? 'ok  ' : 'FAIL'} ${file} ${result.seconds}s`);
    }
  }));
  const failed = results.filter((result) => !result.ok);
  for (const { file, log } of failed) console.log(`\n--- ${file}, the last lines\n${log.trimEnd().split('\n').slice(-25).join('\n')}`);
  console.log(`\n${results.length - failed.length} of ${results.length} journeys passed; logs and pictures: ${out}`);
  process.exitCode = stopped ? 130 : failed.length ? 1 : 0;
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) await main(process.argv.slice(2));
