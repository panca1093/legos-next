import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { it } from 'node:test';
import { isDark, parseTheme, terminalTheme } from './theme.ts';

const css = readFileSync(new URL('../tokens.css', import.meta.url), 'utf8');
const [light, dark] = [/^:root \{([^}]*)\}/m, /^\.dark \{([^}]*)\}/m].map((block) =>
  Object.fromEntries([...css.match(block)![1].matchAll(/--([\w-]+): (#\w+)/g)].map(([, name, value]) => [name, value])));
const brightness = (hex = '') => [1, 3, 5].reduce((sum, at) => sum + Number.parseInt(hex.slice(at, at + 2), 16), 0) / 3;

it('follows the computer until light or dark is chosen', () => {
  assert.equal(parseTheme(null), 'system');
  assert.equal(parseTheme('nonsense'), 'system');
  for (const theme of ['light', 'dark', 'system'] as const) assert.equal(parseTheme(theme), theme);
  assert.deepEqual([isDark('system', true), isDark('system', false)], [true, false]);
  assert.deepEqual([isDark('light', true), isDark('dark', false)], [false, true]);
});

for (const [name, tokens] of [['light', light], ['dark', { ...light, ...dark }]] as const) {
  it(`keeps black dark and white light in the ${name} terminal`, () => {
    const theme = terminalTheme((token) => tokens[token], name === 'dark');
    assert.ok(brightness(theme.black) < 64, `black is ${theme.black}`);
    assert.ok(brightness(theme.white) > 192, `white is ${theme.white}`);
    assert.ok(brightness(theme.blue) < 128, `blue, the ground of a prompt, is ${theme.blue}`);
  });
}
