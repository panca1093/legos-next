#!/usr/bin/env node
// Compares the text of a pull request with what is true now. Usage: node scripts/pr-text.mjs <number>, on its last commit.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { kindsLines } from './kinds.mjs';

// Left out, because every new pull request changes it.
const COUNT = /^\d+ of \d+ pull requests have a Kinds line\n/m;
const VERDICTS = 'APPROVE|REQUEST_CHANGES|ABSTAIN';

const sh = (program, ...args) => spawnSync(program, args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const git = (...args) => sh('git', ...args);
process.chdir(git('rev-parse', '--show-toplevel').stdout.trim());
const problems = [];

const asked = sh('gh', 'pr', 'view', ...process.argv.slice(2), '--json', 'body,headRefOid,baseRefName');
if (asked.status !== 0) {
  console.error(`gh pr view failed: ${(asked.stderr || asked.error?.message || '').trim()}`);
  process.exit(1);
}
const { body: written, headRefOid: head, baseRefName: base } = JSON.parse(asked.stdout);
const below = base === 'main' ? '' : ` --base ${base}`;
// These run again, and the text has to hold what they say now.
const QUICK = ['node scripts/check-docs.mjs', 'node scripts/repeats.mjs', `node scripts/test-gaps.mjs --count${below}`];
// These are not run again: the text names the commit they were right on, and since then only documents changed.
const SLOW = ['scripts/check.sh server', 'scripts/check.sh web', 'scripts/check.sh journeys', `node scripts/test-gaps.mjs <bugs>${below}`];
const body = written.replace(/\r/g, '');
if (git('rev-parse', 'HEAD').stdout.trim() !== head || git('status', '--porcelain').stdout.trim())
  problems.push(`run this on the last commit of the pull request, ${head.slice(0, 8)}, with nothing changed`);

// The parts that start with this title, each up to the next title.
const parts = (title) => [...body.matchAll(new RegExp(`^### ${title}.*\\n[\\s\\S]*?(?=^#{1,3} |^Kinds:|(?![\\s\\S]))`, 'gm'))].map(([part]) => part);

// The script writes the part with the commits that the text names, and the text has to be the same.
const checks = parts('Checks');
let right = '### Checks\n\n```\n';
for (const command of QUICK) {
  const { stdout, stderr, status } = sh(...command.split(' '));
  right += `$ ${command}\n${`${stdout}${stderr}`.replace(COUNT, '').trim().replace(/^/gm, '  ')}\n  exit ${status}\n`;
}
const start = git('merge-base', `origin/${base}`, head).stdout.trim();
for (const command of SLOW) {
  const said = (checks[0] ?? '').split(`$ ${command}\n`)[1]?.split('\n')[0] ?? '';
  const [line, commit] = said.match(/^  (?:ok on ([0-9a-f]{40})|not needed: \S.*)$/) ?? [];
  const from = commit ?? start;
  const since = git('diff', '--name-only', '--no-renames', from, head, '--', '.', ':(exclude)*.md').stdout.trim().replace(/\n/g, ', ');
  if (!line) problems.push(`"$ ${command}" is followed by "  ok on <the whole commit>" or "  not needed: <why>"`);
  else if (git('merge-base', '--is-ancestor', from, head).status !== 0) problems.push(`"$ ${command}" was right on ${from.slice(0, 8)}, which is not in this branch: run it again`);
  else if (since) problems.push(`"$ ${command}": ${since} changed since ${from.slice(0, 8)}: run it again`);
  right += `$ ${command}\n${line ?? '  ?'}\n`;
}
right += '```\n';
if (checks.length !== 1 || checks[0].trimEnd() !== right.trimEnd()) problems.push(`the part Checks is there once and says:\n\n${right}`);

const known = [...readFileSync('AGENTS.md', 'utf8').matchAll(/^\| `([a-z-]+)` \|/gm)].map(([, kind]) => kind);
const kinds = new Set();
let reviewed = '';
const reviews = [...parts('Review '), ...parts("Owner's comments")];
for (const [i, part] of reviews.entries()) {
  const [title] = part.split('\n');
  const [ok, number, commit, found] = title.match(new RegExp(`^### (?:Review (\\d+) of \`([0-9a-f]{8})\`: (?:${VERDICTS}), |Owner's comments: )(\\d+) findings?$`)) ?? [];
  if (!ok || (commit && Number(number) !== i + 1)) {
    problems.push(`"${title}" should be "### Review ${i + 1} of \`<8 signs of the commit>\`: <${VERDICTS}>, <n> findings" or "### Owner's comments: <n> findings"`);
    continue;
  }
  if (commit) reviewed = commit;
  const rows = [...part.matchAll(/^\| *(\d+) *\| *([^|]*?) *\|/gm)];
  const wanted = Array.from({ length: Number(found) }, (_, n) => String(n + 1));
  if (rows.map(([, n]) => n).join() !== wanted.join()) problems.push(`"${title}" needs a table whose rows start with "| 1 | <kind> |" up to ${found}, one for each finding`);
  for (const [, n, kind] of rows) {
    if (kind !== 'none' && !known.includes(kind)) problems.push(`"${title}", row ${n}: "${kind}" is not a kind of AGENTS.md; a NIT has "none"`);
    else if (kind !== 'none') kinds.add(kind);
  }
}

// A review under another title is reported, because its findings would not count.
const read = reviews.map((part) => part.split('\n')[0]);
for (const [title] of body.matchAll(/^ {0,3}#{1,6} .*(?:review|comment|finding).*$/gim))
  if (!read.includes(title)) problems.push(`"${title}" is not read: write "### Review <n> of ..." or "### Owner's comments: ...", or use other words`);
const rest = reviews.reduce((text, part) => text.replace(part, () => ''), body);
if (/^(?=.*\|\s*kind\s*\|)(?=.*\|\s*findings?\s*\|).*$/im.test(rest)) problems.push('a table with kinds and findings stands in the part of its review');

const line = `Kinds: ${[...kinds].sort().join(', ') || 'none'}`;
if (kindsLines(body).join('\n') !== line) problems.push(`the kinds of the rows above stand on one line: "${line}"`);
const open = /^Not reviewed: \S/m.test(body);
if (reviewed && head.startsWith(reviewed) ? open : !open) problems.push(open ? 'the last commit is reviewed: take the line "Not reviewed:" out' : `the last commit, ${head.slice(0, 8)}, has no review: add a line "Not reviewed: <why, or what comes next>"`);

if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else console.log('pr text: ok');
