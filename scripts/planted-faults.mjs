#!/usr/bin/env node
// Plants one bug at a time in a throw-away copy of HEAD and checks that the browser journeys turn red.
// Usage: node scripts/planted-faults.mjs [--only chat,goal]
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const ASK = 'server/crates/application/src/chat/mod.rs';

// Written on 2026-12-26, before the journeys. The fault about skills is the bug that the tools journey found.
export const FAULTS = [
  { journey: 'chat', where: 'screen', what: 'only the first piece of a growing reply is shown',
    file: 'web/src/lib/conversations.ts', find: "(previous?.text || '') + (delta.append || '')", put: "previous?.text || delta.append || ''" },
  { journey: 'chat', where: 'events', what: 'the end of a reply is saved but the window is not told',
    file: 'server/crates/application/src/chat/run.rs', find: 'topic: under.info.topic(),\n            data: message.to_string(),', put: 'topic: "node".into(),\n            data: message.to_string(),' },
  { journey: 'chat', where: 'server', what: 'Stop answers OK but the agent works on',
    file: ASK, find: 'self.node.stop_turns(id);', put: '' },
  { journey: 'chat', where: 'screen', what: 'a chat whose load failed is not loaded again',
    file: 'web/src/lib/stream.ts', find: 'this.retry = setTimeout(', put: 'if (this.seq !== undefined) this.retry = setTimeout(' },
  { journey: 'permission', where: 'server', what: 'Plan lets an agent edit files',
    file: 'server/crates/domain/src/chat.rs', find: 'if level == Level::Plan {', put: 'if level == Level::Plan && ordinary {' },
  { journey: 'permission', where: 'server', what: 'the engine hears yes when the user pressed Reject',
    file: ASK, find: 'agent, false);\n        Ok(selected)', put: 'agent, false);\n        Ok(selected.and(allow))' },
  { journey: 'permission', where: 'events', what: 'a question is shown only after a reload',
    file: 'web/src/components/app/useLiveData.ts', find: "if (frame.type === 'permission.requested') {", put: "if (frame.type === 'permission.request') {" },

  { journey: 'first-start', where: 'server', what: 'a pairing code works twice',
    file: 'server/crates/infrastructure/src/security/sqlite.rs', find: 'DELETE FROM pair_codes WHERE hash = ? AND', put: 'UPDATE pair_codes SET hash = hash WHERE hash = ? AND' },
  { journey: 'first-start', where: 'screen', what: 'the chosen engine is not the one the first agent gets',
    file: 'web/src/components/onboarding/FirstAgent.tsx', find: 'id: engineId, modelId,', put: 'id: engines[0]?.id ?? engineId, modelId,' },
  { journey: 'first-start', where: 'events', what: 'the first reply appears only after a reload',
    file: 'server/crates/domain/src/chat.rs', find: 'format!("agent:{}", self.agent_id)', put: 'format!("agent:{}", self.id)' },
  { journey: 'goal', where: 'server', what: 'a goal is delivered although a check failed',
    file: 'server/crates/application/src/work/drive.rs', find: 'self.node.shell(text(spec, "run"), cwd, seconds).await', put: '(true, self.node.shell(text(spec, "run"), cwd, seconds).await.1)' },
  { journey: 'goal', where: 'server', what: 'accepting pushes the branch but opens no pull request',
    file: 'server/crates/application/src/work/deliver.rs', find: 'self.node\n                            .pull_request(&repo, remote, branch, base, title, &body)\n                            .await', put: 'let _ = (base, title, body);\n                        Ok::<_, String>((42, "https://github.com/acme/repo/pull/42".to_owned()))' },
  { journey: 'goal', where: 'screen', what: 'the diff shown is not the one of the checked commit',
    file: 'web/src/components/work/useCode.ts', find: `tab?.kind === 'diff' ? { candidate: 'true' } : ownSession`, put: 'ownSession' },
  { journey: 'handoff', where: 'server', what: 'the session is led by the agent that offered, not the one chosen',
    file: 'server/crates/application/src/work/handoff.rs', find: 'lead_agent_id: agent["id"].as_str()', put: 'lead_agent_id: handoff["from_agent_id"].as_str()' },
  { journey: 'handoff', where: 'server', what: 'the result is never told to the chat that asked',
    file: 'server/crates/application/src/work/handoff.rs', find: 'if let Some(origin) = origin {', put: 'if let Some(origin) = origin.filter(|_| false) {' },
  { journey: 'handoff', where: 'screen', what: 'declining starts the work',
    file: 'web/src/components/chat/HandoffCard.tsx', find: `(action === 'accept' ? onAccept : onDecline)(id)`, put: 'onAccept(id)' },
  { journey: 'terminal', where: 'server', what: 'the shell ends when its view closes',
    file: 'server/crates/api/src/spaces/stream.rs', find: 'Some(Ok(Message::Close(_)) | Err(_)) | None => return,', put: 'Some(Ok(Message::Close(_)) | Err(_)) | None => {\n                    view.write(b"exit\\r").await;\n                    return;\n                }' },
  { journey: 'terminal', where: 'events', what: 'output made while away is lost on return',
    file: 'server/crates/infrastructure/src/spaces/terminals.rs', find: '(output.end - replay, replay)', put: '(output.end, replay - replay)' },
  { journey: 'terminal', where: 'screen', what: 'a new terminal opens outside the worktree of its session',
    file: 'web/src/components/work/useCode.ts', find: 'scopedTerminalTargets.find(({ id }) => id === worktree?.id) || scopedTerminalTargets[0]', put: `scopedTerminalTargets.find(({ kind }) => kind === 'source_id')` },
  { journey: 'tools', where: 'server', what: 'an agent gets a server that was not given to it',
    file: 'server/crates/domain/src/connections/delivery.rs', find: 'if !server.scope.allows(harness, agent) {', put: 'if !server.scope.allows(harness, agent) && agent.is_empty() {' },
  { journey: 'tools', where: 'server', what: 'a skill that is switched on does not reach the engine',
    file: 'server/crates/infrastructure/src/engines/acp.rs', find: 'dirs.is_object() || **dirs == true', put: '**dirs == true' },
  { journey: 'tools', where: 'screen', what: 'the switch shows on although saving failed',
    file: 'web/src/components/connections/SkillLibrary.tsx', find: 'const isAssigned = assigned.includes(id);', put: 'const isAssigned = assigned.includes(id) || !!error;' },
  { journey: 'budget', where: 'server', what: 'a turn starts above the limit',
    file: 'server/crates/application/src/ops/mod.rs', find: 'Ok(reached(tx, whose, Some(engine)).await?.into_iter().next())', put: 'Ok(reached(tx, whose, Some(engine)).await?.into_iter().nth(9))' },
  { journey: 'budget', where: 'server', what: 'raising the limit does not wake what waits',
    file: 'server/crates/application/src/ops/mod.rs', find: 'self.node.start_goal(&waiting.goal_id);', put: '' },
  { journey: 'budget', where: 'server', what: 'the card stays after the limit was raised',
    file: 'server/crates/application/src/ops/mod.rs', find: 'card.open = false;', put: '' },
  { journey: 'second-device', where: 'server', what: 'a revoked device can still read',
    file: 'server/crates/infrastructure/src/security/mod.rs', find: 'WHERE hash = ? AND revoked_at IS NULL', put: 'WHERE hash = ?' },
  { journey: 'second-device', where: 'events', what: 'an answer on one device leaves the question open on the other',
    file: 'web/src/components/app/useLiveData.ts', find: `if (frame.type === 'permission.resolved') {`, put: `if (frame.type === 'permission.answered') {` },
  { journey: 'second-device', where: 'screen', what: 'revoking removes the row but sends nothing',
    file: 'web/src/components/settings/GeneralSettings.tsx', find: `await api.request(\`/devices/\${id}\`, 'DELETE');`, put: '' },
];

const root = resolve(import.meta.dirname, '..');
const option = (name) => process.argv.indexOf(`--${name}`);
const only = option('only') > 0 ? process.argv[option('only') + 1].split(',') : undefined;

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const faults = FAULTS.filter((fault) => !only || only.includes(fault.journey));
  if (!faults.length) throw new Error(`no such journey: ${only}`);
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
    const done = run('npm', '--prefix', 'web', 'run', 'journeys');
    const output = done.stdout + done.stderr;
    const names = output.matchAll(/^ +\d+\) (\S+?):\d+/gm);
    const failed = [...new Set([...names].map((name) => name[1]))];
    if ((done.status !== 0) !== failed.length > 0) throw new Error(output.slice(-3000));
    return failed;
  };
  try {
    git('worktree', 'add', '--detach', copy, 'HEAD');
    // On a Mac this copy takes no space and saves building the packages again; elsewhere it fails and they are built.
    spawnSync('cp', ['-cR', join(root, 'server/target'), join(copy, 'server/target')]);
    symlinkSync(join(root, 'web/node_modules'), join(copy, 'web/node_modules'));
    must('sh', 'server/scripts/build-fakeengine.sh');
    build();
    const before = red();
    console.log(`without a fault: ${before.length ? `RED in ${before.join(' ')}` : 'green'}`);
    if (before.length) throw new Error('the journeys must be green before a fault is planted');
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
    console.log(`\n${caught} of ${faults.length} caught`);
    process.exitCode = caught === faults.length ? 0 : 1;
  } finally {
    git('worktree', 'remove', '--force', copy);
    rmSync(resolve(copy, '..'), { recursive: true, force: true });
  }
}
