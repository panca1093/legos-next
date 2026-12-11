// Source helpers shared by check-ds.mjs and ui-inventory.mjs.
import { readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

export const walk = (dir) => readdirSync(dir).flatMap((name) => {
  const path = join(dir, name);
  return statSync(path).isDirectory() ? walk(path) : [path];
});

// An opening tag ends at the first '>' outside braces, so arrows in props don't cut it short.
export function openingTags(text, tag) {
  const tags = [];
  for (const m of text.matchAll(new RegExp(`<${tag}\\b`, 'g'))) {
    let depth = 0, i = m.index;
    while (++i < text.length && !(text[i] === '>' && depth === 0)) depth += text[i] === '{' ? 1 : text[i] === '}' ? -1 : 0;
    tags.push({ index: m.index, body: text.slice(m.index, i) });
  }
  return tags;
}
