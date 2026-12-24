import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { locateFile, parseFileLink } from './fileLinks.ts';

describe('parseFileLink', () => {
  it('reads the path and lines in the forms agents write', () => {
    assert.deepEqual(parseFileLink('file:///w/a/config.uat.yaml#L10-L35'), { path: '/w/a/config.uat.yaml', line: 10, range: ':10-35' });
    assert.deepEqual(parseFileLink('/w/a/main.go:42'), { path: '/w/a/main.go', line: 42, range: ':42' });
    assert.deepEqual(parseFileLink('/w/a/main.go:42:7'), { path: '/w/a/main.go', line: 42, range: ':42' });
    assert.deepEqual(parseFileLink('/w/a/main.go:4-9'), { path: '/w/a/main.go', line: 4, range: ':4-9' });
    assert.deepEqual(parseFileLink('file:///w/my%20file.md'), { path: '/w/my file.md', line: undefined, range: '' });
    assert.equal(parseFileLink('/w/100%.md')?.path, '/w/100%.md');
    assert.deepEqual(parseFileLink('/w/app/(auth)/page.tsx:3'), { path: '/w/app/(auth)/page.tsx', line: 3, range: ':3' });
  });
  it('drops a heading but keeps a # in the name', () => {
    for (const href of ['file:///w/README.md#setup', '/w/README.md#setup']) assert.deepEqual(parseFileLink(href), { path: '/w/README.md', line: undefined, range: '' });
    assert.equal(parseFileLink('/w/a#b.md')?.path, '/w/a#b.md');
    assert.equal(parseFileLink('file:///w/a%23b.md#L2')?.path, '/w/a#b.md');
  });
  it('rejects what is not a file on this machine', () => {
    for (const href of ['https://example.com/a', '//host/a', 'file://host/a', '/w/../etc/passwd', '/w/folder/', 'src/a.ts']) assert.equal(parseFileLink(href), undefined, href);
  });
});

describe('locateFile', () => {
  const roots = [{ id: 'main', path: '/repo' }, { id: 'tree', path: '/repo/.trees/one' }, { id: 'gone' }];
  it('picks the deepest folder and returns the path inside it', () => {
    assert.deepEqual(locateFile('/repo/src/a.ts', roots), { root: roots[0], path: 'src/a.ts' });
    assert.deepEqual(locateFile('/repo/.trees/one/src/a.ts', roots), { root: roots[1], path: 'src/a.ts' });
    assert.equal(locateFile('/repository/a.ts', roots), undefined);
  });
});
