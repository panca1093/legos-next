import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';

const script = join(import.meta.dirname, 'test-gaps.mjs');
const dir = mkdtempSync(join(tmpdir(), 'gaps-test-'));
after(() => rmSync(dir, { recursive: true }));
const git = (...args) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { cwd: dir, encoding: 'utf8' }).trim();
const write = (file, text) => {
  mkdirSync(join(dir, file, '..'), { recursive: true });
  writeFileSync(join(dir, file), text);
};

const JS = 'scripts/a.mjs';
const RS = 'server/crates/domain/src/a.rs';
git('init', '-q', '-b', 'main');
write('.gitignore', 'bin\nbugs.json');
write(JS, 'export const old = (n) => (n > 1 ? 1 : 0);\nif (old(0) === 9) throw 0;\n');
write('scripts/b.mjs', 'if (1 > 2) throw 1;\n');
write('server/scripts/build-fakeengine.sh', '');
write(RS, 'pub fn yes(n: i32) -> bool {\n    match n {\n        _ => four(n),\n    }\n}\n');
git('add', '-A');
git('commit', '-qm', 'main');
git('update-ref', 'refs/remotes/origin/main', 'HEAD');
write(JS, `export const old = (n) => (n > 1 ? 1 : 0);
// if this were code
{
  if (old(0) === 9) throw 0;
}
const sum = 1 + 1;
export const twice = (n) => n + n;
export function sign(n) {
  if (n < 0) return -sum;
  return sum;
}
export function size(n) {
  if (n < 0) return -sum;
  return n;
}
`);
write('scripts/a.test.mjs', `import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sign, size } from './a.mjs';
test('sign of a number', () => { assert.equal(sign(-1), -2); assert.equal(sign(1), 2); });
test('size of a (small) number', () => assert.equal(size(1), 1));
test('size of all', () => { assert.equal(size(1), 1); assert.equal(size(-1), -2); assert.equal(sign(-1), -2); });
test('red already', () => assert.ok(false));
if (sign(1) === 5) throw new Error();
`);
write(RS, 'pub fn yes(n: i32) -> bool {\n    match n {\n        _ => five(n),\n    }\n}\n\n#[cfg(test)]\nmod tests {\n    if true && true {}\n}\n');
write('server/crates/studio/src/tests/b.rs', 'if test {}\n');
write('docs/a.md', 'if words\n');
// A cargo that finds the test "yes" only in the crate domain, builds nothing with "broken" and is red without "five(n)".
write('bin/cargo', `#!/bin/sh
case "$*" in *"-p domain --lib -- yes"*) ;; *) exit 0 ;; esac
grep -q broken ${RS} && { echo "error: broken" >&2; exit 101; }
grep -q 'five(n)' ${RS} && echo "test tests::yes ... ok" || { echo "test tests::yes ... FAILED"; exit 101; }
`);
chmodSync(join(dir, 'bin/cargo'), 0o755);
git('add', '-A');
git('commit', '-qm', 'work');

function run(...args) {
  const { status, stdout, stderr } = spawnSync(process.execPath, [script, ...args], { cwd: join(dir, 'docs'), encoding: 'utf8', env: { ...process.env, PATH: `${join(dir, 'bin')}:${process.env.PATH}` } });
  assert.doesNotMatch(stderr, /node:internal/, 'the script did not finish');
  assert.equal(status, stderr ? 1 : 0);
  return stderr || stdout;
}
function plant(...bugs) {
  write('bugs.json', JSON.stringify(bugs));
  return run('../bugs.json'.replace('..', dir));
}

const IF = 'if (n < 0) return -sum;';
const js = { file: JS, line: IF, put: '  if (n < -5) return -sum;', test: 'size of all' };
const rs = { file: RS, line: '_ => five(n),', put: '        _ => four(n),', test: 'yes', in: 'domain --lib' };

test('test gaps: the list has each changed decision once, without tests, comments, documents and old code', () => {
  assert.deepEqual(run().trim().split('\n').map((line) => JSON.parse(line)), [{ file: JS, line: IF }, { file: RS, line: rs.line }]);
});

test('test gaps: a bug in each decision that its test catches is right, and so is a reason', () => {
  assert.equal(plant(js, rs), 'test gaps: 2 changed decisions, 2 bugs caught, 0 without a test: ok\n');
  assert.equal(plant(js, { file: RS, line: rs.line, why: 'only on a Mac' }), 'test gaps: 2 changed decisions, 1 bugs caught, 1 without a test: ok\n');
  assert.equal(git('worktree', 'list').split('\n').length, 1, 'the copy is gone');
  assert.equal(git('status', '--porcelain'), '');
});

test('test gaps: anything else is reported', () => {
  for (const [what, bugs, want] of [
    ['a decision without a bug', [js], /a\.rs: _ => five\(n\),\n  has no bug/],
    ['an empty list', [], /has no bug[\s\S]*has no bug/],
    ['a line that did not change', [js, rs, { ...js, line: 'export const old = (n) => (n > 1 ? 1 : 0);' }], /is not a changed decision/],
    ['no test named', [{ ...js, test: ' ' }, rs], /needs "put" and "test"/],
    ['an empty reason', [{ file: JS, line: IF, why: ' ' }, rs], /needs "put" and "test"/],
    ['no bug in the bug', [{ ...js, put: `  ${IF}` }, rs], /line 9 can be wrong[\s\S]*line 13 can be wrong/],
    ['only a comment', [{ ...js, put: `  ${IF} // bug` }, rs], /line 9 can be wrong/],
    ['one of two equal lines is held', [{ ...js, test: 'sign of a number' }, rs], /^scripts\/a\.mjs: [^\n]*\n  line 13 can be wrong and "sign of a number" stays green: extend that test\n$/],
    ['a test that looks at something else', [{ ...js, test: 'size of a (small) number' }, rs], /line 9 can be wrong[\s\S]*line 13 can be wrong/],
    ['a test that does not exist', [{ ...js, test: 'no such test' }, rs], /"no such test" does not run/],
    ['a test that is red already', [{ ...js, test: 'red already' }, rs], /fails without the bug/],
    ['a line that does not parse', [{ ...js, put: 'if (((' }, rs], /line 9 does not build/],
    ['Rust that does not build', [js, { ...rs, put: 'broken' }], /line 3 does not build/],
    ['a test of another crate', [js, { ...rs, in: undefined }], /"yes" does not run/],
    ['Rust that its test does not hold', [js, { ...rs, put: '        _ => five(n), // 4' }], /line 3 can be wrong/],
    ['a second bug that is not caught', [js, { ...js, put: IF }, rs], /line 9 can be wrong/],
  ]) assert.match(plant(...bugs), want, what);
  write('docs/a.md', 'more');
  assert.match(plant(js, rs), /^commit first/);
  git('checkout', '-q', '.');
});
