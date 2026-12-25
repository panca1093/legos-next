#!/usr/bin/env node
// Checks what the compiler does not: areas inside a crate, what the inner crates depend on, and who starts programs.
// Usage: node scripts/check-layers.mjs [repo root]
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';

// An area may use only the areas before it: .agents/adr-docs/spec-server-architecture.md
const AREAS = ['memory', 'ops', 'security', 'agents', 'engines', 'connections', 'spaces', 'chat', 'work'];
const LAYERS = ['domain', 'application', 'infrastructure', 'api'];
// Rules and use cases know no database, framework or network.
const ALLOWED = { domain: ['serde'], application: ['domain', 'serde', 'serde_json', 'tempfile'] };
const ROOTS = `(?:crate|super|${LAYERS.join('|')})`;

const root = resolve(process.argv[2] ?? join(import.meta.dirname, '..'));

function sources(crate) {
  const src = join(root, 'server/crates', crate, 'src');
  if (!existsSync(src)) return [];
  return readdirSync(src, { recursive: true })
    .filter((file) => file.endsWith('.rs'))
    .map((file) => {
      const path = join(src, file);
      const text = readFileSync(path, 'utf8').replace(/\/\/.*$/gm, '');
      return { inside: file.split(sep), name: relative(root, path).split(sep).join('/'), text };
    });
}

// The areas a file names through `use` or through a full path.
function used(text) {
  const statements = text.match(new RegExp(`\\buse\\s+${ROOTS}::[^;]*;`, 'g')) ?? [];
  const paths = [...text.matchAll(new RegExp(`\\b${ROOTS}::(\\w+)`, 'g'))].map((match) => match[1]);
  const named = [...statements.flatMap((statement) => statement.match(/\w+/g)), ...paths];
  return AREAS.filter((area) => named.includes(area));
}

// The names in every dependency table of a Cargo.toml, those for tests aside.
function dependencies(toml) {
  const names = [];
  let inside = false;
  for (const line of toml.split('\n').map((text) => text.trim())) {
    if (line.startsWith('[')) {
      const table = line.includes('dev-dependencies') ? null : line.match(/dependencies(?:\.([\w-]+))?\]/);
      if (table?.[1]) names.push(table[1]);
      inside = Boolean(table) && !table[1];
    } else if (inside) {
      const name = line.match(/^"?([\w-]+)"?\s*[=.]/)?.[1];
      // A renamed entry depends on what `package` names.
      if (name) names.push(line.match(/\bpackage\s*=\s*"([\w-]+)"/)?.[1] ?? name);
    }
  }
  return names;
}

// Only these start `git` or `gh` that sign in to a forge; the terminal builds its environment from nothing.
const MAY_USE_TOKENS = ['infrastructure/src/exec.rs', 'infrastructure/src/pty.rs', 'infrastructure/src/connections/skill_files.rs', 'infrastructure/src/spaces/git.rs'].map((file) => `server/crates/${file}`);

const problems = [];
for (const layer of LAYERS) {
  for (const { inside, name, text } of sources(layer)) {
    if (inside.join('/') === 'lib.rs') continue;
    const own = AREAS.indexOf(inside[0].replace(/\.rs$/, ''));
    for (const area of used(text)) {
      if (AREAS.indexOf(area) <= own) continue;
      problems.push(`${name}: ${own < 0 ? 'shared code' : AREAS[own]} may not use ${area}`);
    }
  }
}
for (const [crate, allowed] of Object.entries(ALLOWED)) {
  const manifest = join(root, 'server/crates', crate, 'Cargo.toml');
  if (!existsSync(manifest)) continue;
  for (const name of dependencies(readFileSync(manifest, 'utf8'))) {
    if (!allowed.includes(name)) problems.push(`server/crates/${crate}/Cargo.toml: ${crate} may not depend on ${name}`);
  }
}
for (const crate of [...LAYERS, 'studio']) {
  for (const { inside, name, text } of sources(crate)) {
    if (name === 'server/crates/infrastructure/src/process.rs') continue;
    if (inside.includes('tests') || inside.at(-1) === 'tests.rs') continue;
    const production = text.split(/#\[cfg\(test\)\]\s*mod \w+\s*\{/)[0];
    if (production.includes('Command::new(')) problems.push(`${name}: start programs with infrastructure::process`);
    if (/\bwith_tokens\(/.test(production) && !MAY_USE_TOKENS.includes(name)) problems.push(`${name}: may not hand on tokens; use process::command or process::without_tokens`);
  }
}

for (const problem of problems) console.error(problem);
if (problems.length) process.exitCode = 1;
else console.log('layers: ok');
