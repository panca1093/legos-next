// Generates prototype/src/tokens.css and web/src/tokens.css from design/tokens.json (the Legos Studio Design System tokens).
// Run: npm run tokens
import { readFileSync, writeFileSync } from 'node:fs';

const tokens = JSON.parse(readFileSync(new URL('../design/tokens.json', import.meta.url), 'utf8'));
const themes = tokens.color.themes.map((t) => t.id);
const [first, ...others] = themes;

const ref = (v) => {
  const m = /^\{(.+)\}$/.exec(v);
  return m ? `var(--${m[1]})` : v;
};
const valueIn = (value, theme) => (typeof value === 'string' ? (theme === first ? value : undefined) : value[theme]);
const declare = (items, theme) =>
  items
    .map((i) => [i.name, valueIn(i.value, theme)])
    .filter(([, v]) => v !== undefined)
    .map(([n, v]) => `  --${n}: ${ref(v)};`);

const themed = [...tokens.color.tokens, ...(tokens.shadow?.tokens ?? [])];
// Tailwind owns --radius-*, so the design system's radii get their own prefix.
const prefix = { radius: 'ds-radius-' };
const scalars = ['spacing', 'radius', 'size'].flatMap((family) =>
  tokens[family].tokens.map((i) => `  --${prefix[family] ?? ''}${i.name}: ${i.value};`)
);
const fonts = Object.entries(tokens.type.families).map(([k, v]) => `  --font-${k}: ${v};`);
const typeStyles = tokens.type.groups.flatMap((g) =>
  g.styles.flatMap((s) => [
    `  --type-${s.name}-size: ${s.fontSize};`,
    `  --type-${s.name}-line: ${s.lineHeight};`,
    `  --type-${s.name}-weight: ${s.fontWeight};`,
    `  --type-${s.name}-tracking: ${s.letterSpacing ?? 'normal'};`,
  ])
);

const css = [
  '/* Legos Studio: generated from design/tokens.json by scripts/build-tokens.mjs. Do not edit. */',
  `:root {\n${declare(themed, first).join('\n')}\n}`,
  ...others.map((th) => `.${th} {\n${declare(themed, th).join('\n')}\n}`),
  `:root {\n${[...scalars, ...fonts, ...typeStyles].join('\n')}\n}`,
  '',
].join('\n');

for (const out of ['../src/tokens.css', '../../web/src/tokens.css']) writeFileSync(new URL(out, import.meta.url), css);
console.log(`tokens.css written: ${themed.length} themed tokens, ${scalars.length} scalars`);
