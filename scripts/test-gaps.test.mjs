import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';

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
write('.gitignore', 'bin\nbugs.json\nnode_modules');
write(JS, 'export const old = (n) => (n > 1 ? 1 : 0);\nif (old(0) === 9) throw 0;\n');
write('scripts/b.mjs', 'if (1 > 2) throw 1;\n');
write('server/scripts/build-fakeengine.sh', `echo built >> '${dir}/bin/built'\n`);
write(RS, 'pub fn yes(n: i32) -> bool {\n    match n {\n        _ => four(n),\n    }\n}\n');
write('docs/old.md', 'old');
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
test('skipped', { skip: true }, () => {});
test('to do', { todo: true }, () => assert.equal(size(-1), -2));
`);
// A test that only starts the file, so that it is also red when the file does not parse.
write('scripts/start.test.mjs', `import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
test('it starts', () => assert.equal(spawnSync(process.execPath, ['scripts/a.mjs']).status, 0));
`);
write(RS, 'pub fn yes(n: i32) -> bool {\n    match n {\n        _ => five(n),\n    }\n}\n\n#[cfg(test)]\nmod tests {\n    if true && true {}\n}\n');
// The app side: its test uses a package of web/node_modules, which git does not know.
write('web/node_modules/pkg/index.js', 'exports.one = 1;');
write('server/crates/studio/src/tests/b.rs', 'if test {}\n');
write('docs/a.md', 'if words\n');
for (const file of ['scripts/a.md', 'docs/a.mjs', 'web/src/components/a.ts', 'web/journeys/a.ts', 'src-tauri/src/a.rs']) write(file, 'if a {\n');
// A cargo that finds the test "yes" only in the crate domain, builds nothing with "broken" and is red without "five(n)".
write('bin/cargo', `#!/bin/sh
case "$*" in *"-p domain --lib -- yes"*) ;; *) exit 0 ;; esac
[ -e '${dir}/bin/built' ] || exit 0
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

const lines = (...args) => run(...args).trim().split('\n').map((line) => JSON.parse(line));
const decisions = (...args) => lines(...args).filter((line) => !line.notJudged);
// Runs `check` on a branch of its own from main, with these files.
function onBranch(name, files, check) {
  git('checkout', '-q', '-b', name, 'origin/main');
  for (const [file, text] of Object.entries(files)) write(file, text);
  git('add', '-A');
  git('commit', '-qm', name);
  try {
    return check();
  } finally {
    git('checkout', '-q', 'main');
  }
}

const IF = 'if (n < 0) return -sum;';
const MOVED = 'if (old(0) === 9) throw 0;';
const moved = { file: JS, line: MOVED, why: 'moved' };
const js = { file: JS, line: IF, put: '  if (n < -5) return -sum;', test: 'size of all' };
const rs = { file: RS, line: '_ => five(n),', put: '        _ => four(n),', test: 'yes', in: 'domain --lib' };

test('test gaps: the list has each changed decision once, without tests, comments, other places and old code', () => {
  assert.deepEqual(decisions(), [{ file: JS, line: MOVED }, { file: JS, line: IF }, { file: RS, line: rs.line }]);
});

test('test gaps: each kind of decision is listed, and nothing else', () => {
  const yes = ['if a {', '} else {', 'match a {', 'switch (a) {', 'case 1:', 'for a in b {', 'while a {', 'loop {', '} catch {', 'a && b', 'a || b', 'a ?? b', 'a ? b : c', 'a == b', 'a !== b', 'a <= b', 'a < b', 'a > b', 'matches!(a, B)', '!a', 'let a = !b;', 'a(!b)', '[!a]', 'a &!(b)',
    ...['filter', 'filter_map', 'find', 'find_map', 'any', 'all', 'some', 'every', 'findIndex', 'findLast', 'indexOf', 'position', 'is_some_and', 'is_empty', 'map_or', 'map_or_else', 'unwrap_or', 'unwrap_or_else', 'unwrap_or_default', 'then', 'then_some', 'and_then', 'or', 'or_else', 'min', 'max', 'clamp', 'cmp', 'sort_by', 'sort_by_key', 'partition', 'strip_prefix', 'strip_suffix', 'skip', 'nth', 'take',
      'take_while', 'skip_while', 'take_if', 'retain', 'ok_or', 'ok_or_else', 'or_insert', 'or_insert_with', 'or_insert_with_key', 'or_default', 'min_by', 'min_by_key', 'max_by', 'max_by_key', 'truncate', 'drain', 'entry', 'try_fold',
      'saturating_add', 'saturating_sub', 'saturating_mul', 'checked_add', 'checked_sub', 'checked_mul', 'split_once', 'rsplit_once', 'slice', 'splice', 'test', 'match', 'matchAll', 'replace', 'includes', 'contains', 'starts_with', 'startsWith', 'ends_with', 'endsWith'].map((name) => `a.${name}(b)`)];
  const sql = ['WHERE', 'AND', 'OR', 'NOT', 'JOIN', 'CASE', 'WHEN', 'HAVING', 'LIMIT', 'ORDER BY', 'GROUP BY', 'DISTINCT', 'EXISTS', 'COALESCE', 'ON CONFLICT'].map((word) => `"${word} a = 1"`);
  const no = ['a + b', 'a.take()', 'format!("a")', 'a!', 'ANDY', 'a.b(c)', 'let a: Vec<u8> = b;', 'elsewhere()', 'a?.b', 'a(b)?;', '// if a', '/// if a', '/* if a */'];
  git('checkout', '-q', '-b', 'words');
  for (const file of ['server/crates/domain/src/w.rs', 'web/src/lib/w.ts', 'scripts/w.mjs']) write(file, [...yes, ...no, ...sql, 'A => b'].join('\n'));
  write('web/src/lib/w.tsx', 'if a {');
  git('add', '-A');
  git('commit', '-qm', 'words');
  const got = decisions();
  git('checkout', '-q', 'main');
  for (const [file, want] of [['server/crates/domain/src/w.rs', [...yes, ...sql, 'A => b']], ['web/src/lib/w.ts', yes], ['scripts/w.mjs', yes], ['web/src/lib/w.tsx', []]])
    assert.deepEqual(got.filter((decision) => decision.file === file).map(({ line }) => line), want, file);
});

test('test gaps: a long list is whole, also for a slow reader', async () => {
  const file = 'web/src/lib/long.mjs';
  const want = Array.from({ length: 5000 }, (_, n) => `if (a === ${n}) work();`);
  git('checkout', '-q', '-b', 'long', 'origin/main');
  try {
    write(file, want.join('\n'));
    git('add', '-A');
    git('commit', '-qm', 'long');
    const child = spawn(process.execPath, [script], { cwd: dir, stdio: ['ignore', 'pipe', 'inherit'] });
    // Node reads and drops what nobody reads when the child ends, unless the stream is paused.
    child.stdout.pause();
    const closed = new Promise((done) => child.on('close', done));
    await sleep(500);
    let got = '';
    for await (const part of child.stdout.setEncoding('utf8')) got += part;
    assert.deepEqual(got.trim().split('\n'), want.map((line) => JSON.stringify({ file, line })));
    assert.equal(await closed, 0);
  } finally {
    git('checkout', '-q', 'main');
  }
});

test('test gaps: of a Rust file only a whole block of tests is left out', () => {
  const file = 'server/crates/domain/src/parts.rs';
  git('checkout', '-q', '-b', 'parts');
  write(file, `#[cfg(test)]
mod helpers;
#[cfg(test)]
use a::if_in_use;
if first {
#[cfg(test)]
#[allow(dead_code)]
pub(crate) mod early_tests {
    if in_early_tests {
    }
}
if second {
mod inner {
    #[cfg(test)]
    mod tests {
        if in_inner_tests {
        }
    }
    if third {
}
#[cfg(test)]
fn only_for_tests() {
    if in_a_function {
}
*held = if fourth {
++ if fifth {
/* a */ if sixth /* b */
#[cfg(test)]
mod tests {
    if in_tests {
}
if last {
`);
  git('add', '-A');
  git('commit', '-qm', 'parts');
  const got = decisions().filter((decision) => decision.file === file);
  git('checkout', '-q', 'main');
  assert.deepEqual(got.map(({ line }) => line), ['if first {', 'if second {', 'if third {', 'if in_a_function {', '*held = if fourth {', '++ if fifth {', '/* a */ if sixth /* b */', 'if last {']);
});

test('test gaps: a block of tests ends at its own closing bracket, with at most a comment behind it', () => {
  const block = (end, pad = '') => `#[cfg(test)]\nmod tests {\n\n    if in_tests {\n    }\n${end}\n`.replace(/^(?=.)/gm, pad);
  const files = {};
  const want = {};
  const add = (name, text, ...listed) => {
    files[`server/crates/domain/src/${name}.rs`] = text;
    want[`server/crates/domain/src/${name}.rs`] = listed;
  };
  add('plain', `${block('} // tests')}if after {\n}\n`, 'if after {');
  add('closed', `${block('} /* tests */ ')}if after {\n}\n`, 'if after {');
  add('code', `${block('} fn real() { if behind {')}}\nif after {\n}\n`, 'if in_tests {', '} fn real() { if behind {', 'if after {');
  add('opened', `${block('} /* a */ if behind /* b */')}if after {\n}\n`, 'if in_tests {', '} /* a */ if behind /* b */', 'if after {');
  add('nested', `mod a {\n${block('} // tests', '    ')}    if after {\n    }\n}\n`, 'if after {');
  add('two', `${block('} // one')}if between {\n}\n${block('}')}if after {\n}\n`, 'if between {', 'if after {');
  add('unclosed', 'mod a {\n    #[cfg(test)]\n    mod tests {\n        if in_tests {}\n}\nfn b() {\n    if after {}\n    }\n', 'if in_tests {}', 'if after {}');
  add('margin', `${block('}').replace('    }\n', '    }\n    let s = r#"\n}\nif in_string {}\n"#;\n')}`);
  add('quoted', 'const S: &str = r#"\n#[cfg(test)]\nmod x {\n"#;\nfn real() {\n    if after {}\n}\n', 'if after {}');
  add('quoted_deeper', 'const S: &str = r#"\n    #[cfg(test)]\n    mod x {\n        "#; fn f() { if after {}\n    }\n', '"#; fn f() { if after {}');
  add('commented', '/*\n    #[cfg(test)]\n    mod x {\n        */ fn f() { if after {}\n    }\n', '*/ fn f() { if after {}');
  // What is in a block of tests before its last decision: none of it opens or ends anything.
  for (const [name, body] of Object.entries({
    quote_in_comment: '    // a " quote\n',
    quote_in_block_comment: '    /* a " quote\n}\n    */\n',
    nested_comment: '    /* /* */ "\n}\n    */\n',
    quote_char: "    let q = ('\"', b'\\'', ['\\x41','\"']);\n",
    lifetimes: "    fn f<'a, 'b>(x: &'a str, y: &'b str) {}\n",
    slashes: '    let u = "http://x";\n',
    slashes_over_lines: '    let u = "//\n}\n";\n',
    string: '    let s = "\n}\n";\n',
    escaped: '    let s = "a \\"\n}\n\\\\";\n',
    raw: '    let s = r"\\";\n    let t = "\n}\n";\n',
    hashes: '    let s = br##"\n"#\n}\n"##;\n',
  })) add(name, `#[cfg(test)]\nmod tests {\n${body}    if in_tests {}\n}\nfn real() {\n    if after == '"' {} // "\n}\n`, `if after == '"' {} // "`);
  add('astral', `#[cfg(test)]\nmod tests {\n    let a = ['😀','"'];\n    if in_tests {}\n}\nfn real() {\n    if after == '"' {} // "\n}\n`, `if after == '"' {} // "`);
  // Deeper than the mask can follow: the rest of the file is then taken for a comment, and nothing in it is left out.
  add('deep_comment', '#[cfg(test)]\nmod tests {\n    /* /* /* */ */ "\n}\n    */\n    if in_tests {}\n}\nfn real() {\n    if after == \'"\' {}\n}\n', 'if in_tests {}', 'if after == \'"\' {}');
  add('titled', '#[cfg(test)] // why\n/// What it is.\n\n#[allow(dead_code)] // why\nmod tests { // here\n    if in_tests {}\n} /* over\n*/\n');
  onBranch('ends', files, () => {
    const got = decisions();
    for (const [file, listed] of Object.entries(want)) assert.deepEqual(got.filter((decision) => decision.file === file).map(({ line }) => line), listed, file);
  });
});

test('test gaps: a removed block of tests is not counted, a removed line beside it is', () => {
  const file = 'server/crates/domain/src/gone.rs';
  onBranch('before-removal', { [file]: 'pub struct Real;\n#[cfg(test)]\nmod tests {\n    fn a() {}\n}\n' }, () => git('update-ref', 'refs/remotes/origin/before-removal', 'HEAD'));
  git('checkout', '-q', '-b', 'removal', 'before-removal');
  write(file, '// nothing left\n');
  git('commit', '-qam', 'removal');
  const got = run('--count', '--base', 'before-removal');
  git('checkout', '-q', 'main');
  assert.equal(got, '0 changed decisions; not judged: 1 lines in 1 files\n');
});

test('test gaps: the same line in two roles counts where the bug was not planted', () => {
  const file = 'web/src/lib/roles.mjs';
  const text = 'export const f = (ready) => ready &&\n  work();\nexport function g() {\n  work();\n}\n';
  const held = "import assert from 'node:assert/strict';\nimport { test } from 'node:test';\nimport { f } from './roles.mjs';\ntest('ready', () => { globalThis.work = () => 1; assert.equal(f(true), 1); assert.equal(f(false), false); });\n";
  onBranch('roles', { [file]: text, 'web/src/lib/roles.test.mjs': held }, () => {
    const got = plant({ file, line: 'export const f = (ready) => ready &&', put: 'export const f = (ready) => !ready &&', test: 'ready' }, { file, line: 'work();', put: '  0;', test: 'ready' });
    assert.equal(got, 'test gaps: 2 changed decisions, 2 bugs caught, 0 without a test; not judged: 2 lines in 1 files (web/src/lib/roles.mjs): ok\n');
  });
});

test('test gaps: a line that moved is listed, also when the same line is taken out elsewhere in the file', () => {
  git('checkout', '-q', '-b', 'moved', 'origin/main');
  write(JS, 'if (old(0) === 9) throw 0;\nexport const old = (n) => (n > 1 ? 1 : 0);\n');
  git('add', '-A');
  git('commit', '-qm', 'moved');
  const got = decisions();
  git('checkout', '-q', 'main');
  assert.equal(got.length, 1);
  assert.match(got[0].line, /old/);
});

test('test gaps: a test of the app finds the packages of web', () => {
  git('checkout', '-q', '-b', 'app', 'origin/main');
  const file = 'web/src/lib/c.mjs';
  write(file, 'export const c = (n) => (n > 1 ? 1 : 0);\n');
  write('web/src/lib/c.test.mjs', "import { test } from 'node:test';\nimport { one } from 'pkg';\nimport { c } from './c.mjs';\ntest('c', () => { if (c(2) !== one) throw 1; });\n");
  git('add', '-A');
  git('commit', '-qm', 'app');
  const got = plant({ file, line: 'export const c = (n) => (n > 1 ? 1 : 0);', put: 'export const c = (n) => (n > 2 ? 1 : 0);', test: 'c' });
  git('checkout', '-q', 'main');
  assert.equal(got, 'test gaps: 1 changed decisions, 1 bugs caught, 0 without a test; not judged: 0 lines in 0 files: ok\n');
});

test('test gaps: a bug in each decision that its test catches is right, and so is a reason', () => {
  assert.equal(plant(moved, js, rs), 'test gaps: 3 changed decisions, 2 bugs caught, 1 without a test; not judged: 12 lines in 6 files (docs/a.mjs, scripts/a.mjs, server/crates/domain/src/a.rs, src-tauri/src/a.rs, web/journeys/a.ts, web/src/components/a.ts): ok\n');
  assert.equal(plant(moved, js, { file: RS, line: rs.line, why: 'only on a Mac' }), 'test gaps: 3 changed decisions, 1 bugs caught, 2 without a test; not judged: 12 lines in 6 files (docs/a.mjs, scripts/a.mjs, server/crates/domain/src/a.rs, src-tauri/src/a.rs, web/journeys/a.ts, web/src/components/a.ts): ok\n');
  assert.match(plant(moved, { ...js, test: 'size of' }, rs), /2 bugs caught/, 'one of two tests with that name turns red');
  assert.equal(git('worktree', 'list').split('\n').length, 1, 'the copy is gone');
  assert.equal(git('status', '--porcelain'), '');
});

test('test gaps: anything else is reported', () => {
  for (const [what, bugs, want] of [
    ['a decision without a bug', [js], /a\.rs: _ => five\(n\),\n  has no bug/],
    ['an empty list', [], /has no bug[\s\S]*has no bug/],
    ['a line that did not change', [js, rs, { ...js, line: 'export const old = (n) => (n > 1 ? 1 : 0);' }], /is not a changed line/],
    ['no test named', [{ ...js, test: ' ' }, rs], /needs "put" and "test"/],
    ['an empty reason', [{ file: JS, line: IF, why: ' ' }, rs], /needs "put" and "test"/],
    ['no bug in the bug', [{ ...js, put: `  ${IF}` }, rs], /line 9 can be wrong[\s\S]*line 13 can be wrong/],
    ['only a comment', [{ ...js, put: `  ${IF} // bug` }, rs], /line 9 can be wrong/],
    ['one of two equal lines is held', [{ ...js, test: 'sign of a number' }, rs], /^scripts\/a\.mjs: [^\n]*\n  line 13 can be wrong and "sign of a number" stays green: extend that test\n$/],
    ['a test that looks at something else', [{ ...js, test: 'size of a (small) number' }, rs], /line 9 can be wrong[\s\S]*line 13 can be wrong/],
    ['a test that is skipped', [{ ...js, test: 'skipped' }, rs], /"skipped" does not run/],
    ['a test that does not exist', [{ ...js, test: 'no such test' }, rs], /"no such test" does not run/],
    ['a test marked todo', [{ ...js, test: 'to do' }, rs], /line 13 can be wrong and "to do" stays green/],
    ['a test that is red already', [{ ...js, test: 'red already' }, rs], /fails without the bug/],
    ['a line that does not parse', [{ ...js, put: 'if (((' }, rs], /line 9 does not build with the bug, or its test does not end/],
    ['a line that does not parse, and a test that only sees an error', [{ ...js, put: 'if (((', test: 'it starts', in: 'scripts/start.test.mjs' }, rs], /line 9 does not build with the bug, or its test does not end/],
    ['Rust that does not build', [js, { ...rs, put: 'broken' }], /line 3 does not build/],
    ['a test of another crate', [js, { ...rs, in: undefined }], /"yes" does not run/],
    ['Rust that its test does not hold', [js, { ...rs, put: '        _ => five(n), // 4' }], /line 3 can be wrong/],
    ['a second bug that is not caught', [js, { ...js, put: IF }, rs], /line 9 can be wrong/],
    ['a first bug that is not caught', [{ ...js, put: IF }, js, rs], /line 9 can be wrong/],
    ['a second test that is red already', [js, { ...js, test: 'red already' }, rs], /"red already" fails without the bug/],
    ['nothing is planted while a bug is missing', [{ ...js, put: IF }], /^server[^\n]*\n  has no bug[^\n]*\n$/],
  ]) assert.match(plant(moved, ...bugs), want, what);
  write('docs/a.md', 'more');
  assert.match(plant(moved, js, rs), /^commit first/);
  git('checkout', '-q', '.');
});

test('test gaps: a condition over several lines is listed line by line, and brackets never', () => {
  const rust = `let flag = a
    || b;
let both = a &&
    // why

    c;
let one = if
    d;
let two = e ||
    f;
match g {
    Some(1)
    | Some(2) =>
        h(),
    _ => i(),
}
helper(|| {
    go()?
})
let v = open()?
    .read();
`;
  const js = `const x = ready &&
  a();
const y = ready
  ? b()
  : c();
const z = ready ?
  d() :
  e();
if (
  f
) g();
export const run = () =>
  h();
const w = i ??
  j;
`;
  onBranch('several', { 'server/crates/domain/src/s.rs': rust, 'scripts/s.mjs': js }, () => {
    const got = lines();
    const of = (file, judged) => got.filter((line) => line.file.endsWith(file) && !line.notJudged === judged).map(({ line }) => line);
    assert.deepEqual(of('s.rs', true), ['|| b;', 'let both = a &&', 'c;', 'let one = if', 'd;', 'let two = e ||', 'f;', 'match g {', '| Some(2) =>', 'h(),', '_ => i(),', 'helper(|| {']);
    assert.deepEqual(of('s.rs', false), ['let flag = a', 'Some(1)', 'go()?', 'let v = open()?', '.read();']);
    assert.deepEqual(of('s.mjs', true), ['const x = ready &&', 'a();', '? b()', 'const z = ready ?', 'd() :', 'if (', 'const w = i ??', 'j;']);
    assert.deepEqual(of('s.mjs', false), ['const y = ready', ': c();', 'e();', 'f', ') g();', 'export const run = () =>', 'h();']);
  });
});

test('test gaps: what it does not know is counted and shown, wherever it is', () => {
  const rust = '#[cfg(unix)]\npub fn only_unix() {}\n#[serde(default)]\npub struct A;\nuse a::b;\n{\n}\n// words\na.eq_ignore_ascii_case(b)\n';
  const files = { 'server/crates/domain/src/u.rs': rust, 'scripts/u.mjs': "import('./x.mjs').finally(done);\nuse(first, second);\nxs.sort(byName);\nxs.sort(byName);\n", 'server/crates/domain/src/a.rs': 'pub fn yes(n: i32) -> bool {\n}\n' };
  const others = ['web/src/index.css', 'server/Cargo.toml', '.github/workflows/ci.yml', 'scripts/run.sh', 'scripts/run', 'scripts/a.py', 'server/crates/infrastructure/migrations/1.sql', 'web/index.html', 'web/src/lib/a.tsx', 'web/package.json'];
  for (const file of others) files[file] = 'a\n\nb\n';
  files['docs/a.md'] = files['server/crates/studio/src/tests/b.rs'] = files['web/src/a.test.ts'] = 'a\n';
  files['web/icon.png'] = '\0\u0001';
  onBranch('unknown', files, () => {
    rmSync(join(dir, 'scripts/b.mjs'));
    git('commit', '-qam', 'removed');
    const got = lines().filter((line) => line.notJudged !== undefined);
    const known = (file, ...all) => all.map((line) => ({ file, line, notJudged: line.includes('byName') ? 2 : 1 }));
    assert.deepEqual(got.filter(({ line }) => line), [
      ...known('scripts/u.mjs', "import('./x.mjs').finally(done);", 'use(first, second);', 'xs.sort(byName);'),
      ...known('server/crates/domain/src/u.rs', '#[cfg(unix)]', 'pub fn only_unix() {}', '#[serde(default)]', 'pub struct A;', 'use a::b;', 'a.eq_ignore_ascii_case(b)'),
    ]);
    assert.deepEqual(Object.fromEntries(got.filter(({ line }) => !line).map(({ file, notJudged }) => [file, notJudged])),
      { ...Object.fromEntries(others.map((file) => [file, 2])), 'scripts/b.mjs': 1, [RS]: 2, 'web/icon.png': 0 });
    assert.equal(run('--count'), '0 changed decisions; not judged: 33 lines in 15 files\n');
    assert.match(plant({ file: 'scripts/u.mjs', line: 'xs.sort(byName);', why: 'no' }), /needs "put" and "test"/);
  });
});

test('test gaps: a line that is not judged can have a bug too, and then it does not count', () => {
  const sum = { file: JS, line: 'const sum = 1 + 1;', put: 'const sum = 1 + 2;', test: 'size of all' };
  assert.equal(plant(moved, js, rs, sum), 'test gaps: 3 changed decisions, 3 bugs caught, 1 without a test; not judged: 11 lines in 6 files (docs/a.mjs, scripts/a.mjs, server/crates/domain/src/a.rs, src-tauri/src/a.rs, web/journeys/a.ts, web/src/components/a.ts): ok\n');
  assert.match(plant(moved, js, rs, { ...sum, test: 'size of a (small) number' }), /line 6 can be wrong/);
});

test('test gaps: a branch on top of another one has only its own lines', () => {
  git('checkout', '-q', '-b', 'on-top', 'main');
  write('scripts/top.mjs', 'if (top) go();\n');
  git('add', '-A');
  git('commit', '-qm', 'top');
  git('update-ref', 'refs/remotes/origin/below', 'main');
  try {
    assert.deepEqual(lines('--base', 'below'), [{ file: 'scripts/top.mjs', line: 'if (top) go();' }]);
    assert.ok(lines().length > 3);
  } finally {
    git('checkout', '-q', 'main');
  }
});

test('test gaps: failing build-fakeengine.sh stops and reports the build error', () => {
  git('checkout', '-q', '-b', 'broken-fakeengine');
  try {
    write('server/scripts/build-fakeengine.sh', 'echo fakeengine broken >&2; exit 2\n');
    git('add', '-A');
    git('commit', '-qm', 'broken fakeengine');
    const got = plant(moved, js, rs);
    assert.match(got, /build-fakeengine\.sh failed \(exit 2\)/);
    assert.match(got, /fakeengine broken/);
  } finally {
    git('checkout', '-q', 'main');
  }
});
