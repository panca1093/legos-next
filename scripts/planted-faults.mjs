#!/usr/bin/env node
// Plants one bug at a time in a throw-away copy of HEAD and checks that the browser journeys turn red.
// Usage: node scripts/planted-faults.mjs [--only chat] [--old]     --old measures e2e/ instead
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const APP = 'web/src/App.tsx';
const ASK = 'server/crates/application/src/chat/mod.rs';

// Written on 2026-12-26, before the journeys. A fault without `file` gets its code with its journey, in phase 2.
export const FAULTS = [
  { journey: 'chat', where: 'screen', what: 'only the first piece of a growing reply is shown',
    file: 'web/src/lib/conversations.ts', find: "(previous?.text || '') + (delta.append || '')", put: "previous?.text || delta.append || ''" },
  { journey: 'chat', where: 'events', what: 'the end of a reply is saved but the window is not told',
    file: 'server/crates/application/src/chat/run.rs', find: 'topic: under.info.topic(),\n            data: message.to_string(),', put: 'topic: "node".into(),\n            data: message.to_string(),' },
  { journey: 'chat', where: 'server', what: 'Stop answers OK but the agent works on',
    file: ASK, find: 'self.node.stop_turns(id);', put: '' },
  { journey: 'permission', where: 'server', what: 'Plan lets an agent edit files',
    file: 'server/crates/domain/src/chat.rs', find: 'if level == Level::Plan {', put: 'if level == Level::Plan && ordinary {' },
  { journey: 'permission', where: 'server', what: 'the engine hears yes when the user pressed Reject',
    file: ASK, find: 'agent, false);\n        Ok(selected)', put: 'agent, false);\n        Ok(selected.and(allow))' },
  { journey: 'permission', where: 'events', what: 'a question is shown only after a reload',
    file: APP, find: "if (frame.type === 'permission.requested') {", put: "if (frame.type === 'permission.request') {" },

  { journey: 'first-start', where: 'server', what: 'a pairing code works twice' },
  { journey: 'first-start', where: 'screen', what: 'the chosen engine is not the one the first agent gets' },
  { journey: 'first-start', where: 'events', what: 'the first reply appears only after a reload' },
  { journey: 'goal', where: 'server', what: 'a goal is delivered although a check failed' },
  { journey: 'goal', where: 'server', what: 'accepting pushes the branch but opens no pull request' },
  { journey: 'goal', where: 'screen', what: 'the diff shown is not the one of the checked commit' },
  { journey: 'handoff', where: 'server', what: 'the session is led by the agent that offered, not the one chosen' },
  { journey: 'handoff', where: 'server', what: 'the result is never told to the chat that asked' },
  { journey: 'handoff', where: 'screen', what: 'declining starts the work' },
  { journey: 'terminal', where: 'server', what: 'the shell ends when its view closes' },
  { journey: 'terminal', where: 'events', what: 'output made while away is lost on return' },
  { journey: 'terminal', where: 'screen', what: 'a new terminal opens outside the worktree of its session' },
  { journey: 'tools', where: 'server', what: 'an agent gets a server that was not given to it' },
  { journey: 'tools', where: 'server', what: 'a skill that is switched on does not reach the engine' },
  { journey: 'tools', where: 'screen', what: 'the switch shows on although saving failed' },
  { journey: 'budget', where: 'server', what: 'a turn starts above the limit' },
  { journey: 'budget', where: 'server', what: 'raising the limit does not wake what waits' },
  { journey: 'budget', where: 'events', what: 'the card stays after the limit was raised' },
  { journey: 'second-device', where: 'server', what: 'a revoked device can still read' },
  { journey: 'second-device', where: 'events', what: 'an answer on one device leaves the question open on the other' },
  { journey: 'second-device', where: 'screen', what: 'revoking removes the row but sends nothing' },
];

const root = resolve(import.meta.dirname, '..');
const option = (name) => process.argv.indexOf(`--${name}`);
const old = option('old') > 0;
const only = option('only') > 0 ? process.argv[option('only') + 1] : undefined;

if (resolve(process.argv[1]) === import.meta.filename) {
  const faults = FAULTS.filter((fault) => fault.file && (!only || fault.journey === only));
  if (!faults.length) throw new Error(`no fault is written for ${only}`);
  // Ctrl-C also stops the program that runs now, which then throws, so `finally` cleans up.
  process.on('SIGINT', () => {});
  const copy = join(mkdtempSync(join(tmpdir(), 'legos-faults-')), 'repo');
  const git = (...args) => execFileSync('git', args, { cwd: root });
  const run = (program, ...args) => spawnSync(program, args, { cwd: copy, encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, CARGO_TARGET_DIR: join(copy, 'server/target') } });
  const must = (...command) => {
    const done = run(...command);
    if (done.status !== 0) throw new Error(`${command.join(' ')}\n${done.stdout}${done.stderr}`.slice(-3000));
  };
  const build = (...files) => {
    const touched = (part) => !files.length || files.some((file) => file.startsWith(part));
    if (touched('server/')) must('cargo', 'build', '--locked', '--manifest-path', 'server/Cargo.toml');
    if (touched('web/')) must('npm', '--prefix', 'web', 'run', 'build');
  };
  const red = () => {
    const done = old ? run('node', 'scripts/journeys.mjs') : run('npm', '--prefix', 'web', 'run', 'journeys');
    const output = done.stdout + done.stderr;
    const names = old ? output.matchAll(/^FAIL (\S+)/gm) : output.matchAll(/^ +\d+\) (\S+?):\d+/gm);
    const failed = [...new Set([...names].map((name) => name[1]))];
    if ((done.status !== 0) !== failed.length > 0) throw new Error(output.slice(-3000));
    return failed;
  };
  try {
    git('worktree', 'add', '--detach', copy, 'HEAD');
    // On a Mac this copy takes no space and saves building the packages again; elsewhere it fails and they are built.
    spawnSync('cp', ['-cR', join(root, 'server/target'), join(copy, 'server/target')]);
    for (const app of ['web', 'prototype']) symlinkSync(join(root, app, 'node_modules'), join(copy, app, 'node_modules'));
    must('sh', 'server/scripts/build-fakeengine.sh');
    build();
    const before = red();
    console.log(`without a fault: ${before.length ? `RED in ${before.join(' ')}` : 'green'}`);
    if (before.length && !old) throw new Error('the journeys must be green before a fault is planted');
    let caught = 0;
    let restored = [];
    for (const { journey, where, what, file, find, put } of faults) {
      const path = join(copy, file);
      const good = readFileSync(path, 'utf8');
      if (good.split(find).length !== 2) throw new Error(`"${what}": its place in ${file} is gone or not unique`);
      writeFileSync(path, good.replace(find, () => put));
      build(file, ...restored);
      const failed = red().filter((name) => !before.includes(name));
      if (failed.length) caught++;
      console.log(`${failed.length ? 'caught' : 'MISSED'}  ${journey} (${where}): ${what}${failed.length ? ` [${failed.join(' ')}]` : ''}`);
      writeFileSync(path, good);
      restored = [file];
    }
    console.log(`\n${caught} of ${faults.length} caught; ${FAULTS.filter((fault) => !fault.file).length} not written yet`);
    process.exitCode = caught === faults.length ? 0 : 1;
  } finally {
    git('worktree', 'remove', '--force', copy);
    rmSync(resolve(copy, '..'), { recursive: true, force: true });
  }
}
