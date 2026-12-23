import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { scope } from './ci-scope.mjs';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');

const cases = [
  { name: 'only documents', files: ['README.md', 'docs/wiki/index.md', '.agents/refs/tdd.md'], server: false, web: false, app: false },
  { name: 'spikes', files: ['spikes/storage/go.sum'], server: false, web: false, app: false },
  { name: 'the design system, which the app is built from', files: ['design/system/components/bundle.js'], server: false, web: true, app: false },
  { name: 'only server code', files: ['daemon/src/chat.rs'], server: true, web: false, app: false },
  { name: 'only app code', files: ['web/src/App.tsx', 'prototype/src/App.tsx'], server: false, web: true, app: false },
  { name: 'documents next to server code', files: ['README.md', 'daemon/Cargo.lock'], server: true, web: false, app: false },
  { name: 'the contract touches both', files: ['api/openapi.yaml'], server: true, web: true, app: false },
  { name: 'the checks themselves', files: ['.github/workflows/ci.yml'], server: true, web: true, app: false },
  { name: 'a script', files: ['scripts/check-ds.mjs'], server: true, web: true, app: false },
  { name: 'an unknown place', files: ['new-folder/file.txt'], server: true, web: true, app: false },
  { name: 'nothing listed', files: [], server: true, web: true, app: false },
  { name: 'the Mac window', files: ['src-tauri/src/lib.rs'], server: false, web: true, app: true },
  { name: 'packages of the app, with its Tauri plugins', files: ['web/package-lock.json'], server: false, web: true, app: true },
  { name: 'the app build script', files: ['scripts/build-app.sh'], server: true, web: true, app: true },
  { name: 'the release workflow', files: ['.github/workflows/release.yml'], server: true, web: true, app: true },
];

for (const { name, files, ...want } of cases) {
  test(`scope: ${name}`, () => assert.deepEqual(scope(files), want));
}

test('pull requests and main never ask for macOS', () => {
  assert.doesNotMatch(read('.github/workflows/ci.yml'), /macos/);
});

test('app builds never start from a pull request', () => {
  assert.doesNotMatch(read('.github/workflows/release.yml'), /pull_request/);
});

test('a release tests on macOS before it builds the app', () => {
  const release = read('.github/workflows/release.yml');
  assert.match(release, /\n {2}test-macos:\n[\s\S]*?scripts\/check\.sh server/);
  assert.match(release, /\n {2}app:\n(?: {4}.*\n)*? {4}needs: .*test-macos/);
});

test('GitHub runs the same script as the Mac', () => {
  assert.ok(existsSync(new URL('./check.sh', import.meta.url)), 'scripts/check.sh is missing');
  const ci = read('.github/workflows/ci.yml');
  assert.match(ci, /scripts\/check\.sh server/);
  assert.match(ci, /scripts\/check\.sh web/);
  assert.doesNotMatch(ci, /run: (cargo|npm run)/);
});

test('one final check decides, and runs even when a part failed', () => {
  assert.match(read('.github/workflows/ci.yml'), /\n {2}ci:\n(?: {4}.*\n)*? {4}if: always\(\)/);
});

test('the trial app build keeps nothing and never touches dist/', () => {
  const app = read('scripts/check.sh').match(/\napp\(\) \{\n([\s\S]*?)\n\}/)?.[1] ?? '';
  assert.match(app, /LEGOS_APP_OUT="\$out"/);
  assert.match(app, /trap .*rm -rf/);
  assert.match(read('scripts/build-app.sh'), /OUT=\$\{LEGOS_APP_OUT:-\$ROOT\/dist\}/);
});
