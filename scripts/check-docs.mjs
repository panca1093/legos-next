#!/usr/bin/env node
// Checks the links, named sections, wiki headers, verify numbers and plan status of the documents. Usage: node scripts/check-docs.mjs
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { posix } from 'node:path';

const PLACES = ['.agents', 'docs', 'AGENTS.md', 'CLAUDE.md', 'README.md'];
const LINK = /\]\(\s*(<[^>]*>|(?:[^()\s]|\([^()]*\))+)(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)/g;
const DEFINITION = /^ {0,3}\[[^\]^][^\]]*\]:\s*(<[^>]*>|\S+)/g;
// A file and, right after it, the section it names: in quotes, also after a comma, "section", §, > or →; or slanted.
const SECTION = /(?<![\w./:%-])([\w./-]+\.md)(?:#[\w-]+)?\s?[)`*>]*(?:,?\s+(?:section\s+|[§>→]\s*)?[(*_]*(?:["“]([^"“”]+)["”]|(['‘])([^'’]+)['’])|\s+\(?([*_])(?![*_\s])([^*_]+)\5(?![*_\w]))/g;
const LINK_TITLE = /(\]\(\s*[^)\s]+)\s+(?:"[^"]*"|'[^']*')\s*\)/g;
// The only way to write an item: its numbers, then text that starts with a capital letter. All else is reported.
const ITEM = /^- (`[A-Z]+-\d+`(?:, `[A-Z]+-\d+`)*(?: and `[A-Z]+-\d+`)?) (?![(*_`]*[A-Z]+-\d)[(*_`]*\p{Lu}/u;
const CODE = /(?<!`)(`+)(?!`).*?(?<!`)\1(?!`)/g;

const git = (...args) => execFileSync('git', args, { encoding: 'utf8' });
process.chdir(git('rev-parse', '--show-toplevel').trim());
const listed = (...places) => git('ls-files', '-z', '--', ...places).split('\0').filter((file) => file && existsSync(file));
const files = listed(...PLACES).filter((file) => file.endsWith('.md'));
// Git's own list of files and folders: a Mac also finds a path in the wrong case, GitHub does not.
const targets = new Set(['.']);
for (const file of listed()) for (let path = file; path !== '.'; path = posix.dirname(path)) targets.add(path);

// The lines outside the header and fenced code blocks; the others stay as empty lines, to keep the numbers.
function prose(file) {
  const lines = readFileSync(file, 'utf8').split(/\r?\n/);
  const header = lines[0] === '---' ? lines.indexOf('---', 1) : -1;
  let fence = '';
  return lines.map((line, i) => {
    if (i <= header) return '';
    // A block can open on the line of a list item, but not close there.
    const [, mark, rest] = line.match(fence ? /^[\s>]*(`{3,}|~{3,})(.*)$/ : /^(?:[\s>]|[-*+]\s|\d+[.)]\s)*(`{3,}|~{3,})(.*)$/) ?? [];
    if (fence) {
      if (mark?.startsWith(fence) && !rest.trim()) fence = '';
      return '';
    }
    if (mark && !(mark[0] === '`' && rest.includes('`'))) {
      fence = mark;
      return '';
    }
    return line;
  });
}

function links(file) {
  return prose(file).flatMap((line, i) => {
    const text = line.replace(CODE, '');
    return [...text.matchAll(LINK), ...text.matchAll(DEFINITION)].map(([, url]) => ({ url: url.replace(/^<|>$/g, ''), line: i + 1 }));
  });
}

const decode = (text) => {
  try { return decodeURIComponent(text); } catch { return text; }
};

// The file and heading a link points to, or nothing for a link to the web.
function resolve(file, url) {
  if (/^(https?|mailto):/i.test(url)) return;
  const [, path, anchor] = url.match(/^([^#]*)#?(.*)$/);
  const name = decode(path.split('?')[0]);
  const target = !name ? file : name.startsWith('/') ? posix.normalize(`.${name}`) : posix.join(posix.dirname(file), name);
  return { target, anchor: decode(anchor) };
}

// GitHub's name for a heading: the visible text in lower case, without punctuation, with hyphens for spaces.
function slug(heading) {
  const text = heading.replace(/!\[[^\]]*\]\([^)]*\)/g, '').replace(/\[([^\]]*)\]\([^)]*\)/g, '$1');
  return text
    .split(/(`[^`]*`)/)
    .map((part, i) => (i % 2 ? part : part.replace(/<[^>]*>/g, '').replace(/(?<![\p{L}\p{N}])_+(.+?)_+(?![\p{L}\p{N}])/gu, '$1')))
    .join('')
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, '')
    .replace(/ /g, '-');
}

const known = new Map();
function headings(file) {
  if (!known.has(file)) {
    const names = new Set();
    for (const line of prose(file)) {
      // shortcut: only `#` headings, add the underlined kind when a document uses it.
      const [, text] = line.match(/^ {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$/) ?? [];
      if (text === undefined) continue;
      const base = slug(text);
      let name = base;
      for (let n = 1; names.has(name); n++) name = `${base}-${n}`;
      names.add(name);
    }
    known.set(file, names);
  }
  return known.get(file);
}

const problems = [];
const linked = new Set();
let count = 0;

for (const file of files) {
  for (const { url, line } of links(file)) {
    const to = resolve(file, url);
    if (!to) continue;
    count++;
    if (posix.basename(file) === 'index.md') linked.add(`${file}\n${to.target}`);
    if (!targets.has(to.target.replace(/\/$/, ''))) problems.push(`${file}:${line}: broken link: ${url}`);
    else if (to.anchor && to.target.endsWith('.md') && !headings(to.target).has(to.anchor)) problems.push(`${file}:${line}: broken heading: ${url}`);
  }
}

for (const file of files) {
  const name = posix.basename(file);
  if (!file.startsWith('docs/wiki/') || name === 'index.md' || name === 'log.md') continue;
  const [, header = ''] = readFileSync(file, 'utf8').match(/^---\r?\n([\s\S]*?)\r?\n---(\r?\n|$)/) ?? [];
  if (!/^type:[ \t]+(?!""|''|#)\S/m.test(header)) problems.push(`${file}:1: no header with a type`);
  const index = `${posix.dirname(file)}/index.md`;
  if (!linked.has(`${index}\n${file}`)) problems.push(`${file}:1: not linked from ${index}`);
}

// A file as a text names it: from the folder of that text, from the root, or by the end of its path when only one file fits.
function named(file, name) {
  const near = [posix.join(posix.dirname(file), name), posix.join('.', name)].find((path) => targets.has(path));
  if (near) return near;
  const fits = [...targets].filter((path) => path.endsWith(`/${name}`));
  return fits.length === 1 ? fits[0] : undefined;
}

// What these checks cannot read is a problem too: a form that is skipped looks the same as a document that is right.
for (const file of files) {
  const lines = prose(file);
  for (const [i, written] of lines.entries()) {
    const line = written.replace(LINK_TITLE, '$1)');
    const code = [...line.matchAll(CODE)].map(({ 0: text, index }) => [index, index + text.length]);
    for (const { 0: text, 1: path, 2: double, 4: single, 6: slanted, index } of line.matchAll(SECTION)) {
      if (code.some(([from, to]) => from <= index && index + text.length <= to)) continue;
      const target = named(file, path);
      const title = double ?? single ?? slanted;
      if (!target) problems.push(`${file}:${i + 1}: "${title}" is looked for in ${path}, which is no file here or fits several: write its path from the top of the repository, or put the whole text in code when it names no section`);
      else if (!headings(target).has(slug(title))) problems.push(`${file}:${i + 1}: no section "${title}" in ${target}: name the section and file where it is now`);
    }
  }
  if (/^\.agents\/skills\/verify-legos\/features\/(?!README)/.test(file)) numbers(file, lines);
  if (/^\.agents\/adr-docs\/plan-[^/]*$/.test(file)) status(file, lines);
}

function numbers(file, lines) {
  const seen = new Map();
  let section = '';
  let items = 0;
  for (const [i, line] of lines.entries()) {
    section = line.match(/^##\s+(.*?)\s*$/)?.[1] ?? section;
    if (section !== 'Sub-features' || !/^ ?([-*+]|\d+[.)])\s/.test(line)) continue;
    items++;
    const at = `${file}:${i + 1}`;
    const own = line.match(ITEM)?.[1];
    if (!own) problems.push(`${at}: write the item as - \`ABC-1\` Text or - \`ABC-1\`, \`ABC-2\` and \`ABC-3\` Text, where the text starts with a capital letter and not with another number; what is no feature is a paragraph`);
    for (const [number] of own?.matchAll(/[A-Z]+-\d+/g) ?? []) {
      if (seen.has(number)) problems.push(`${at}: ${number} is already used on line ${seen.get(number)}: give this one the next free number`);
      else seen.set(number, i + 1);
    }
  }
  if (!items) problems.push(`${file}:1: no list under "## Sub-features": the numbers cannot be checked`);
}

function status(file, lines) {
  const text = lines.map((line) => line.replace(CODE, '').replace(/["“][^"“”]*["”]/g, '')).join('\n');
  for (const { index } of text.matchAll(/(?<![\p{L}\p{N}])in[\s_*~-]+review(?![\p{L}\p{N}])/giu)) problems.push(`${file}:${text.slice(0, index).split('\n').length}: a plan is written as it will be true after the merge: say what is built and what is left, not "in review"; a text about something else puts the words in quotes`);
  if (!lines.some((line) => /^Status:\s*\S/.test(line))) problems.push(`${file}:1: no line that starts with "Status:" and says how far the plan is`);
}

if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else console.log(`docs: ${files.length} files, ${count} links: ok`);
