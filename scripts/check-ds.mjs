#!/usr/bin/env node
// Fails when a package's styles bypass the design-system tokens. Rules: AGENTS.md "UI rules".
// Usage (from web/ or prototype/): node ../scripts/check-ds.mjs src [--elements]
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';

const root = resolve(process.argv[2] ?? 'src');
const checkElements = process.argv.includes('--elements');

const walk = (dir) => readdirSync(dir).flatMap((name) => {
  const path = join(dir, name);
  return statSync(path).isDirectory() ? walk(path) : [path];
});
const all = walk(root);
const tsx = all.filter((f) => f.endsWith('.tsx'));
const css = all.filter((f) => f.endsWith('.css') && !f.endsWith('tokens.css'));
const defined = new Set(all.filter((f) => f.endsWith('.css')).flatMap((f) => [...readFileSync(f, 'utf8').matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1])));

const SPACE = new Set(['0', '1', '2', '3', '4', '5', '6', '8', 'px', 'auto']);
const PALETTE = /-(slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d+|-(white|black)(\/\d+)?$/;
const RAW = /#[0-9a-f]{3,8}\b|\d+(\.\d+)?(px|rem)\b|\b(rgb|rgba|hsl|hsla|oklch)\(/i;

const classRules = [
  [/^-?(px|py|pt|pr|pb|pl|ps|pe|p|mx|my|mt|mr|mb|ml|ms|me|m|gap-x|gap-y|gap|space-x|space-y)-([\d.]+|px|auto|\[.*\])$/,
    (m) => !SPACE.has(m[2]) && !(/^\d+$/.test(m[2]) && +m[2] > 8) && !m[2].startsWith('[var(') && `spacing ${m[0]}: use the space scale 1 2 3 4 5 6 8 (4-32px); whole steps above 8 are layout offsets`],
  [/^text-(xs|sm|base|lg|\d?xl|\[\d.*\])$/, (m) => `type ${m[0]}: use text-display|title|heading|body|body-sm|label|overline|mono|mono-sm`],
  [/^rounded(-[trbl]{1,2}|-[se]{1,2})?(?:-(.+))?$/, (m) => !['full', 'none'].includes(m[2]) && !(m[2] ?? '').startsWith('ds-') && `radius ${m[0]}: use rounded-ds-xs|sm|md|lg|pill`],
  [/^shadow(?:-(2xs|xs|sm|md|lg|xl|2xl|inner))?$/, (m) => `shadow ${m[0]}: use shadow-[var(--shadow-frame)] or shadow-[var(--shadow-pop)]`],
  [/^font-(thin|extralight|light|bold|extrabold|black)$/, (m) => `weight ${m[0]}: the type scale uses normal, medium and semibold`],
  [/^[a-z0-9/-]+$/, (m) => PALETTE.test(m[0]) && `colour ${m[0]}: use a token, e.g. bg-[var(--accent)]`],
  [/^[a-z0-9-]+-\[var\((--[a-z0-9-]+)\)\]$/, (m) => !defined.has(m[1]) && `token ${m[0]}: ${m[1]} is not a design-system token`],
  [/^(text|bg|border(?:-[xytrbl])?|ring|outline|fill|stroke|shadow|rounded(?:-[a-z]+)?|-?[pm][xytrblse]?|gap(?:-[xy])?|space-[xy]|leading|tracking|font|from|via|to)-\[(.*)\]$/, (m) => RAW.test(m[2]) && `raw value ${m[0]}: use a token (sizes such as w-, h-, max-w- and grid-cols- may stay literal)`],
];

const FILLED = /\bbg-\[var\(--(primary|accent|danger)\)\]/;
const TEXT_INPUT = new Set(['text', 'search', 'password', 'email', 'url', 'number', undefined]);

const problems = [];
const at = (file, line, message) => problems.push(`${relative(process.cwd(), file)}:${line}  ${message}`);

// An opening tag ends at the first '>' outside braces, so arrows in props don't cut it short.
function openingTags(text, tag) {
  const tags = [];
  for (const m of text.matchAll(new RegExp(`<${tag}\\b`, 'g'))) {
    let depth = 0, i = m.index;
    while (++i < text.length && !(text[i] === '>' && depth === 0)) depth += text[i] === '{' ? 1 : text[i] === '}' ? -1 : 0;
    tags.push({ index: m.index, body: text.slice(m.index, i) });
  }
  return tags;
}

for (const file of tsx) {
  const text = readFileSync(file, 'utf8');
  const line = (index) => text.slice(0, index).split('\n').length;
  for (const m of text.matchAll(/"([^"\n]*)"|'([^'\n]*)'|`([^`]*)`/g)) {
    for (const raw of (m[1] ?? m[2] ?? m[3]).split(/\s+/)) {
      const token = raw.replace(/^[^a-z0-9![-]+|[^a-z0-9\])%/-]+$/gi, '');
      const cls = token.replace(/\[[^\]]*\]/g, (b) => b.replace(/:/g, '\u0000')).split(':').pop().replace(/\u0000/g, ':').replace(/^!/, '');
      for (const [pattern, check] of classRules) {
        const c = cls.match(pattern);
        const message = c && check(c);
        if (message) { at(file, line(m.index), message); break; }
      }
    }
  }
  if (!checkElements) continue;
  const raw = (t) => /\bdata-ds-raw=/.test(t.body);
  const filledNames = new Set([...text.matchAll(/\b(\w+)\s*=\s*(['"`])([^'"`]*)\2/g)].filter((m) => FILLED.test(m[3])).map((m) => m[1]));
  const filled = (t) => FILLED.test(t.body) || [...t.body.matchAll(/className=\{(\w+)\}/g)].some((m) => filledNames.has(m[1]));
  for (const t of openingTags(text, 'button')) if (!raw(t) && filled(t)) at(file, line(t.index), 'element <button> with a filled background: use Button from virtual:legos-design-system');
  for (const t of openingTags(text, 'input')) if (!raw(t) && TEXT_INPUT.has(t.body.match(/\btype="([a-z]+)"/)?.[1])) at(file, line(t.index), 'element <input>: use Field, or add data-ds-raw="<reason>"');
  for (const t of openingTags(text, 'textarea')) if (!raw(t)) at(file, line(t.index), 'element <textarea>: use Composer or Field, or add data-ds-raw="<reason>"');
}

const CSS_RULES = [
  [/^font-size$/, (v) => !/^(var\(--type-|inherit|[\d.]+em\b|100%)/.test(v) && 'font-size: use var(--type-<style>-size)'],
  [/^border(-[a-z]+)*-radius$/, (v) => /\d+(\.\d+)?px/.test(v) && !/^(0|999px)$/.test(v) && 'border-radius: use var(--ds-radius-<size>)'],
  [/^(padding|margin|gap|row-gap|column-gap)(-[a-z]+)*$/, (v) => /(^|\s)-?(([2-9]|\d{2,}|\d*\.\d+)px|[\d.]+rem)\b/.test(v) && `spacing: use var(--space-<n>), 0 or 1px`],
  [/^(?!--).*$/, (v) => /#[0-9a-f]{3,8}\b|\b(rgb|rgba|hsl|hsla)\(/i.test(v) && 'colour: use a token var(--...)'],
];
for (const file of css) {
  const text = readFileSync(file, 'utf8').replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, ' '));
  for (const m of text.matchAll(/(?<=[{;]\s*)([a-z-]+)\s*:\s*([^;{}]+)/g)) {
    const [, prop, value] = m;
    for (const [pattern, check] of CSS_RULES) {
      const message = pattern.test(prop) && check(value.trim());
      if (message) { at(file, text.slice(0, m.index).split('\n').length, `${prop}: ${value.trim().replace(/\s+/g, ' ')}  ${message}`); break; }
    }
  }
}

if (problems.length) {
  console.error(problems.join('\n'));
  console.error(`\n${problems.length} design-system violations. Rules: AGENTS.md "UI rules".`);
  process.exit(1);
}
console.log(`design system: ${tsx.length + css.length} files ok`);
