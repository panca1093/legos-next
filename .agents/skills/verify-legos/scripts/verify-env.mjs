#!/usr/bin/env node
// Isolated launch / doctor / cleanup harness for verify-legos.
// Usage:
//   node .agents/skills/verify-legos/scripts/verify-env.mjs launch  --run-id <id> [--sample] [--home-intro] [--studio path] [--fakeengine path]
//   node .agents/skills/verify-legos/scripts/verify-env.mjs doctor  --run-id <id>
//   node .agents/skills/verify-legos/scripts/verify-env.mjs cleanup --run-id <id>
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { fill, SCRIPT } from './sample.mjs';

const root = resolve(import.meta.dirname, '../../../..');
const cmd = process.argv[2];
const arg = (name, fallback = '') => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};

const runId = arg('run-id', '');
assert(runId && /^[a-zA-Z0-9._-]+$/.test(runId), 'Provide --run-id with [a-zA-Z0-9._-]+');

const sample = process.argv.includes('--sample');
const stateDir = join(tmpdir(), `legos-verify-${runId}`);
const stateFile = join(stateDir, 'state.json');
const evidenceDir = join(tmpdir(), `legos-verify-evidence-${runId}`);

const freePort = () =>
  new Promise((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => done(port));
    });
  });

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function waitUp(url) {
  for (let i = 0; i < 150; i++) {
    try {
      const res = await fetch(url);
      if (res.ok) return;
    } catch {
      // retry until ready
    }
    await sleep(100);
  }
  throw new Error(`${url} did not become ready within 15s`);
}

function pidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function launch() {
  assert(!existsSync(stateFile), `Run ${runId} already exists at ${stateFile}`);
  const studio = resolve(root, arg('studio', 'server/target/debug/studio'));
  const fakeengine = resolve(root, arg('fakeengine', 'server/target/fakeengine'));
  assert(existsSync(studio), `Missing studio binary: ${studio} (run: cargo build --manifest-path server/Cargo.toml)`);
  assert(existsSync(fakeengine), `Missing fakeengine binary: ${fakeengine} (run: server/scripts/build-fakeengine.sh)`);

  mkdirSync(join(stateDir, 'home'), { recursive: true });
  mkdirSync(join(stateDir, 'bin'), { recursive: true });
  mkdirSync(evidenceDir, { recursive: true });
  symlinkSync(fakeengine, join(stateDir, 'bin/codex-acp'));
  chmodSync(join(stateDir, 'bin'), 0o755);

  const turnsFile = join(stateDir, 'turns.json');
  writeFileSync(
    turnsFile,
    JSON.stringify(sample ? SCRIPT : {
      Rhea: [
        [{ text: 'Ready to help with Payments.' }],
        [{ text: 'Follow-up acknowledged on the warm session.' }],
      ],
    }),
  );

  const env = {
    ...process.env,
    HOME: join(stateDir, 'home'),
    PATH: `${join(stateDir, 'bin')}:/usr/bin:/bin`,
    LEGOS_FAKE_SCRIPT: turnsFile,
    NO_PROXY: '127.0.0.1,localhost',
    no_proxy: '127.0.0.1,localhost',
  };

  const [daemonPort, webPort] = [await freePort(), await freePort()];
  const initOut = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
  const match = initOut.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/);
  assert(match, `Could not parse pairing code from studio init output:\n${initOut}`);
  const code = match[1];

  const daemonProc = spawn(studio, ['serve'], { env, stdio: 'ignore', detached: true });
  daemonProc.unref();

  const webProc = spawn(
    join(root, 'web/node_modules/.bin/vite'),
    ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'],
    { cwd: join(root, 'web'), env: process.env, stdio: 'ignore', detached: true },
  );
  webProc.unref();

  const daemonUrl = `http://127.0.0.1:${daemonPort}`;
  const webUrl = `http://127.0.0.1:${webPort}`;

  const state = {
    run_id: runId,
    state_dir: stateDir,
    evidence_dir: evidenceDir,
    daemon_url: daemonUrl,
    web_url: webUrl,
    pids: { daemon: daemonProc.pid, web: webProc.pid },
    token: '',
    space_id: '',
    agent_id: '',
  };
  writeFileSync(stateFile, JSON.stringify(state, null, 2));

  try {
    await Promise.all([waitUp(`${daemonUrl}/api/v1/health`), waitUp(`${webUrl}/`)]);

    const call = (path, method = 'GET', body, headers) => fetch(`${daemonUrl}/api/v1${path}`, {
      method,
      body: body ? JSON.stringify(body) : undefined,
      headers: {
        'content-type': 'application/json',
        'idempotency-key': randomUUID(),
        ...(state.token ? { authorization: `Bearer ${state.token}` } : {}),
        ...headers,
      },
    });
    const api = async (path, method = 'GET', body) => {
      const res = await call(path, method, body);
      const data = await res.json().catch(() => null);
      assert(res.ok, `${method} ${path} failed (${res.status}): ${JSON.stringify(data)}`);
      return data;
    };

    const paired = await api('/pair', 'POST', { code, device_name: `verify-${runId}`, platform: 'macos' });
    state.token = paired.token;
    const space = await api('/spaces', 'POST', { name: 'Payments' });
    state.space_id = space.id;
    const lead = await api('/agents', 'POST', {
      name: 'Rhea',
      role: 'Lead',
      engine_id: 'eng_codex',
      can_lead: true,
      space_ids: [state.space_id],
    });
    state.agent_id = lead.id;
    // The probe writes the first chat message, which suppresses Home's intro card.
    if (process.argv.includes('--home-intro')) await api('/home', 'GET');
    await api('/engines/eng_codex/test', 'POST', { agent_id: state.agent_id, space_id: state.space_id });

    if (sample) {
      await fill({ api, call, state, dir: stateDir });
      // To look around in an own browser; works once, within ten minutes.
      state.pairing_code = (await api('/pairing-codes', 'POST')).code;
    }
    writeFileSync(stateFile, JSON.stringify(state, null, 2));
    console.log(JSON.stringify(state, null, 2));
  } catch (err) {
    await cleanup();
    throw err;
  }
}

async function doctor() {
  assert(existsSync(stateFile), `No active run found at ${stateFile}`);
  const state = JSON.parse(readFileSync(stateFile, 'utf8'));
  const checks = {
    daemon_pid_alive: pidAlive(state.pids.daemon),
    web_pid_alive: pidAlive(state.pids.web),
    daemon_health: false,
    web_ok: false,
    seeded_space_present: false,
  };
  try {
    checks.daemon_health = (await fetch(`${state.daemon_url}/api/v1/health`)).ok;
  } catch {
    checks.daemon_health = false;
  }
  try {
    checks.web_ok = (await fetch(`${state.web_url}/`)).ok;
  } catch {
    checks.web_ok = false;
  }
  try {
    const res = await fetch(`${state.daemon_url}/api/v1/spaces`, {
      headers: { authorization: `Bearer ${state.token}` },
    });
    if (res.ok) {
      const body = await res.json();
      const items = Array.isArray(body) ? body : body.items ?? [];
      checks.seeded_space_present = items.some((s) => s.id === state.space_id && s.name === 'Payments');
    }
  } catch {
    checks.seeded_space_present = false;
  }

  const ok = Object.values(checks).every(Boolean);
  console.log(JSON.stringify({ run_id: runId, ok, daemon_url: state.daemon_url, web_url: state.web_url, checks }, null, 2));
  if (!ok) process.exit(1);
}

async function cleanup() {
  if (existsSync(stateFile)) {
    const state = JSON.parse(readFileSync(stateFile, 'utf8'));
    for (const pid of Object.values(state.pids ?? {})) {
      if (typeof pid === 'number' && pid > 0 && pidAlive(pid)) {
        try {
          process.kill(-pid, 'SIGTERM');
        } catch {
          try {
            process.kill(pid, 'SIGTERM');
          } catch {
            // already exited
          }
        }
      }
    }
    await sleep(300);
    for (const pid of Object.values(state.pids ?? {})) {
      if (typeof pid === 'number' && pid > 0 && pidAlive(pid)) {
        try {
          process.kill(-pid, 'SIGKILL');
        } catch {
          try {
            process.kill(pid, 'SIGKILL');
          } catch {
            // already exited
          }
        }
      }
    }
  }
  if (existsSync(stateDir)) {
    rmSync(stateDir, { recursive: true, force: true });
  }
  console.log(JSON.stringify({ run_id: runId, cleaned_state_dir: stateDir, preserved_evidence_dir: evidenceDir }, null, 2));
}

if (cmd === 'launch') await launch();
else if (cmd === 'doctor') await doctor();
else if (cmd === 'cleanup') await cleanup();
else {
  console.error('Usage: verify-env.mjs <launch|doctor|cleanup> --run-id <id>');
  process.exit(2);
}
