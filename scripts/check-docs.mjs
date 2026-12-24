#!/usr/bin/env node
// Checks the links and wiki headers of the documents. Usage: node scripts/check-docs.mjs
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { posix } from 'node:path';

const PLACES = ['.agents', 'docs', 'AGENTS.md', 'CLAUDE.md', 'README.md', 'design/README.md', 'prototype/README.md', 'spikes/README.md'];
const LINK = /\]\(\s*(<[^>]*>|(?:[^()\s]|\([^()]*\))+)(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)/g;
const DEFINITION = /^ {0,3}\[[^\]^][^\]]*\]:\s*(<[^>]*>|\S+)/g;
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

if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else console.log(`docs: ${files.length} files, ${count} links: ok`);
