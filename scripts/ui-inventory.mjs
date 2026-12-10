#!/usr/bin/env node
// Inventory of interactive elements and design-system component use in web/ and prototype/, as compact markdown.
// Usage (from the repo root): node scripts/ui-inventory.mjs [--full] [--top N]
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { openingTags, walk } from './jsx.mjs';

const root = resolve(import.meta.dirname, '..');
const full = process.argv.includes('--full');
const top = Number(process.argv[process.argv.indexOf('--top') + 1]) || 3;
const PACKAGES = ['web/src', 'prototype/src'];
const KINDS = new Set(['button', 'input', 'select', 'textarea', 'a']);
const VISUAL = /^-?(text|bg|border|rounded|shadow|font|p[xytrblse]?|h|min-h|gap|opacity|ring|outline|leading|tracking)-|^(border|rounded|shadow|outline|uppercase|lowercase|underline)$/;

// The design system's component list is its published API; design-system.json has no component index.
const dsComponents = [...readFileSync(join(root, 'design/system/components/index.d.ts'), 'utf8').matchAll(/export interface (\w+)Props\b/g)].map((m) => m[1]);
const DS_IMPORT = /import\s*\{([^}]*)\}\s*from\s*['"]virtual:legos-design-system['"]/;

function attrValue(body, name) {
  const at = body.search(new RegExp(`\\s${name}=`));
  if (at < 0) return null;
  let i = body.indexOf('=', at) + 1;
  if (body[i] !== '{') return body.slice(i).match(/^(["'])(.*?)\1/s)?.[2] ?? '';
  let depth = 0; const start = i;
  for (; i < body.length; i++) { depth += body[i] === '{' ? 1 : body[i] === '}' ? -1 : 0; if (!depth) break; }
  return body.slice(start, i + 1);
}

function signature(body, cssClasses) {
  const value = attrValue(body, 'className');
  if (value === null) return '(none)';
  if (/^\{\s*[\w.]+\s*\}$/.test(value)) return `$${value.slice(1, -1).trim()}`;
  const tokens = new Set(value.split(/[\s"'`{},$]+/).filter((t) => VISUAL.test(t.split(':').pop()) || cssClasses.has(t)));
  return [...tokens].sort().join(' ') || '(layout only)';
}
assert.equal(signature('<button className={`flex px-2 ${on ? "bg-[var(--a)]" : ""} hover:bg-[var(--b)] tab`}', new Set(['tab'])), 'bg-[var(--a)] hover:bg-[var(--b)] px-2 tab');
assert.equal(signature('<button className={BTN.quiet} onClick={() => go(a > b)}', new Set()), '$BTN.quiet');
assert.equal(signature('<a href="#">', new Set()), '(none)');

const out = [];
for (const pkg of PACKAGES) {
  const all = walk(join(root, pkg));
  const files = all.filter((f) => f.endsWith('.tsx'));
  const cssClasses = new Set(all.filter((f) => f.endsWith('.css')).flatMap((f) => [...readFileSync(f, 'utf8').matchAll(/\.([a-z][\w-]*)/g)].map((m) => m[1])));
  const elements = new Map();
  const uses = new Map();
  const rebuilt = [];
  for (const file of files) {
    const text = readFileSync(file, 'utf8');
    const rel = relative(root, file);
    const line = (index) => text.slice(0, index).split('\n').length;
    for (const t of openingTags(text, '[a-z][a-z0-9]*')) {
      const tag = t.body.slice(1).match(/^[a-z0-9]+/)[0];
      if (!KINDS.has(tag) && !/\sonClick=/.test(t.body)) continue;
      const kind = KINDS.has(tag) ? tag : `${tag}[onClick]`;
      const list = elements.get(kind) ?? elements.set(kind, []).get(kind);
      list.push({ at: `${rel}:${line(t.index)}`, sig: signature(t.body, cssClasses) });
    }
    const imported = new Set((text.match(DS_IMPORT)?.[1] ?? '').split(',').map((s) => s.trim()).filter(Boolean));
    for (const name of dsComponents) {
      if (imported.has(name)) uses.set(name, (uses.get(name) ?? 0) + (text.match(new RegExp(`<${name}\\b`, 'g'))?.length ?? 0));
      for (const m of text.matchAll(new RegExp(`(?:function\\s+${name}\\s*\\(|const\\s+${name}\\s*(?::[^=]+)?=\\s*(?:\\(|React\\.|memo|forwardRef))`, 'g'))) rebuilt.push(`${name} ${rel}:${line(m.index)}`);
    }
  }

  out.push(`## ${pkg} (${files.length} files)`, '');
  out.push(`**Design system:** uses ${[...uses].map(([n, c]) => `${n}×${c}`).join(', ') || 'none'}`);
  out.push(`**Rebuilt by hand:** ${rebuilt.join(', ') || 'none'}`);
  out.push(`**Not used:** ${dsComponents.filter((n) => !uses.has(n)).join(', ') || 'none'}`, '');
  out.push('| element | count | signatures | top signatures (count, first at) |', '|---|---|---|---|');
  for (const [kind, list] of [...elements].sort((a, b) => b[1].length - a[1].length)) {
    const bySig = new Map();
    for (const e of list) (bySig.get(e.sig) ?? bySig.set(e.sig, []).get(e.sig)).push(e.at);
    const ranked = [...bySig].sort((a, b) => b[1].length - a[1].length);
    const shown = ranked.slice(0, top).map(([sig, at]) => `\`${sig}\` ${at.length}, ${at[0]}`).join('<br>');
    out.push(`| ${kind} | ${list.length} | ${bySig.size} | ${shown}${ranked.length > top ? `<br>+${ranked.length - top} more` : ''} |`);
  }
  out.push('');
  if (full) {
    for (const [kind, list] of elements) {
      out.push(`### ${pkg} ${kind}`, '');
      for (const e of list) out.push(`- ${e.at} \`${e.sig}\``);
      out.push('');
    }
  }
}

console.log(`# UI inventory\n\nSignature: the visual utility classes and stylesheet classes of an element's className, sorted (\`$NAME\` is a shared class constant).\n\n${out.join('\n')}`);
