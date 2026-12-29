#!/usr/bin/env node
// Names the kinds of problems that came back and have no check yet. Usage: node scripts/repeats.mjs [repo root]
// Reads the `Kinds:` lines of the pull requests and the table "Kinds of problems" in AGENTS.md.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { kindsLines, plain } from './kinds.mjs';

const root = process.argv[2] ?? join(import.meta.dirname, '..');
const problems = [];

const [, section = ''] = readFileSync(join(root, 'AGENTS.md'), 'utf8').match(/^## Kinds of problems\n([\s\S]*?)(?=^## |$(?![\s\S]))/m) ?? [];
const held = new Map([...section.matchAll(/^\| `([^`]+)` \|.*\| (.+?) \|$/gm)].map(([, kind, by]) => [kind, { by, date: by.match(/\d{4}-\d\d-\d\d/)?.[0] ?? '' }]));
if (!held.size) problems.push('no table "Kinds of problems" in AGENTS.md');
for (const [kind, { by, date }] of held) if (by !== '-' && !date) problems.push(`${kind}: write the date of the check behind it in AGENTS.md`);

// shortcut: the newest 200 pull requests, raise it when a kind comes back more slowly than that.
const gh = spawnSync('gh', ['pr', 'list', '--state', 'all', '--limit', '200', '--json', 'number,body,createdAt'], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
if (gh.status !== 0) problems.push(`gh pr list failed: ${(gh.stderr || gh.error?.message || '').trim()}`);
const prs = gh.status === 0 ? JSON.parse(gh.stdout) : [];

const seen = new Map();
const empty = [];
let named = 0;
for (const { number, body, createdAt } of prs.sort((a, b) => a.number - b.number)) {
  const lines = kindsLines(body).map(plain).map((line) => line.slice(line.indexOf(':') + 1).replace(/[`*_#>|]/g, ''));
  const kinds = new Set(lines.flatMap((text) => text.toLowerCase().replace(/\./g, '').split(',').map((kind) => kind.trim())));
  kinds.delete('');
  if (lines.length) kinds.size ? named++ : empty.push(`#${number}`);
  for (const kind of kinds) {
    if (kind === 'none') continue;
    // shortcut: a pull request counts from the day it was opened, compare its findings instead when one stays open for long.
    if (createdAt.slice(0, 10) <= (held.get(kind)?.date ?? '')) continue;
    seen.set(kind, [...(seen.get(kind) ?? []), `#${number}`]);
  }
}
if (empty.length) problems.push(`${empty.join(', ')}: write the kinds on the same line as "Kinds:", or none`);
for (const [kind, numbers] of seen) {
  const where = `${kind}: ${numbers.join(', ')}`;
  if (!held.has(kind)) problems.push(`${where} is not in AGENTS.md: use a kind of the table, or ask the owner to add it`);
  else if (numbers.length > 1) problems.push(`${where} came back. Held by: ${held.get(kind).by}. Build its check before the next feature (.agents/refs/development-workflow.md, "Learn")`);
}

console.log(`${named} of ${prs.length} pull requests have a Kinds line`);
if (problems.length) {
  console.error(problems.join('\n'));
  process.exitCode = 1;
} else console.log('repeats: ok');
