import assert from 'node:assert/strict';
import { it } from 'node:test';
import { contentOf, isPicture, TEXT_LIMIT } from './files.ts';

it('M-C20: says what of a file can be shown', async () => {
  const cases: [string, string | undefined, boolean, string | undefined][] = [
    ['shot.PNG', 'file', true, undefined], ['a.webp', undefined, true, undefined], ['notes.md', 'file', false, 'hi'],
    ['page.html', 'file', false, 'hi'], ['draw.svg', 'file', false, undefined], ['bill.pdf', 'file', false, undefined], ['photos.png', 'folder', false, undefined],
  ];
  for (const [name, kind, picture, text] of cases) {
    assert.equal(isPicture(name, kind), picture, name);
    if (kind !== 'folder') assert.equal((await contentOf(name, new Blob(['hi']))).text, text, name);
  }
});

it('M-C20: shows only the first part of a long text', async () => {
  const long = await contentOf('big.log', new Blob(['x'.repeat(TEXT_LIMIT + 1)]));
  assert.deepEqual([long.text?.length, long.cut], [TEXT_LIMIT, true]);
  assert.equal((await contentOf('big.log', new Blob(['x']))).cut, false);
});
