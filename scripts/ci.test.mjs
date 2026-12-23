import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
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

test('the trial app build on a Mac keeps nothing and never touches dist/', () => {
  const app = read('scripts/check.sh').match(/\napp_mac\(\) \{\n([\s\S]*?)\n\}/)?.[1] ?? '';
  assert.match(app, /LEGOS_APP_OUT="\$out"/);
  assert.match(app, /trap .*rm -rf/);
  assert.match(read('scripts/build-app.sh'), /OUT=\$\{LEGOS_APP_OUT:-\$ROOT\/dist\}/);
});

// Runs the real script with fake system commands, so every system can be tested on any system.
function trialBuildOn(system, machine) {
  const dir = mkdtempSync(join(tmpdir(), 'check-'));
  const fake = (name, body) => writeFileSync(join(dir, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  fake('uname', `[ "$1" = -m ] && echo ${machine} || echo ${system}`);
  fake('rustc', 'echo "host: fake-host"');
  for (const name of ['cargo', 'npm']) fake(name, `echo "${name} $*"`);
  mkdirSync(join(dir, 'target/debug'), { recursive: true });
  writeFileSync(join(dir, 'target/debug/studio'), '');
  const env = { ...process.env, PATH: `${dir}:${process.env.PATH}`, CARGO_TARGET_DIR: join(dir, 'target') };
  const result = spawnSync(fileURLToPath(new URL('./check.sh', import.meta.url)), ['app'], { env, encoding: 'utf8' });
  rmSync(dir, { recursive: true });
  return result;
}

const systems = [
  { name: 'Linux compiles the app window, without an installer', system: 'Linux', machine: 'x86_64', says: /npm .*tauri -- build --debug --no-bundle/ },
  { name: 'Windows is skipped', system: 'MINGW64_NT-10.0', machine: 'x86_64', says: /skipped/ },
  { name: 'an Intel Mac is skipped', system: 'Darwin', machine: 'x86_64', says: /skipped/ },
];

for (const { name, system, machine, says } of systems) {
  test(`trial app build: ${name}`, () => {
    const { status, stdout, stderr } = trialBuildOn(system, machine);
    assert.equal(status, 0, stderr);
    assert.match(stdout, says);
    assert.ok(!existsSync(new URL('../src-tauri/binaries/studio-fake-host', import.meta.url)), 'left the sidecar behind');
  });
}
