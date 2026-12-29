#!/usr/bin/env node
// Every changed decision needs a test that turns red when the decision is wrong.
// Usage: node scripts/test-gaps.mjs                lists the changed decisions of this branch
//        node scripts/test-gaps.mjs <bugs.json>    plants a bug in each of them, in a throw-away copy of HEAD
// A bug: {"file", "line": "<the line as it is>", "put": "<the line with the bug>", "test": "<name>", "in": "<where the test is>"}
// `in` is a cargo choice such as "domain --lib" (without it "studio --lib"), or a test file (without it the one beside the file).
// Where no test is possible: {"file", "line", "why": "<reason>"}. The reviewer judges it.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { inCopy } from './copy.mjs';

// shortcut: words and signs, not a parser; anything executable that does not match is counted as not judged.
const DECISION = /\b(?:if|else|match|switch|case|for|while|loop|catch)\b|&&|\|\||\?\?|(?:^|\s)\? |(?:^|[\s(&|=,[])![\w(]|\.is_\w+\(|\.take\([^)]|\.(?:filter|filter_map|find|find_map|findIndex|findLast|indexOf|position|any|all|some|every|map_or|map_or_else|unwrap_or|unwrap_or_else|unwrap_or_default|ok_or|ok_or_else|or_insert|or_insert_with|or_insert_with_key|or_default|then|then_some|and_then|or|or_else|min|max|min_by|min_by_key|max_by|max_by_key|clamp|cmp|sort_by|sort_by_key|partition|strip_prefix|strip_suffix|skip|nth|take_while|skip_while|take_if|retain|truncate|drain|entry|try_fold|saturating_add|saturating_sub|saturating_mul|checked_add|checked_sub|checked_mul|split_once|rsplit_once|slice|splice|test|match|matchAll|replace|includes|contains|starts_with|startsWith|ends_with|endsWith)\(|\bmatches!|[!=]==?|[<>]=|\s[<>]\s/;
// In SQL.
const QUERY = /\b(?:WHERE|AND|OR|NOT|JOIN|CASE|WHEN|HAVING|LIMIT|ORDER BY|GROUP BY|DISTINCT|EXISTS|COALESCE|ON CONFLICT)\b/;
// In Rust `=>` is a choice of a match, and a leading `|` continues a match OR-pattern.
const CHOICE = /=>|^\|\s/;
// Multi-line continuation of a decision condition or branch operator (`=>` is Rust-only).
const CONTINUES = /(?:&&|\|\||\?|\b(?:if|else|match|while))$/;
const PLACES = ['server/crates', 'web/src/lib', 'scripts'];
const CODE_EXT = /\.(?:rs|ts|tsx|js|jsx|mjs|cjs|sh|sql)$/;
// Only what is certainly no code of the app is left out: test files, whole blocks of tests, and non-executable lines.
const TEST = /(?:^|\/)tests?(?:\/|\.rs$)|\.test\.|_tests?\.rs$/;
const TESTS = /^( *)#\[cfg\(test\)\]\n(?: *#\[.*\]\n)*\1(?:pub(?:\(.*\))? )?mod \w+ \{\n[\s\S]*?^\1\}$/gm;
const COMMENT = /^(?:\/\/|\/\*(?:(?!\*\/).)*\*\/$)/;
const NON_EXEC = /^(?:[{}()[\],;]+|#\[.*\]|(?:import|export\s+\{|use|mod)\b.*)$/;

const isRust = (file) => file.endsWith('.rs');
const inPlaces = (file) => PLACES.some((place) => file === place || file.startsWith(`${place}/`));
const git = (...args) => execFileSync('git', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const root = git('rev-parse', '--show-toplevel').trim();
process.chdir(root);

function scan() {
  const found = new Map();
  const unjudgedFiles = [];
  let unjudgedLines = 0;
  const changed = (...args) => git('diff', '--no-renames', '--no-ext-diff', '--no-color', '--diff-filter=d', ...args);
  for (const file of changed('--name-only', '-z', 'origin/main...HEAD').split('\0')) {
    if (!file || TEST.test(file) || !CODE_EXT.test(file)) continue;
    if (!inPlaces(file) || !/\.(?:rs|ts|mjs)$/.test(file)) {
      unjudgedFiles.push(file);
      continue;
    }
    const text = git('show', `HEAD:${file}`);
    const lines = (isRust(file) ? text.replace(TESTS, (block) => block.replace(/.+/g, '')) : text).split('\n');
    for (const [, from, count = 1] of changed('-U0', 'origin/main...HEAD', '--', file).matchAll(/^@@ -\S+ \+(\d+)(?:,(\d+))? @@/gm))
      for (let at = Number(from); at < Number(from) + Number(count); at++) {
        const line = lines[at - 1].trim();
        if (!line || COMMENT.test(line)) continue;
        const prev = at > 1 ? lines[at - 2].trim() : '';
        const continued = prev && !COMMENT.test(prev) && (CONTINUES.test(prev) || (isRust(file) && prev.endsWith('=>')));
        const isDecision = DECISION.test(line) || continued || (isRust(file) && (CHOICE.test(line) || QUERY.test(line)));
        if (!isDecision) {
          if (!NON_EXEC.test(line)) unjudgedLines++;
          continue;
        }
        const key = `${file}\n${line}`;
        found.set(key, { file, line, at: [...(found.get(key)?.at ?? []), at] });
      }
  }
  return { found, unjudgedLines, unjudgedFiles };
}

const [list] = process.argv.slice(2);
const { found: needed, unjudgedLines, unjudgedFiles } = scan();
if (!list) {
  for (const { file, line } of needed.values()) console.log(JSON.stringify({ file, line }));
  process.exit();
}

const bugs = JSON.parse(readFileSync(list, 'utf8'));
const problems = [];
const say = (bug, text) => problems.push(`${bug.file}: ${bug.line}\n  ${text}`);
if (git('status', '--porcelain').trim()) problems.push('commit first: the bugs are planted in a copy of the last commit');
const given = new Map();
for (const bug of bugs) {
  const key = `${bug.file}\n${bug.line?.trim()}`;
  if (!needed.has(key)) say(bug, 'is not a changed decision of this branch: take the line from the list without an argument');
  else if (!(bug.why?.trim() || (typeof bug.put === 'string' && bug.test?.trim()))) say(bug, 'needs "put" and "test", or "why" no test is possible');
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
      return !all.length ? 'none' : all.every(Boolean) ? 'green' : 'red';
    };
    if (planted.some(({ file }) => isRust(file))) {
      const built = await run('sh', 'server/scripts/build-fakeengine.sh');
      if (built.status !== 0) {
        problems.push(`server/scripts/build-fakeengine.sh failed (exit ${built.status}):\n${`${built.stdout}${built.stderr}`.trim()}`);
        return;
      }
    }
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
      for (const at of needed.get(`${bug.file}\n${bug.line.trim()}`).at) {
        writeFileSync(path, lines.with(at - 1, bug.put).join('\n'));
        const builds = isRust(bug.file) || (await run(process.execPath, '--check', bug.file)).status === 0;
        const now = builds ? await result(bug) : 'none';
        writeFileSync(path, good);
        if (now === 'none') say(bug, `line ${at} does not build with the bug, or its test does not end: write another bug`);
        if (now === 'green') say(bug, `line ${at} can be wrong and "${bug.test}" stays green: extend that test`);
      }
    }
  });

if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else {
  const without = given.size - new Set(planted.map(({ file, line }) => file + line.trim())).size;
  const filesNote = unjudgedFiles.length ? ` (${unjudgedFiles.join(', ')})` : '';
  console.log(`test gaps: ${needed.size} changed decisions, ${planted.length} bugs caught, ${without} without a test; not judged: ${unjudgedLines} lines, ${unjudgedFiles.length} files${filesNote}: ok`);
}
