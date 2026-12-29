#!/usr/bin/env node
// Every changed decision needs a test that turns red when the decision is wrong.
// Usage: node scripts/test-gaps.mjs                lists the changed decisions of this branch, and with `notJudged` the lines that it does not know
//        node scripts/test-gaps.mjs --count        says only how many
//        node scripts/test-gaps.mjs <bugs.json>    plants a bug in each decision, in a throw-away copy of HEAD
//        --base <branch>                           for a branch on top of another one than main
// A bug: {"file", "line": "<the line as it is>", "put": "<the line with the bug>", "test": "<name>", "in": "<where the test is>"}
// `in` is a cargo choice such as "domain --lib" (without it "studio --lib"), or a test file (without it the one beside the file).
// Where no test is possible: {"file", "line", "why": "<reason>"}. The reviewer judges it.
// A line with `notJudged` needs no bug, but can have one. A person reads the others.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { inCopy } from './copy.mjs';

// shortcut: words and signs, not a parser; a line without them is shown as not judged.
const DECISION = /\b(?:if|else|match|switch|case|for|while|loop|catch)\b|&&|\|\||\?\?|\s\? |(?:^|[\s(&|=,[])![\w(]|\.is_\w+\(|\.take\([^)]|\.(?:filter|filter_map|find|find_map|findIndex|findLast|indexOf|position|any|all|some|every|map_or|map_or_else|unwrap_or|unwrap_or_else|unwrap_or_default|then|then_some|and_then|or|or_else|min|max|clamp|cmp|sort_by|sort_by_key|partition|strip_prefix|strip_suffix|skip|nth|take_while|skip_while|retain|test|match|matchAll|replace|includes|contains|starts_with|startsWith|ends_with|endsWith)\(|\bmatches!|[!=]==?|[<>]=|\s[<>]\s/;
// In SQL.
const QUERY = /\b(?:WHERE|AND|OR|NOT|JOIN|CASE|WHEN|HAVING|LIMIT|ORDER BY|GROUP BY|DISTINCT|EXISTS|COALESCE|ON CONFLICT)\b/;
// In Rust `=>` is a choice of a match; elsewhere it only starts a function.
const CHOICE = /=>/;
const PLACES = ['server/crates', 'web/src/lib', 'scripts'];
// Only what is certainly no code of the app is left out: test files, whole blocks of tests, and lines that are only a comment.
const TEST = /(?:^|\/)tests?(?:\/|\.rs$)|\.test\.|_tests?\.rs$/;
const TESTS = /^( *)#\[cfg\(test\)\]\n(?: *#\[.*\]\n)*\1(?:pub(?:\(.*\))? )?mod \w+ \{\n[\s\S]*?^\1\}$/gm;
const COMMENT = /^(?:\/\/|\/\*(?:(?!\*\/).)*\*\/$)/;

const isRust = (file) => file.endsWith('.rs');
const git = (...args) => execFileSync('git', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const root = git('rev-parse', '--show-toplevel').trim();
process.chdir(root);

const { values, positionals: [list] } = parseArgs({ allowPositionals: true, options: { base: { type: 'string', default: 'main' }, count: { type: 'boolean' } } });
const base = git('merge-base', `origin/${values.base}`, 'HEAD').trim();
const judged = (file) => /\.(?:rs|ts|mjs)$/.test(file) && PLACES.some((place) => file.startsWith(`${place}/`));

const needed = new Map();
const unknown = new Map();
// Removed lines and other places: only their number, for each file.
const elsewhere = new Map();
function changes() {
  const changed = (...args) => git('diff', '--no-renames', '--no-ext-diff', '--no-color', ...args);
  for (const file of changed('--name-only', '-z', base, 'HEAD').split('\0')) {
    if (!file || file.endsWith('.md') || TEST.test(file)) continue;
    const hunks = [...changed('-U0', base, 'HEAD', '--', file).matchAll(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm)];
    const linesOf = (commit, first) => {
      if (!hunks.some((hunk) => hunk[first + 1] !== '0')) return [];
      const text = git('show', `${commit}:${file}`);
      const lines = (isRust(file) ? text.replace(TESTS, (block) => block.replace(/.+/g, '')) : text).split('\n');
      return hunks.flatMap((hunk) => Array.from({ length: Number(hunk[first + 1] ?? 1) }, (_, i) => [lines[Number(hunk[first]) + i - 1].trim(), Number(hunk[first]) + i])).filter(([line]) => !COMMENT.test(line));
    };
    let more = linesOf(base, 1).filter(([line]) => /\w/.test(line)).length;
    for (const [line, at] of linesOf('HEAD', 3)) {
      const known = judged(file) && (DECISION.test(line) || (isRust(file) && (CHOICE.test(line) || QUERY.test(line))));
      if (!known && !/\w/.test(line)) continue;
      if (!judged(file)) more++;
      else {
        const [found, key] = [known ? needed : unknown, `${file}\n${line}`];
        found.set(key, { file, line, at: [...(found.get(key)?.at ?? []), at] });
      }
    }
    if (more) elsewhere.set(file, more);
  }
}
changes();
const notJudged = () => [...[...unknown.values()].map(({ at }) => at.length), ...elsewhere.values()].reduce((sum, n) => sum + n, 0);

if (values.count) console.log(`${needed.size} changed decisions, ${notJudged()} lines not judged`);
else if (!list) {
  for (const { file, line } of needed.values()) console.log(JSON.stringify({ file, line }));
  for (const { file, line, at } of unknown.values()) console.log(JSON.stringify({ file, line, notJudged: at.length }));
  for (const [file, more] of elsewhere) console.log(JSON.stringify({ file, notJudged: more }));
}
if (values.count || !list) process.exit();

const bugs = JSON.parse(readFileSync(list, 'utf8'));
const problems = [];
const say = (bug, text) => problems.push(`${bug.file}: ${bug.line}\n  ${text}`);
if (git('status', '--porcelain').trim()) problems.push('commit first: the bugs are planted in a copy of the last commit');
const keyOf = (bug) => `${bug.file}\n${bug.line?.trim()}`;
const given = new Map();
for (const bug of bugs) {
  const key = keyOf(bug);
  if (!needed.has(key) && !unknown.has(key)) say(bug, 'is not a changed line of this branch: take the line from the list without an argument');
  else if (!((needed.has(key) && bug.why?.trim()) || (typeof bug.put === 'string' && bug.test?.trim()))) say(bug, 'needs "put" and "test", or "why" no test is possible');
  else given.set(key, [...(given.get(key) ?? []), bug]);
}
for (const [key, decision] of needed) if (!given.has(key)) say(decision, 'has no bug: write one, with the test that catches it');

const planted = [...given.values()].flat().filter((bug) => !bug.why);
if (!problems.length && planted.length)
  await inCopy(root, async (copy, run) => {
    // What the test says: none when it did not run, for example because the code does not build.
    const result = async ({ file, test, in: where }) => {
      const rust = isRust(file);
      const done = rust
        ? await run('cargo', 'test', '--locked', '--manifest-path', 'server/Cargo.toml', '-p', ...(where ?? 'studio --lib').split(' '), '--', test)
        : await run(process.execPath, '--test', '--test-reporter=tap', '--test-name-pattern', test.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), where ?? file.replace(/\.(\w+)$/, '.test.$1'));
      const lines = rust ? done.stdout.matchAll(/^test .* \.\.\. (ok|FAILED)$/gm) : done.stdout.matchAll(/^ *(ok|not ok) \d+ - (?!\S*\.test\.\w+$)(?!.*# SKIP)/gm);
      const all = [...lines].map(([, word]) => word === 'ok');
      // A test marked `todo` fails without stopping anything.
      return !all.length ? 'none' : all.every(Boolean) || done.status === 0 ? 'green' : 'red';
    };
    if (planted.some(({ file }) => isRust(file))) await run('sh', 'server/scripts/build-fakeengine.sh');
    const before = new Map();
    for (const bug of planted) {
      const name = `${isRust(bug.file)}\n${bug.in ?? (isRust(bug.file) ? '' : bug.file)}\n${bug.test}`;
      if (!before.has(name)) before.set(name, await result(bug));
      if (before.get(name) !== 'green') {
        say(bug, before.get(name) === 'none' ? `the test "${bug.test}" does not run: is its name right, and "in"?` : `the test "${bug.test}" fails without the bug`);
        continue;
      }
      const path = join(copy, bug.file);
      const good = readFileSync(path, 'utf8');
      const lines = good.split('\n');
      for (const at of (needed.get(keyOf(bug)) ?? unknown.get(keyOf(bug))).at) {
        writeFileSync(path, lines.with(at - 1, bug.put).join('\n'));
        const builds = isRust(bug.file) || (await run(process.execPath, '--check', bug.file)).status === 0;
        const now = builds ? await result(bug) : 'none';
        writeFileSync(path, good);
        if (now === 'none') say(bug, `line ${at} does not build with the bug, or its test does not end: write another bug`);
        if (now === 'green') say(bug, `line ${at} can be wrong and "${bug.test}" stays green: extend that test`);
      }
    }
  });

for (const key of given.keys()) unknown.delete(key);
if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else console.log(`test gaps: ${needed.size} changed decisions, ${planted.length} bugs caught, ${given.size - new Set(planted.map(({ file, line }) => file + line.trim())).size} without a test, ${notJudged()} lines not judged: ok`);
