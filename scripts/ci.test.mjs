import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { scope } from './ci-scope.mjs';
import { FAULTS } from './planted-faults.mjs';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');

const cases = [
  { name: 'only documents', files: ['README.md', 'docs/wiki/index.md', '.agents/refs/tdd.md'], server: false, web: false, app: false },
  { name: 'the design system, which the app is built from', files: ['docs/design-system/components/bundle.js'], server: false, web: true, app: false },
  { name: 'only server code', files: ['server/crates/studio/src/chat.rs'], server: true, web: false, app: false },
  { name: 'only app code', files: ['web/src/App.tsx'], server: false, web: true, app: false },
  { name: 'documents next to server code', files: ['README.md', 'server/Cargo.lock'], server: true, web: false, app: false },
  { name: 'the contract touches both', files: ['api/openapi.yaml'], server: true, web: true, app: false },
  { name: 'the checks themselves', files: ['.github/workflows/ci.yml'], server: true, web: true, app: false },
  { name: 'a script', files: ['scripts/check-ds.mjs'], server: true, web: true, app: false },
  { name: 'the sample data and its server start', files: ['.agents/skills/verify-legos/scripts/sample.mjs'], server: true, web: true, app: false },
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
  assert.match(ci, /scripts\/check\.sh docs/);
  assert.doesNotMatch(ci, /run: (cargo|npm run)/);
});

test('one final check decides, and is red when any part failed or was cancelled', () => {
  const job = read('.github/workflows/ci.yml').split(/\n {2}ci:\n/)[1];
  assert.match(job, /needs: \[scope, server, web, docs, journeys\]\n {4}if: always\(\)/);
  assert.match(job, /if: contains\(needs\.\*\.result, 'failure'\) \|\| contains\(needs\.\*\.result, 'cancelled'\)\n {8}run: exit 1/);
});

test('the documents are checked on every change', () => {
  const job = read('.github/workflows/ci.yml').split(/\n {2}docs:\n/)[1].split(/\n {2}(?=\S)/)[0];
  assert.doesNotMatch(job, /^ {4}(needs|if):/m);
  assert.match(job, /run: scripts\/check\.sh docs$/m);
});

test('a broken scope rule fails instead of choosing nothing', () => {
  // Only `shell: bash` makes GitHub stop when a command before the pipe fails.
  assert.match(read('.github/workflows/ci.yml'), /- id: scope\n {8}shell: bash\n/);
});

test('scope also answers through a linked folder', () => {
  const dir = mkdtempSync(join(tmpdir(), 'scope-'));
  symlinkSync(fileURLToPath(new URL('.', import.meta.url)), join(dir, 'link'));
  const { stdout } = spawnSync(process.execPath, [join(dir, 'link/ci-scope.mjs')], { input: 'README.md\n', encoding: 'utf8' });
  rmSync(dir, { recursive: true });
  assert.equal(stdout, 'server=false\nweb=false\napp=false\n');
});

// A small copy of the repo with fake commands, so every system can be tested on any system.
function sandbox({ system = 'Linux', machine = 'x86_64', commands = {} } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'check-'));
  const path = (name) => join(dir, name);
  const put = (name, text, mode) => {
    mkdirSync(dirname(path(name)), { recursive: true });
    writeFileSync(path(name), text, { mode });
  };
  const script = (name, body) => put(name, `#!/bin/sh\n${body}\n`, 0o755);
  mkdirSync(path('scripts'));
  copyFileSync(new URL('./check.sh', import.meta.url), path('scripts/check.sh'));
  const defaults = {
    uname: `[ "$1" = -m ] && echo ${machine} || echo ${system}`,
    rustc: 'echo "host: fake-host"',
    cargo: 'echo "cargo $*"',
    npm: 'echo "npm $*"',
    node: 'echo 1.2.3',
    hdiutil: 'true',
  };
  for (const [name, body] of Object.entries({ ...defaults, ...commands })) script(`bin/${name}`, body);
  script('server/scripts/build-fakeengine.sh', 'true');
  script('scripts/install.test.sh', 'true');
  // Stands in for the real app build: leaves an app and a .dmg where the real one does.
  script('scripts/build-app.sh', `app="$CARGO_TARGET_DIR/debug/bundle/macos/Legos Studio.app/Contents/MacOS"
mkdir -p "$app" "\${LEGOS_APP_OUT:-dist}" src-tauri/binaries
printf '#!/bin/sh\\necho studio 1.2.3\\n' > "$app/studio"
chmod +x "$app/studio"
echo new > src-tauri/binaries/studio-aarch64-apple-darwin
echo new > "\${LEGOS_APP_OUT:-dist}/legos-studio-aarch64-apple-darwin.dmg"`);
  put('target/debug/studio', 'new');
  put('dist/marker', 'old');
  for (const project of ['web']) {
    put(`${project}/package.json`, '{}');
    put(`${project}/package-lock.json`, '{}');
    put(`${project}/node_modules/.package-lock.json`, '{}');
    utimesSync(path(`${project}/package.json`), 1, 1);
    utimesSync(path(`${project}/package-lock.json`), 1, 1);
  }
  const env = { ...process.env, PATH: `${path('bin')}:${process.env.PATH}`, CARGO_TARGET_DIR: path('target') };
  return { path, put, env, remove: () => rmSync(dir, { recursive: true }) };
}

const systems = [
  { name: 'Mac with Apple Silicon', system: 'Darwin', machine: 'arm64', sidecar: 'studio-aarch64-apple-darwin', says: /trial app build 1\.2\.3: ok/ },
  { name: 'Linux, without an installer', system: 'Linux', machine: 'x86_64', sidecar: 'studio-fake-host', says: /npm .*tauri -- build --debug --no-bundle/ },
  { name: 'Windows is skipped', system: 'MINGW64_NT-10.0', machine: 'x86_64', sidecar: 'studio-fake-host', says: /skipped/ },
  { name: 'Intel Mac is skipped', system: 'Darwin', machine: 'x86_64', sidecar: 'studio-fake-host', says: /skipped/ },
];

for (const { name, system, machine, sidecar, says } of systems) {
  for (const existing of [true, false]) {
    test(`trial app build: ${name}, ${existing ? 'keeps an own' : 'leaves no'} server binary`, () => {
      const box = sandbox({ system, machine });
      const binary = `src-tauri/binaries/${sidecar}`;
      if (existing) box.put(binary, 'old');
      const { status, stdout, stderr } = spawnSync(box.path('scripts/check.sh'), ['app'], { env: box.env, encoding: 'utf8' });
      const left = {
        binary: existsSync(box.path(binary)) && readFileSync(box.path(binary), 'utf8'),
        app: existsSync(box.path('target/debug/bundle/macos/Legos Studio.app')),
        installer: existsSync(box.path('dist/legos-studio-aarch64-apple-darwin.dmg')),
      };
      box.remove();
      assert.equal(status, 0, stderr);
      assert.match(stdout, says);
      assert.deepEqual(left, { binary: existing && 'old', app: false, installer: false });
    });
  }
}

test('both parts run from any folder', () => {
  const box = sandbox();
  const { status, stdout, stderr } = spawnSync('../scripts/check.sh', { cwd: box.path('web'), env: box.env, encoding: 'utf8' });
  box.remove();
  assert.equal(status, 0, stderr);
  assert.match(stdout, /server and web: ok/);
});

const parts = [
  { name: 'the documents alone', args: ['docs'], fails: false, status: 0, says: /^node scripts\/check-docs\.mjs\n$/ },
  { name: 'everything includes the documents', args: [], fails: false, status: 0, says: /node scripts\/check-docs\.mjs/ },
  { name: 'broken documents turn everything red', args: [], fails: true, status: 1, says: /failed: docs/ },
];

for (const { name, args, fails, status, says } of parts) {
  test(`check.sh: ${name}`, () => {
    const node = `echo "node $*"${fails ? '; case "$*" in *check-docs.mjs) exit 1 ;; esac' : ''}`;
    const box = sandbox({ commands: { node } });
    const run = spawnSync(box.path('scripts/check.sh'), args, { env: box.env, encoding: 'utf8' });
    box.remove();
    assert.equal(run.status, status, run.stderr);
    assert.match(run.stdout + run.stderr, says);
  });
}

const packages = [
  { name: 'nothing changed', changed: [], installs: false },
  { name: 'the lock file changed', changed: ['web/package-lock.json'], installs: true },
  { name: 'package.json changed without the lock file', changed: ['web/package.json'], installs: true },
];

for (const { name, changed, installs } of packages) {
  test(`packages: ${name}`, () => {
    const box = sandbox();
    const later = Date.now() / 1000 + 60;
    for (const file of changed) utimesSync(box.path(file), later, later);
    const { stdout } = spawnSync(box.path('scripts/check.sh'), ['web'], { env: box.env, encoding: 'utf8' });
    box.remove();
    assert.equal(/npm ci --prefix web/.test(stdout), installs);
  });
}

// Presses Ctrl-C once all named fake commands run, and returns which of them are still alive.
async function interrupt(box, args, names) {
  const run = spawn(box.path('scripts/check.sh'), args, { env: box.env, detached: true, stdio: 'ignore' });
  const ended = new Promise((done) => run.on('exit', done));
  const pid = (name) => existsSync(box.path(`target/${name}`)) && Number(readFileSync(box.path(`target/${name}`), 'utf8'));
  for (let i = 0; i < 100 && !names.every(pid); i++) await sleep(50);
  const started = names.map(pid);
  process.kill(-run.pid, 'SIGINT');
  await ended;
  await sleep(200);
  const alive = started.filter((id) => { try { return process.kill(id, 0); } catch { return false; } });
  for (const id of alive) process.kill(id);
  assert.ok(started.every(Boolean), 'every command started');
  return alive;
}

const wait = (name) => `echo $$ > "$CARGO_TARGET_DIR/${name}"; exec sleep 30`;

test('Ctrl-C stops both parts', async () => {
  const box = sandbox({ commands: { cargo: wait('cargo'), node: wait('node') } });
  const alive = await interrupt(box, [], ['cargo', 'node']);
  box.remove();
  assert.deepEqual(alive, []);
});

test('Ctrl-C during a trial app build keeps an own server binary', async () => {
  const box = sandbox({ commands: { npm: wait('npm') } });
  box.put('src-tauri/binaries/studio-fake-host', 'old');
  const alive = await interrupt(box, ['app'], ['npm']);
  const binary = readFileSync(box.path('src-tauri/binaries/studio-fake-host'), 'utf8');
  box.remove();
  assert.deepEqual({ alive, binary }, { alive: [], binary: 'old' });
});

test('the journeys run on a pull request too', () => {
  const job = read('.github/workflows/ci.yml').split('\n  journeys:\n')[1].split('\n    steps:')[0];
  assert.match(job, /if: needs\.scope\.outputs\.server == 'true' \|\| needs\.scope\.outputs\.web == 'true'\n/);
  assert.doesNotMatch(job, /event_name/);
});

test('the installer is checked with the server', () => {
  const box = sandbox();
  box.put('scripts/install.test.sh', 'echo the installer check ran');
  const { status, stdout, stderr } = spawnSync(box.path('scripts/check.sh'), ['server'], { env: box.env, encoding: 'utf8' });
  box.remove();
  assert.equal(status, 0, stderr);
  assert.match(stdout, /the installer check ran/);
});

const journeys = readdirSync(new URL('../web/journeys/', import.meta.url));

test('the journeys never replace an answer of the server', () => {
  for (const file of journeys) assert.doesNotMatch(read(`web/journeys/${file}`), /\.route\w*\(|\.fulfill\(/, file);
});

test('every journey has at least three planted faults, and their places in the code still exist', () => {
  for (const name of journeys.filter((file) => file.endsWith('.journey.ts')).map((file) => file.split('.')[0])) {
    const faults = FAULTS.filter((fault) => fault.journey === name);
    assert.ok(faults.filter((fault) => fault.file).length >= 3, name);
    for (const { what, file, find } of faults) assert.equal(read(file).split(find).length, 2, what);
  }
});

test('check.sh runs every script test on disk and no deleted ones', () => {
  const web = read('scripts/check.sh').split('\nweb() {\n')[1].split('\n}\n')[0];
  const line = web.match(/^\s*node --test\s+(.+)$/m);
  assert.ok(line, 'web() runs node --test');
  const listed = line[1].trim().split(/\s+/).sort();
  const onDisk = readdirSync(new URL('.', import.meta.url))
    .filter((file) => file.endsWith('.test.mjs'))
    .map((file) => `scripts/${file}`)
    .sort();
  assert.deepEqual(listed, onDisk);
});
