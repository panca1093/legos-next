#!/usr/bin/env node
// Every changed decision needs a test that turns red when the decision is wrong.
// Usage: node scripts/test-gaps.mjs                lists the changed decisions of this branch, and with `notJudged` what it does not know
//        node scripts/test-gaps.mjs --count        says only how many
//        node scripts/test-gaps.mjs <bugs.json>    plants a bug in each decision, in a throw-away copy of HEAD
//        --base <branch>                           for a branch on top of another one than main
// A bug: {"file", "line": "<the line as it is>", "put": "<the line with the bug>", "test": "<name>", "in": "<where the test is>"}
// `in` is a cargo choice such as "domain --lib" (without it "studio --lib"), or a test file (without it the one beside the file).
// Where no test is possible: {"file", "line", "why": "<reason>"}. The reviewer judges it.
// A line that is not judged needs no bug, but can have one. The reviewer reads the others.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { inCopy } from './copy.mjs';

// shortcut: words and signs, not a parser; anything else is counted as not judged.
const DECISION = /\b(?:if|else|match|switch|case|for|while|loop|catch)\b|&&|\|\||\?\?|(?:^|\s)\?(?:\s|$)|(?:^|[\s(&|=,[])![\w(]|\.is_\w+\(|\.take\([^)]|\.(?:filter|filter_map|find|find_map|findIndex|findLast|indexOf|position|any|all|some|every|map_or|map_or_else|unwrap_or|unwrap_or_else|unwrap_or_default|ok_or|ok_or_else|or_insert|or_insert_with|or_insert_with_key|or_default|then|then_some|and_then|or|or_else|min|max|min_by|min_by_key|max_by|max_by_key|clamp|cmp|sort_by|sort_by_key|partition|strip_prefix|strip_suffix|skip|nth|take_while|skip_while|take_if|retain|truncate|drain|entry|try_fold|saturating_add|saturating_sub|saturating_mul|checked_add|checked_sub|checked_mul|split_once|rsplit_once|slice|splice|test|match|matchAll|replace|includes|contains|starts_with|startsWith|ends_with|endsWith)\(|\bmatches!|[!=]==?|[<>]=|\s[<>]\s/;
// In SQL.
const QUERY = /\b(?:WHERE|AND|OR|NOT|JOIN|CASE|WHEN|HAVING|LIMIT|ORDER BY|GROUP BY|DISTINCT|EXISTS|COALESCE|ON CONFLICT)\b/;
// In Rust `=>` is a choice of a match, and a leading `|` continues a match OR-pattern.
const CHOICE = /=>|^\|\s/;
// A condition goes on after these, so the next line is a part of it. In Rust `?` ends a call and `=>` starts what a choice does; elsewhere it is the other way round.
const GOES_ON = /(?:&&|\|\||\b(?:if|else|match|while))$/;
const RUST_GOES_ON = /=>$/;
const JS_GOES_ON = /\?$/;
const PLACES = ['server/crates', 'web/src/lib', 'scripts'];
// Only what is certainly no code of the app is left out: documents, test files, whole blocks of tests, comments and brackets.
const TEST = /(?:^|\/)tests?(?:\/|\.rs$)|\.test\.|_tests?\.rs$/;
// Comments, strings and chars, read from left to right, so that a quote or `//` inside one of them opens nothing.
// The last choice takes all after a comment that is nested deeper or not closed, so that no block there ends and none is left out.
const NOT_CODE = /\/\/.*|\/\*(?:\/\*(?:(?!\/\*)[\s\S])*?\*\/|(?!\/\*)[\s\S])*?\*\/|\/\*[\s\S]*|r(#*)"[\s\S]*?"\1|"(?:\\[\s\S]|[^\\"])*"|'(?:\\.[^']*|[^'])'/gu;
// Before the closing bracket only blank and deeper lines, so that a block which ends in another way leaves nothing out.
const TESTS = /^( *)#\[cfg\(test\)\]\n(?:(?: *#\[.*\])?\n)*\1(?:pub(?:\(.*\))? )?mod \w+ \{\n(?:(?:\1 .*)?\n)*\1\}$/gm;
const COMMENT = /^(?:\/\/|\/\*(?:(?!\*\/).)*\*\/$)/;
const BRACKETS = /^[{}()[\];,]*$/;

const isRust = (file) => file.endsWith('.rs');
const git = (...args) => execFileSync('git', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const root = git('rev-parse', '--show-toplevel').trim();
process.chdir(root);

const { values, positionals: [list] } = parseArgs({ allowPositionals: true, options: { base: { type: 'string', default: 'main' }, count: { type: 'boolean' } } });
const base = git('merge-base', `origin/${values.base}`, 'HEAD').trim();
const isJudged = (file) => /\.(?:rs|ts|mjs)$/.test(file) && PLACES.some((place) => file.startsWith(`${place}/`));
const isCode = (line) => !COMMENT.test(line) && !BRACKETS.test(line);

// The blocks are found where comments and strings are spaces, and the same lines are emptied in the text itself.
function withoutTests(text) {
  const bare = text.replace(NOT_CODE, (part) => part.replace(/[^\n]/g, ' ')).replace(/ +$/gm, '');
  const lines = text.split('\n');
  for (const { 0: block, index } of bare.matchAll(TESTS)) {
    const from = bare.slice(0, index).split('\n').length - 1;
    lines.fill('', from, from + block.split('\n').length);
  }
  return lines;
}

function isDecision(file, lines, at) {
  const line = lines[at];
  if (DECISION.test(line) || (isRust(file) && (CHOICE.test(line) || QUERY.test(line)))) return true;
  let before = at - 1;
  while (before >= 0 && (!lines[before] || COMMENT.test(lines[before]))) before--;
  return before >= 0 && (GOES_ON.test(lines[before]) || (isRust(file) ? RUST_GOES_ON : JS_GOES_ON).test(lines[before]));
}

const needed = new Map();
const unknown = new Map();
// What has no line to show: removed lines, and files that are not judged.
const elsewhere = new Map();
function scan() {
  const changed = (options, ...files) => git('diff', '--no-renames', '--no-ext-diff', '--no-color', ...options, base, 'HEAD', '--', ...files);
  for (const file of changed(['--name-only', '-z']).split('\0')) {
    if (!file || file.endsWith('.md') || TEST.test(file)) continue;
    const hunks = [...changed(['-U0'], file).matchAll(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm)].map((hunk) => hunk.slice(1).map((n) => Number(n ?? 1)));
    const read = (commit) => {
      const text = git('show', `${commit}:${file}`);
      return (isRust(file) ? withoutTests(text) : text.split('\n')).map((line) => line.trim());
    };
    const old = hunks.some(([, count]) => count) ? read(base) : [];
    const now = hunks.some(([, , , count]) => count) ? read('HEAD') : [];
    let more = 0;
    for (const [oldFrom, oldCount, from, count] of hunks) {
      more += old.slice(oldFrom - 1, oldFrom - 1 + oldCount).filter(isCode).length;
      for (let at = from; at < from + count; at++) {
        const line = now[at - 1];
        if (!isCode(line)) continue;
        if (!isJudged(file)) {
          more++;
          continue;
        }
        const found = isDecision(file, now, at - 1) ? needed : unknown;
        const key = `${file}\n${line}`;
        found.set(key, { file, line, at: [...(found.get(key)?.at ?? []), at] });
      }
    }
    // Without a hunk it is not text, or only its mode changed.
    if (more || !hunks.length) elsewhere.set(file, more);
  }
}
scan();
function notJudged() {
  const files = [...new Set([...[...unknown.values()].map(({ file }) => file), ...elsewhere.keys()])].sort();
  const count = [...unknown.values()].reduce((sum, { at }) => sum + at.length, 0) + [...elsewhere.values()].reduce((sum, more) => sum + more, 0);
  return { files, text: `not judged: ${count} lines in ${files.length} files` };
}

if (values.count) console.log(`${needed.size} changed decisions; ${notJudged().text}`);
else if (!list) {
  for (const { file, line } of needed.values()) console.log(JSON.stringify({ file, line }));
  for (const { file, line, at } of unknown.values()) console.log(JSON.stringify({ file, line, notJudged: at.length }));
  for (const [file, more] of elsewhere) console.log(JSON.stringify({ file, notJudged: more }));
}

// The script ends by itself: process.exit() would drop what a pipe has not taken yet.
if (list) {
  const bugs = JSON.parse(readFileSync(list, 'utf8'));
  const problems = [];
  const say = (bug, text) => problems.push(`${bug.file}: ${bug.line}\n  ${text}`);
  if (git('status', '--porcelain').trim()) problems.push('commit first: the bugs are planted in a copy of the last commit');
  const given = new Map();
  const keyOf = (bug) => `${bug.file}\n${bug.line?.trim()}`;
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
        const ran = rust ? /^test .* \.\.\. (?:ok|FAILED)$/m : /^ *(?:not )?ok \d+ - (?!\S*\.test\.\w+$)(?!.*# SKIP)/m;
        // The end of the run decides, as in CI: a test marked `todo` may fail without stopping anything.
        return !ran.test(done.stdout) ? 'none' : done.status === 0 ? 'green' : 'red';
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

  if (problems.length) {
    console.error(problems.join('\n'));
    process.exitCode = 1;
  } else {
    for (const bug of planted) if (!needed.has(keyOf(bug))) unknown.delete(keyOf(bug));
    const { files, text } = notJudged();
    const without = [...given.values()].filter(([bug]) => bug.why).length;
    console.log(`test gaps: ${needed.size} changed decisions, ${planted.length} bugs caught, ${without} without a test; ${text}${files.length ? ` (${files.join(', ')})` : ''}: ok`);
  }
}
