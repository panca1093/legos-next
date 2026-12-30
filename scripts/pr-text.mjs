#!/usr/bin/env node
// Compares the text of a pull request with what is true now. Usage: node scripts/pr-text.mjs <number>, on its last commit.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { scope } from './ci-scope.mjs';
import { kindsLines, plain } from './kinds.mjs';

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
const start = git('merge-base', `origin/${base}`, head).stdout.trim();
if (!start) {
  console.error(`the commit ${head.slice(0, 8)} or origin/${base} is not here: run git fetch`);
  process.exit(1);
}
// The files that changed from a commit to the last one, without documents.
const changedSince = (from) => git('diff', '--name-only', '--no-renames', from, head, '--', '.', ':(exclude)*.md').stdout.trim().split('\n');
const files = changedSince(start);
const below = base === 'main' ? '' : ` --base ${base}`;
const servers = files.filter((file) => file.startsWith('server/'));
const onMac = servers.length > 0 && [start, head].some((commit) => git('grep', '-qE', 'target_os *= *"macos"', commit, '--', ...servers).status === 0);
// These run again, and the text has to hold what they say now.
const QUICK = ['node scripts/check-docs.mjs', 'node scripts/repeats.mjs', `node scripts/test-gaps.mjs --count${below}`];
// These are not run again: the text names the commit they were right on, and since then only documents changed.
const APP = 'scripts/check.sh app';
const SLOW = [`scripts/check.sh server${onMac ? ' # on macOS' : ''}`, 'scripts/check.sh web', 'scripts/check.sh journeys', APP, `node scripts/test-gaps.mjs <bugs>${below}`];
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
for (const command of SLOW) {
  const said = (checks[0] ?? '').split(`$ ${command}\n`)[1]?.split('\n')[0] ?? '';
  const [line, commit] = said.match(/^  (?:ok on ([0-9a-f]{40})|not needed: \S.*)$/) ?? [];
  const from = commit ?? start;
  // What the app build needs is decided in one place, for GitHub too.
  const since = (command === APP && !commit ? files.filter((file) => scope([file]).app) : changedSince(from)).join(', ');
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
const reviews = [...parts('Review (?!Ledger$)'), ...parts("Owner's comments")];
for (const [i, part] of reviews.entries()) {
  const [title] = part.split('\n');
  const [ok, number, commit, found] = title.match(new RegExp(`^### (?:Review (\\d+) of \`([0-9a-f]{8})\`: (?:${VERDICTS}), |Owner's comments: )(\\d+) findings?$`)) ?? [];
  if (!ok || (commit && Number(number) !== i + 1)) {
    problems.push(`"${title}" should be "### Review ${i + 1} of \`<8 signs of the commit>\`: <${VERDICTS}>, <n> findings" or "### Owner's comments: <n> findings"`);
    continue;
  }
  if (commit) reviewed = commit;
  // Every row of its table, without the title and the line below it.
  const rows = [...part.matchAll(/^ *\| *([^|\n]*?) *\|(?: *([^|\n]*?) *\|)?.*$/gm)].filter(([row, first]) => first !== '#' && !/^[ |:-]+$/.test(row));
  const wanted = Array.from({ length: Number(found) }, (_, n) => String(n + 1));
  if (rows.map(([, n]) => n).join() !== wanted.join()) problems.push(`"${title}" needs a table whose rows start with "| 1 | <kind> |" up to ${found}, one for each finding`);
  for (const [, n, kind] of rows) {
    if (kind !== 'none' && !known.includes(kind)) problems.push(`"${title}", row ${n}: "${kind}" is not a kind of AGENTS.md; a NIT has "none"`);
    else if (kind !== 'none') kinds.add(kind);
  }
}

// The table of pr-review, section 5.
const ledgers = parts('Review Ledger$');
const HEAD = '| ID | Round | Origin | Pass / Checkpoint | Level | Kind | Status | Summary |';
// The cells of a table line, where "\|" is text of a cell and not its end.
const cut = (row) => row.split(/(?<!\\)\|/).map((cell) => cell.replaceAll('\\|', '/'));
for (const ledger of ledgers) {
  const [head, below = '', ...lines] = ledger.split('\n').filter((text) => /^ *\|/.test(text));
  const rows = lines.map(cut);
  const cells = rows.map((row) => row.map((cell) => cell.trim()));
  const ids = new Set(cells.map(([, id]) => id));
  if (ledgers.length > 1 || head !== HEAD || !/^\|(?: *:?-+:? *\|){8}$/.test(below) || ids.size < rows.length || !rows.every((row) => /^\| F\d+ \|(?:[^|]+\|){3} (?:BLOCKER|FIX|TEST|NIT) \|(?:[^|]+\|){3}$/.test(row.join('|'))))
    problems.push(`the Review Ledger is there once, with the head "${HEAD}", and each finding has one row "| F1 | ..." with all cells`);
  for (const [, id, , , , , kind] of cells) {
    if (kind !== 'none' && !known.includes(kind)) problems.push(`the Review Ledger, ${id}: "${kind}" is not a kind of AGENTS.md; a NIT has "none"`);
    else if (kind !== 'none') kinds.add(kind);
  }
}

// Whatever else speaks of a review, and every other table, is reported, because it would not be counted. Left out is only
// what is certain: the parts that were read above, a list of planted bugs, and a table with a head of this list.
const TABLES = ['Now | Later', 'Before | Now', 'Problem | Before | Now', 'Promise | Proof', 'Rule | Proof', 'Case | Rule | Result | Proof', 'Case | Rule | State / Input | History | Entry | Expected | Proof', 'Target | Callers found | Inspected | Result', 'Risk | What limits it', 'Light | Dark'];
const json = (text) => {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
};
const isText = (value) => typeof value === 'string';
const isBug = (bug) => Object.keys(Object(bug)).every((key) => ['file', 'line', 'put', 'test', 'in', 'why'].includes(key))
  && [bug?.file, bug?.line].every((value) => isText(value) && value) && [bug.put, bug.why].some(isText);
const isBugs = (value) => Array.isArray(value) && value.length > 0 && value.every(isBug);
// A fenced block, also indented, quoted, in a list or never closed.
const FENCE = /^[ \t>*+-]*(?:\d+[.)] +)?(```+(?=[^`\n]*$)|~~~+)(.*)\n([\s\S]*?)(?:^[ \t>]*\1[`~]*[ \t]*$|(?![\s\S]))/gm;
const notRead = (text) => problems.push(`"${text}" is not read: write "### Review <n> of ..." or "### Owner's comments: ...", or use other words`);
const unread = (part) => part.split('\n').slice(1).filter((text) => !/^ *\|/.test(text)).join('\n');
const left = [...[...reviews, ...ledgers].map((part) => [part, unread(part)]), ...checks.map((part) => [part, ''])]
  .reduce((text, [part, kept]) => text.replace(part, () => kept), body)
  .replace(FENCE, (block, ticks, info, text) => {
    const content = text.replace(/^[ \t>]+/gm, '');
    const value = json(content);
    // What does not parse counts by its first signs.
    const like = value === undefined ? /^\s*[[{]\s*["'[{]/.test(content) : value instanceof Object;
    if (!/json/i.test(info) && !like) return block;
    if (!isBugs(value)) notRead(block.split('\n', 2).join(' ').trim());
    return '';
  });
const rest = left.split('\n');
// The same lines with every block empty, because pipes and tags in a block are code.
const shown = left.replace(FENCE, (block) => block.replace(/[^\n]/g, '')).split('\n');
const cells = (text) => text.trim().match(/^\|(.*)\|$/)?.[1].split('|').map((cell) => cell.trim()) ?? [];
const isHead = (text, below) => TABLES.includes(cells(text).join(' | ')) && cells(below).length === cells(text).length && cells(below).every((cell) => /^:?-+:?$/.test(cell));
// A head and the line that splits it off are a table also in a block, where none is read.
const isSplit = (text, below) => text.includes('|') && /^(?=.*-)(?=.*\|)[ \t>*+\d.)|:-]+$/.test(below);
const isTable = (text) => /^[ \t>*+\d.)-]*\|/.test(text) || /<\/?(?:table|tr|td|th)\b/i.test(text.replace(/`[^`]*`/g, ''));
const JSON_LINE = /^[\s>*+-]*(?:\d+[.)] +)?(?:[[{]\s*)*"[^"]*"\s*:/;
const isTitle = (text, next = '') => /^[\s>*+-]*#{1,6}\s|<(?:h\d|summary|b|strong)\b|^[\W\d]*(?:\*|\b_).*[*_]\W*$/i.test(text) || /^ *(?:=+|-{2,}) *$/.test(next);
// A line that starts with it, such as "Review 2: changes requested".
const START = /^[\W\d_]*(?:(?:first|second|third|last)\s+)?(?:reviews?|findings?)\b[^\w\n]*(?:\w+[^\w\n]*)?:|^[\W\d_]*reviews?\W+\d/i;
const RESULT = new RegExp(`\\b(?:${VERDICTS}|blockers?|(?:\\d+|no|zero|one|two|three|four|five) findings?)\\b`, 'i');
// A table row whose first cell starts with the number of a finding.
const ROW = /^[\W_]*F\d+(?![A-Za-z\d])[^|]*\|/;
let allowed = false;
let told = false;
for (const [i, text] of rest.entries()) {
  const prose = shown[i];
  const below = rest[i + 1] ?? '';
  allowed = (allowed && /^\s*\|/.test(prose)) || isHead(prose, below);
  if (!text.trim()) told = false;
  // A table is reported by its first line; what follows it up to an empty line belongs to it.
  else if (!told && !allowed && (isTable(prose) || isSplit(text, below))) {
    told = true;
    problems.push(`"${text.trim()}" is not a table of this text: use one of ${TABLES.join(' · ')}, or a list`);
  }
  if (!told && (JSON_LINE.test(prose) || RESULT.test(text) || START.test(text) || ROW.test(plain(text)) || (isTitle(text, rest[i + 1]) && /review|comment|finding/i.test(text)))) notRead(text);
}

const line = `Kinds: ${[...kinds].sort().join(', ') || 'none'}`;
if (kindsLines(body).join('\n') !== line) problems.push(`the kinds of the rows above stand on one line: "${line}"`);
const open = /^Not reviewed: \S/m.test(body);
if (reviewed && head.startsWith(reviewed) ? open : !open) problems.push(open ? 'the last commit is reviewed: take the line "Not reviewed:" out' : `the last commit, ${head.slice(0, 8)}, has no review: add a line "Not reviewed: <why, or what comes next>"`);

if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else console.log('pr text: ok');
