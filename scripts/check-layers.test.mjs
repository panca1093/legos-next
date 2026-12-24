import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';

const script = join(import.meta.dirname, 'check-layers.mjs');

function check(files) {
  const root = mkdtempSync(join(tmpdir(), 'layers-'));
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, file)), { recursive: true });
    writeFileSync(join(root, file), text);
  }
  const result = spawnSync(process.execPath, [script, root], { encoding: 'utf8' });
  rmSync(root, { recursive: true, force: true });
  return { status: result.status, output: result.stdout + result.stderr };
}

const file = (crate, path) => `server/crates/${crate}/src/${path}`;

test('an area may use areas to its left, itself and shared code', () => {
  const result = check({
    [file('application', 'chat/send.rs')]: 'use crate::memory::ports::Notes;\nuse crate::ports::Database;\nuse domain::{Error, security::Device};\n',
    [file('application', 'memory/mod.rs')]: 'pub mod ports;\nuse super::memory::ports::Notes;\n// crate::chat in a comment is fine\n',
    [file('application', 'lib.rs')]: 'pub mod chat;\npub use crate::chat::Send;\n',
    [file('infrastructure', 'process.rs')]: 'Command::new(program)\n',
    [file('legacy', 'exec.rs')]: 'fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() { Command::new("git"); }\n}\n',
    [file('legacy', 'tests/home.rs')]: 'Command::new("git")\n',
    [file('legacy', 'chat.rs')]: 'use crate::goal;\n',
  });
  assert.equal(result.status, 0, result.output);
});

test('what is refused', () => {
  for (const [name, path, text] of [
    ['a use of an area to the right', file('application', 'memory/mod.rs'), 'use crate::chat::Kind;\n'],
    ['inside a list', file('api', 'memory.rs'), 'use application::{\n    ports::Database,\n    work::Goal,\n};\n'],
    ['a full path', file('infrastructure', 'memory.rs'), 'fn a() { domain::spaces::open(); }\n'],
    ['an area from shared code', file('application', 'ports.rs'), 'use crate::memory::Note;\n'],
    ['a program started elsewhere', file('legacy', 'exec.rs'), 'let c = Command::new("git");\n#[cfg(test)]\nmod tests {}\n'],
    ['a program started after a test module in its own file', file('legacy', 'lib.rs'), '#[cfg(test)]\nmod tests;\nfn run() { Command::new("git"); }\n'],
    ['a program with tokens outside git and gh', file('legacy', 'node.rs'), 'process::with_tokens(path)\n'],
    ['a program started elsewhere in a new crate', file('infrastructure', 'engines/run.rs'), 'tokio::process::Command::new("git")\n'],
  ]) {
    const result = check({ [path]: text });
    assert.equal(result.status, 1, `${name}: ${result.output}`);
    assert.match(result.output, new RegExp(path), name);
  }
});
