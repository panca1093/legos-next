#!/usr/bin/env node
// G4 first-teammate UI verification: fresh isolated daemon, fakeengine engines, fake login CLIs, no real tokens.
// Usage: node e2e/g4-ui.mjs --studio server/target/debug/studio --fakeengine server/target/fakeengine [--shots dir] [--reuse] [--proto-url http://127.0.0.1:PORT]
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer as createHttpServer } from 'node:http';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'server/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'server/target/fakeengine'));
const shots = resolve(arg('shots', '/tmp/legos-shots'));
const protoUrl = arg('proto-url', '');
mkdirSync(shots, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pass = (text) => console.log(`PASS ${text}`);
const script = (dir, name, body) => { const p = join(dir, name); writeFileSync(p, body); chmodSync(p, 0o755); return p; };

async function waitUrl(url) {
  for (let i = 0; ; i++) {
    try { if ((await fetch(url)).ok) return; } catch { /* starting */ }
    assert(i < 150, `${url} did not start`);
    await sleep(100);
  }
}

async function shotBoth(page, name) {
  for (const mode of ['light', 'dark']) {
    await page.evaluate((m) => {
      document.documentElement.classList.toggle('dark', m === 'dark');
      localStorage.setItem('legos.theme', m);
    }, mode);
    await sleep(300);
    await page.screenshot({ path: join(shots, `${name}-${mode}.png`) });
  }
  await page.evaluate(() => { document.documentElement.classList.remove('dark'); localStorage.setItem('legos.theme', 'light'); });
  await sleep(200);
}

// The login CLIs mirror server/crates/studio/src/tests/login.rs: state files decide status, codex waits for an approve file.
const LOGIN_CLI = (n) => `#!/bin/sh
d=$(dirname "$0"); n=${n}
st=$(cat "$d/$n.state" 2>/dev/null || echo out)
case "$*" in
  "auth status"|"login status"|"login --status")
    case $st in
      in) echo '{"loggedIn":true,"email":"t@x.dev"}'; exit 0;;
    esac
    echo '{"loggedIn":false}'; exit 1;;
esac
case $n in
  claude)
    [ "$BROWSER" = true ] || open https://claude.com/cai/oauth/authorize
    printf 'Open https://claude.ai/oauth/authorize?code=true&x=1\\n'
    printf 'Paste code> '; read c
    [ "$c" = good ] && { echo in > "$d/$n.state"; exit 0; }
    exit 1;;
  codex)
    if [ "$*" = login ]; then
      [ "$BROWSER" = true ] || open https://auth.openai.com/oauth/authorize
      echo https://auth.openai.com/oauth/authorize
    else
      [ "$*" = "login --device-auth" ] || exit 1
      echo "Visit https://auth.openai.com/codex/device"; echo "Code: ABCD-12345"
    fi
    i=0; while [ ! -f "$d/codex.approve" ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done
    [ -f "$d/codex.approve" ] && { rm "$d/codex.approve"; echo in > "$d/$n.state"; exit 0; }
    exit 1;;
  agy)
    echo "Open https://accounts.google.com/o/oauth2/auth?x=1"; sleep 30;;
esac
`;

const dir = mkdtempSync(join(tmpdir(), 'legos-g4-ui-'));
const home = join(dir, 'home');
const bin = join(dir, 'bin');
mkdirSync(home); mkdirSync(bin);
symlinkSync(fakeengine, join(bin, 'codex-acp'));
symlinkSync(fakeengine, join(bin, 'claude-agent-acp'));
script(bin, 'gh', '#!/bin/sh\necho "Logged in to github.com"\nexit 0\n');
for (const name of ['open', 'xdg-open']) script(bin, name, `#!/bin/sh\necho "$*" >> "${join(dir, 'opened.log')}"\n`);
script(bin, 'claude', LOGIN_CLI('claude'));
script(bin, 'codex', LOGIN_CLI('codex'));
// agy fails ACP initialize until agy.ok exists, so Antigravity gives the failure and Try again path.
script(bin, 'agy', `#!/bin/sh
d=$(dirname "$0")
case "$*" in
  "login --status") [ -f "$d/agy.approve" ] && exit 0; exit 1;;
  login)
    open https://accounts.google.com/o/oauth2/auth
    echo https://accounts.google.com/o/oauth2/auth
    while [ ! -f "$d/agy.approve" ]; do sleep 0.1; done
    exit 0;;
esac
[ -f "$d/agy.ok" ] && exec "${fakeengine}" "$@"
exit 1
`);
const wave = [
  ['gemini', 'Gemini CLI', '--acp', '--skip-trust', 'accounts.google.com'],
  ['kimi', 'Kimi Code', 'acp', 'login --region global', 'www.kimi.ai'],
  ['copilot', 'GitHub Copilot', '--acp --stdio', 'login --device-code', 'github.com'],
  ['opencode', 'OpenCode', 'acp', 'auth login openai --method chatgpt-headless --standalone', 'auth.openai.com'],
];
for (const [key, , acp, login, host] of wave) {
  script(bin, key, `#!/bin/sh
d=$(dirname "$0")
case "$*" in
  "${acp}")
    if [ -f "$d/${key}.ok" ] || [ "${key}" = opencode ]; then exec "${fakeengine}"; fi
    read -r init
    echo '{"jsonrpc":"2.0","id":"1","result":{"protocolVersion":1}}'
    read -r session || exit 0
    echo '{"jsonrpc":"2.0","id":"2","error":{"code":-32000,"message":"Authentication required"}}';;
  "auth list --format json --standalone")
    if [ -f "$d/${key}.ok" ]; then echo '[{"connections":[{"type":"oauth"}]}]'; else echo '[]'; fi;;
  "${login}")
    if [ "${key}" = gemini ]; then
      [ "$NO_BROWSER" = true ] || exit 1
      echo '1. Sign in with Google'; read -r choice
      echo "https://${host}/auth"; read -r code
      [ "$code" = good ] || exit 1
    else
      echo "Visit https://${host}/device and enter ABCD-1234"
      while [ ! -f "$d/${key}.approve" ]; do sleep 0.1; done
    fi
    touch "$d/${key}.ok";;
  *) exit 1;;
esac
`);
}
script(bin, 'pi-acp', `#!/bin/sh
[ -f "$(dirname "$0")/pi.ok" ] && exec "${fakeengine}"
read -r init
echo '{"jsonrpc":"2.0","id":"1","result":{"protocolVersion":1}}'
read -r session || exit 0
echo '{"jsonrpc":"2.0","id":"2","error":{"code":-32000,"message":"Authentication required"}}'
`);
writeFileSync(join(bin, 'claude.state'), 'in');
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ 'Claude Code': [[{ text: 'ok' }]], Codex: [[{ text: 'ok' }]] }));

const probePort = await freePort();
const probeServer = createHttpServer((req, res) => {
  const anthropic = req.headers['x-api-key'];
  const gemini = req.headers['x-goog-api-key'];
  const auth = req.headers.authorization;
  const ok = anthropic === 'sk-ant-e2e-good-001' || gemini === 'AIzaE2eGood002' || auth === 'Bearer sk-openai-e2e-good-003';
  res.writeHead(ok ? 200 : 401, { 'content-type': 'application/json' });
  res.end(ok ? '{"data":[]}' : '{"error":{"message":"invalid key"}}');
});
await new Promise((done) => probeServer.listen(probePort, '127.0.0.1', done));

const env = {
  ...process.env,
  SHELL: '/usr/bin/false', DISPLAY: ':0', BROWSER: '',
  HOME: home,
  PATH: `${bin}:/usr/bin:/bin`,
  STUDIO_TEST_KEYRING_FILE: join(dir, 'fake-keyring.json'),
  STUDIO_TEST_ANTHROPIC_URL: `http://127.0.0.1:${probePort}/v1/models`,
  STUDIO_TEST_GEMINI_URL: `http://127.0.0.1:${probePort}/v1beta/models`,
  STUDIO_TEST_OPENAI_URL: `http://127.0.0.1:${probePort}/v1/models`,
  LEGOS_FAKE_SCRIPT: join(dir, 'turns.json'),
  LEGOS_FAKE_MODELS_CLAUDE_AGENT_ACP: JSON.stringify([{ id: 'sonnet', name: 'Sonnet' }, { id: 'opus', name: 'Opus' }]),
  LEGOS_FAKE_MODELS_CODEX_ACP: JSON.stringify([{ id: 'gpt-fast', name: 'GPT Fast' }, { id: 'gpt-deep', name: 'GPT Deep' }]),
};
const daemonPort = await freePort();
const webPort = await freePort();
const init = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' });
const pairCode = init.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const procs = [
  spawn(studio, ['serve'], { env, stdio: 'ignore' }),
  spawn(join(root, 'web/node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--bypass-lock', '--host', '127.0.0.1'], { cwd: join(root, 'web'), stdio: 'ignore' }),
];
const cleanup = () => {
  try { probeServer.close(); } catch { /* already closed */ }
  procs.forEach((p) => { try { p.kill(); } catch { /* already dead */ } });
};
process.on('exit', cleanup);
await waitUrl(`http://127.0.0.1:${daemonPort}/api/v1/health`);
await waitUrl(`http://127.0.0.1:${webPort}/`);

const browser = await chromium.launch({ channel: 'chrome', headless: true });
let failed = false;
try {
  for (const missingReads of [0, 1, 2]) {
    const desktop = await browser.newPage();
    await desktop.addInitScript((failures) => {
      window.isTauri = true;
      let pairing = null;
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
        transformCallback: () => 1,
        invoke: async (cmd, args) => {
          if (cmd === 'save_pairing') pairing = args.value;
          if (cmd === 'load_pairing') return pairing;
          if (cmd !== 'read_local_token') return null;
          if (failures-- > 0) throw new Error('Missing token');
          return 'fixture';
        },
      };
    }, missingReads);
    await desktop.route('http://127.0.0.1:7420/**', async (route) => {
      const path = new URL(route.request().url()).pathname;
      const json = path.endsWith('/pair/local') ? { token: 'fixture', device: { id: 'test' } } : { items: [] };
      await route.fulfill({ json });
    });
    await desktop.routeWebSocket(/127\.0\.0\.1:7420/, () => {});
    await desktop.goto(`http://127.0.0.1:${webPort}/`);
    if (missingReads === 2) {
      await desktop.getByText(/Still waiting for local credentials/).waitFor();
      assert.equal(await desktop.getByLabel('Code character 1').count(), 0);
      await shotBoth(desktop, 'desktop-retry');
      await desktop.getByRole('button', { name: 'Try again' }).click();
    }
    await desktop.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
    assert.equal(await desktop.getByLabel('Code character 1').count(), 0);
    assert.equal(await desktop.getByRole('button', { name: /^Get started/ }).count(), 0);
    if (missingReads === 0) await shotBoth(desktop, 'desktop-setup');
    await desktop.close();
  }
  pass('desktop pairs on its own without a Welcome step or code, retries slow startup and recovers with Try again');

  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  await page.route('http://127.0.0.1:7420/**', (route) => route.abort());
  await page.goto(`http://127.0.0.1:${webPort}/`);
  await page.getByRole('heading', { name: 'Hand off the work. Keep the decisions.' }).waitFor();
  await shotBoth(page, 'web-00-welcome');
  await page.getByRole('button', { name: /^Get started/ }).click();
  await page.getByRole('heading', { name: 'Where should agents run?' }).waitFor();
  await page.getByRole('button', { name: 'Remote server' }).click();
  await page.getByLabel('Server address').fill(`http://127.0.0.1:${daemonPort}`);
  await shotBoth(page, 'web-01-connect');
  await page.getByLabel('Code character 1').fill(pairCode);
  // The page may test the engine again when its live connection opens, so every test fails until the retry.
  await page.route('**/engines/eng_claude/test', (route) => route.fulfill({ status: 502, json: { detail: 'Session failed' } }));
  await page.getByRole('button', { name: /^Pair/ }).click();
  await page.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
  const choices = page.getByRole('group', { name: 'Engine choices' });
  const harness = page.getByLabel('Harness');
  await harness.locator('option', { hasText: 'Antigravity' }).waitFor({ state: 'attached' });
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    assert.deepEqual(await harness.locator('option').allInnerTexts(), ['Claude Code', 'Codex', 'Antigravity']);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `horizontal overflow at ${width}`);
  }
  await shotBoth(page, 'web-02-pick');
  pass('onboarding is one setup screen with a Harness list of exactly Claude Code, Codex and Antigravity on mobile and desktop');
  pass('Welcome -> Connect -> Meet your first agent');

  const token = JSON.parse(await page.evaluate(() => sessionStorage.getItem('legos.pairing')));
  const active = token.nodes ? token.nodes[0] : token;
  const base = `http://127.0.0.1:${daemonPort}/api/v1`;
  const get = async (path) => (await fetch(`${base}${path}`, { headers: { Authorization: `Bearer ${active.token}` } })).json();
  const setup = (engine) => page.getByRole('region', { name: `${engine} setup` });
  const pick = (name) => harness.selectOption({ label: name });
  const startButton = page.getByRole('button', { name: /^Start with / });

  // A failed engine test blocks Start until a successful retry
  await setup('Claude Code').getByText(/Engine test failed/).waitFor();
  assert.ok(await startButton.isDisabled());
  await shotBoth(page, 'web-probe-failed');
  await page.unroute('**/engines/eng_claude/test');
  await setup('Claude Code').getByRole('button', { name: 'Try again' }).click();
  pass('a failed engine test blocks Start until a successful retry');
  await setup('Claude Code').getByText('Signed in as t@x.dev · Ready').waitFor();
  const model = page.getByLabel('Model');
  await model.locator('option', { hasText: 'Opus' }).waitFor({ state: 'attached' });
  assert.deepEqual(await model.locator('option').allInnerTexts(), ['Sonnet', 'Opus']);
  pass('signed-in engine lists models from POST /engines/{id}/test');
  assert.equal((await get('/agents')).items.length, 0, 'no agent exists before Start');
  pass('no agent created while preparing, signing in or listing models');

  // failure and Try again (Antigravity fails initialize until agy.ok exists)
  await pick('Antigravity');
  await setup('Antigravity').getByText('Could not set up Antigravity. Try again.').waitFor();
  await shotBoth(page, 'web-03-failed');
  writeFileSync(join(bin, 'agy.ok'), '');
  await setup('Antigravity').getByRole('button', { name: 'Try again' }).click();
  await setup('Antigravity').getByText('Sign in to Antigravity to continue.').waitFor();
  pass('prepare failure shows a plain message; Try again recovers to the sign-in prompt');

  async function opened(count) {
    const log = join(dir, 'opened.log');
    const seen = () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n').length : 0);
    for (let i = 0; i < 40 && seen() < count; i++) await sleep(125);
    assert.equal(seen(), count, 'browsers opened');
  }
  async function browserLogin(name, count) {
    const panel = setup(name);
    await panel.getByRole('button', { name: 'Sign in', exact: true }).click();
    const fallback = panel.getByRole('button', { name: /Use a .*code instead/ });
    await fallback.waitFor();
    await panel.getByText('Waiting for the browser…').waitFor();
    assert.equal(await panel.getByPlaceholder('Paste here').count(), 0);
    await shotBoth(page, 'web-browser-' + name.split(' ')[0].toLowerCase());
    await opened(count);
    pass(name + ' opens one local browser without a code prompt');
    return fallback;
  }
  await browserLogin('Antigravity', 1);
  writeFileSync(join(bin, 'agy.approve'), '');
  await setup('Antigravity').getByText(/· Ready/).waitFor();
  pass('Antigravity completes browser sign-in after CLI approval');

  await pick('Codex');
  await setup('Codex').getByText('Sign in to Codex to continue.').waitFor();
  await (await browserLogin('Codex', 2)).click();
  await setup('Codex').getByText('ABCD-12345').waitFor();
  await setup('Codex').getByRole('link', { name: /Open sign-in page/ }).waitFor();
  await shotBoth(page, 'web-04-codex-code');
  pass('device-code sign-in state shows the code and link');
  await opened(2);

  await pick('Claude Code');
  for (let i = 0; (await get('/engines/eng_codex/login')).state === 'in_progress'; i++) {
    assert(i < 50, 'leaving the panel did not cancel the Codex sign-in');
    await sleep(100);
  }
  pass('changing engine cancels the abandoned in-progress sign-in');
  await pick('Codex');
  await setup('Codex').getByText('Sign in to Codex to continue.').waitFor();
  await (await browserLogin('Codex', 3)).click();
  await setup('Codex').getByText('ABCD-12345').waitFor();

  // missed events: reload mid-login; url and code are never replayed, so the daemon's GET /login must restore them
  await page.reload();
  await page.getByRole('heading', { name: 'Meet your first agent' }).waitFor();
  await pick('Codex');
  await setup('Codex').getByText('ABCD-12345').waitFor({ timeout: 15000 });
  pass('after reload the in-progress Codex sign-in is restored from GET /engines/{id}/login');

  writeFileSync(join(bin, 'codex.approve'), '');
  await setup('Codex').getByText(/· Ready/).waitFor();
  await page.getByLabel('Model').locator('option', { hasText: 'GPT Deep' }).waitFor({ state: 'attached' });
  assert.deepEqual(await page.getByLabel('Model').locator('option').allInnerTexts(), ['GPT Fast', 'GPT Deep']);
  pass('device-code sign-in completes and lists that engine\'s models');

  const changeTo = (name) => pick(name);
  await changeTo('Claude Code');
  await setup('Claude Code').getByText('Signed in as t@x.dev · Ready').waitFor();
  await model.locator('option', { hasText: 'Opus' }).waitFor({ state: 'attached' });
  await changeTo('Codex');
  await setup('Codex').getByText(/· Ready/).waitFor();
  writeFileSync(join(bin, 'claude.state'), 'out');
  await changeTo('Claude Code');
  await setup('Claude Code').getByText('Sign in to Claude Code to continue.').waitFor();
  assert.ok(await startButton.isDisabled());
  assert.ok(await model.isDisabled());
  assert.deepEqual(await model.locator('option').allInnerTexts(), ['Set up first']);
  await (await browserLogin('Claude Code', 4)).click();
  await setup('Claude Code').getByPlaceholder('Paste here').fill('good');
  await setup('Claude Code').getByRole('button', { name: 'Continue', exact: true }).click();
  await setup('Claude Code').getByText(/· Ready/).waitFor();
  await opened(4);
  pass('Claude manual fallback completes without reopening the browser');
  await changeTo('Codex');
  pass('current login overrides stale prepare after sign-in and external sign-out');

  const post = async (path, data) => {
    const response = await fetch(base + path, { method: 'POST', headers: { Authorization: `Bearer ${active.token}`, 'Content-Type': 'application/json' }, body: JSON.stringify(data) });
    assert.ok(response.ok, path);
    return response.json();
  };
  const reused = process.argv.includes('--reuse') ? await post('/engines/eng_claude/agent', {}) : null;
  if (reused) await post(`/agents/${reused.id}/chat/model`, { model_id: 'opus' });
  await pick('Claude Code');
  await setup('Claude Code').getByText(/· Ready/).waitFor();
  await page.getByRole('textbox', { name: /^Agent name/ }).fill('Mira');
  const characters = page.getByRole('group', { name: 'Character' });
  await characters.getByRole('button', { name: 'Next character' }).click();
  await characters.getByRole('button', { name: 'Next character' }).click();
  await page.getByText('Maker · 4 of 4').waitFor();
  const chosen = reused ? 'sonnet' : 'opus';
  await model.selectOption(chosen);
  await shotBoth(page, 'web-05-ready');
  const identities = async () => (await get('/agents')).items.map(a => [a.id, a.name, a.character]);
  const beforeStart = await identities();
  await page.route('**/engines/eng_claude/agent', route => route.continue({
    postData: JSON.stringify({ ...route.request().postDataJSON(), model_id: 'removed-model' }),
  }), { times: 1 });
  await startButton.click();
  await page.getByRole('alert').filter({ hasText: 'Choose a model advertised by the engine' }).waitFor();
  await page.getByRole('list', { name: 'Setup progress' }).getByText("Create Mira's profile").waitFor();
  assert.equal(await page.getByRole('list', { name: 'Setup progress' }).getByRole('listitem').count(), 4);
  await shotBoth(page, 'web-preparing-failed');
  assert.deepEqual(await identities(), beforeStart);
  if (reused) assert.equal((await get(`/agents/${reused.id}/chat/model`)).current_model_id, 'opus');
  pass('a rejected model leaves the agent and model unchanged before retry');
  let homeSeen = false;
  let modelBusy = 0;
  await page.route('**/home', async (route) => { homeSeen = true; await sleep(1500); await route.continue(); }, { times: 1 });
  await page.route('**/agents/*/chat/model', (route) => {
    if (homeSeen && route.request().method() === 'GET' && modelBusy++ < 2) return route.fulfill({ status: 409, json: { code: 'conflict', title: 'Conflict', status: 409, detail: 'Chat is busy' } });
    return route.continue();
  });
  await page.getByRole('button', { name: 'Try again' }).click();
  await page.getByText('Opening Home chat…').waitFor();
  assert.equal(await page.locator('[aria-current="step"]').innerText(), 'Prepare first message');
  await shotBoth(page, 'web-preparing');
  pass('Start shows the real steps: profile saved, engine session answered, capabilities read, then Home opens');
  await page.getByLabel('Direct agents').getByText('Mira').waitFor();
  await page.getByRole('group', { name: 'Your setup' }).getByText('Setup complete').waitFor();
  await page.getByRole('group', { name: 'Your setup' }).getByText(/Claude Code.* is ready with/).waitFor();
  assert.equal(modelBusy, 3, 'the setup card retried chat/model after two 409s');
  await page.unroute('**/agents/*/chat/model');
  pass('a busy chat (409) does not drop the model from the setup card');
  await sleep(800);
  assert.equal(await page.locator('.inspector-content').count(), 0);
  await shotBoth(page, 'web-06-standing-chat');

  const agents = (await get('/agents')).items;
  assert.equal(agents.length, 1, 'exactly one agent');
  const [agent] = agents;
  if (reused) assert.equal(agent.id, reused.id);
  assert.equal(agent.name, 'Mira');
  assert.equal(agent.character, 'maker');
  assert.equal(agent.engine_id, 'eng_claude');
  assert.equal(agent.implicit_engine, 'eng_claude');
  assert.equal((await get('/spaces')).items.length, 0, 'no space created');
  assert.equal((await get(`/agents/${agent.id}/chat/model`)).current_model_id, chosen);
  const second = await browser.newPage();
  await second.goto(`http://127.0.0.1:${webPort}/`);
  await second.getByRole('button', { name: 'I have a pairing code' }).click();
  await second.getByLabel('Server address').fill(`http://127.0.0.1:${daemonPort}`);
  await second.getByLabel('Code character 1').fill((await post('/pairing-codes', {})).code);
  await second.getByRole('button', { name: /^Pair/ }).click();
  await second.getByRole('button', { name: 'Sessions & code' }).click();
  await second.getByLabel('Direct agents').getByText('Mira').waitFor();
  assert.deepEqual(await identities(), [[agent.id, 'Mira', 'maker']]);
  await second.close();
  pass('a second device opens the existing workspace without repeating teammate setup');

  assert.equal(await page.getByRole('button', { name: 'Agent', exact: true }).count(), 0);
  await page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Open organization' }).click();
  await page.getByText('Mira', { exact: true }).first().waitFor();
  await page.getByRole('button', { name: 'Edit', exact: true }).first().click();
  const settings = page.getByRole('dialog', { name: 'Mira settings' });
  await settings.getByText('This agent is protected from archiving and deletion.').waitFor();
  assert.equal(await settings.getByRole('button', { name: /^(Archive|Delete|Remove)$/ }).count(), 0);
  await settings.getByRole('button', { name: /^Model/ }).click();
  await settings.getByRole('button', { name: /^Choose harness and model/ }).click();
  assert.ok(await settings.getByRole('button', { name: /^Codex/ }).isEnabled());
  await page.keyboard.press('Escape');
  pass('personalized agent can be edited and can change engine (D39) but not be deleted');
  pass(`Start lands in the standing chat with Mira, maker, Claude Code, ${chosen} and no space`);
  await settings.getByRole('button', { name: 'Close agent settings' }).click();
  await page.getByRole('button', { name: 'Hire agent', exact: true }).click();
  const hiring = page.getByRole('dialog', { name: 'Hire agent' });
  const hire = hiring.getByRole('button', { name: 'Hire agent', exact: true });
  await hiring.getByRole('textbox', { name: 'Name', exact: true }).fill('Tara');
  await choices.getByRole('button', { name: /^OpenCode/ }).waitFor();
  assert.equal(await choices.getByRole('button').count(), 8);
  await choices.scrollIntoViewIfNeeded();
  await shotBoth(page, 'web-hire');
  for (const [key, name, , , host] of wave) {
    await page.getByRole('button', { name: new RegExp('^' + name) }).click();
    await setup(name).getByRole('button', { name: 'Sign in' }).click();
    const link = setup(name).getByRole('link', { name: /Open sign-in page/ });
    await link.waitFor();
    assert.equal(new URL(await link.getAttribute('href')).hostname, host);
    await shotBoth(page, 'web-' + key);
    if (key === 'gemini') {
      await setup(name).getByPlaceholder('Paste here').fill('good');
      await setup(name).getByRole('button', { name: 'Continue' }).click();
    } else {
      await setup(name).getByText('ABCD-1234').waitFor();
      writeFileSync(join(bin, key + '.approve'), '');
    }
    await setup(name).getByText(name + ' is signed in.').waitFor();
    await hire.click({ trial: true });
    assert.equal((await get('/engines/eng_' + key + '/login')).state, 'signed_in');
    await page.getByRole('button', { name: 'Change engine' }).click();
    pass(name + ' login and ACP readiness');
  }
  await page.getByRole('button', { name: /^Pi / }).click();
  await setup('Pi').getByText('Set up a provider in Pi, then try again.').waitFor();
  assert.ok(await hire.isDisabled());
  writeFileSync(join(bin, 'pi.ok'), '');
  await setup('Pi').getByRole('button', { name: 'Try again' }).click();
  await setup('Pi').getByText('Pi is ready.').waitFor();
  await hire.click({ trial: true });
  assert.equal(await setup('Pi').getByText('Use a different account').count(), 0);
  await shotBoth(page, 'web-pi');
  pass('Pi uses existing provider credentials');

  await hire.click();
  await hiring.waitFor({ state: 'hidden' });
  assert.equal((await get('/agents')).items.find(a => a.name === 'Tara')?.engine_id, 'eng_pi');
  pass('Studio Hire agent saves the selected runtime');

  // Section 5: macOS Desktop API key sign-in (Claude Code & Antigravity supported; Codex account-only).
  if (process.platform !== 'darwin') console.log('SKIP desktop API keys: they are kept in the macOS Keychain');
  else {
    writeFileSync(join(bin, 'claude.state'), 'out');
    writeFileSync(join(bin, 'codex.state'), 'out');
    writeFileSync(join(bin, 'agy.ok'), '');
    try { unlinkSync(join(bin, 'agy.approve')); } catch { /* already absent */ }
    const desktopApi = await browser.newPage();
    // A real Tauri webview sends Origin tauri://localhost on its own; Chromium here cannot, so the daemon call is replayed with it.
    await desktopApi.route('**/api/v1/engines/*/login/api-key', async (route) => {
      const request = route.request();
      const cors = { 'access-control-allow-origin': request.headers().origin, 'access-control-allow-headers': 'authorization, content-type', 'access-control-allow-methods': 'POST, DELETE' };
      if (request.method() === 'OPTIONS') return route.fulfill({ status: 204, headers: cors });
      const res = await fetch(request.url(), { method: request.method(), headers: { origin: 'tauri://localhost', authorization: request.headers().authorization, ...(request.postData() ? { 'content-type': 'application/json' } : {}) }, body: request.postData() ?? undefined });
      return route.fulfill({ status: res.status, headers: { ...cors, 'content-type': res.headers.get('content-type') ?? 'application/json' }, body: Buffer.from(await res.arrayBuffer()) });
    });
    await desktopApi.addInitScript(({ origin, tok, devId }) => {
      window.isTauri = true;
      Object.defineProperty(navigator, 'platform', { value: 'MacIntel', configurable: true });
      const pairing = JSON.stringify({ activeId: 'local', nodes: [{ id: 'local', name: 'Local', kind: 'local', origin, token: tok, deviceId: devId }] });
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
        transformCallback: () => 1,
        invoke: async (cmd, args) => {
          if (cmd === 'load_pairing') return pairing;
          if (cmd === 'save_pairing' || cmd === 'clear_pairing') return null;
          return null;
        },
      };
    }, { origin: `http://127.0.0.1:${daemonPort}`, tok: active.token, devId: active.deviceId });
    await desktopApi.goto(`http://127.0.0.1:${webPort}/`);
    await desktopApi.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
    await desktopApi.getByRole('button', { name: 'Open organization' }).click();
    await desktopApi.getByRole('button', { name: 'Hire agent', exact: true }).click();
    const deskHire = desktopApi.getByRole('dialog', { name: 'Hire agent' });
    const deskSetup = (name) => deskHire.getByLabel(`${name} setup`);

    // Codex does NOT offer API key option (per D33).
    await deskHire.getByRole('button', { name: /^Codex/ }).click();
    await deskSetup('Codex').getByRole('button', { name: 'Sign in' }).waitFor();
    assert.equal(await deskSetup('Codex').getByRole('button', { name: 'Use API key' }).count(), 0);
    await deskHire.getByRole('button', { name: 'Change engine' }).click();

    // Claude Code offers Sign in with account + Use API key; captures empty-field light/dark screenshots.
    await deskHire.getByRole('button', { name: /^Claude Code/ }).click();
    await deskSetup('Claude Code').getByRole('button', { name: 'Sign in with account' }).waitFor();
    await deskSetup('Claude Code').getByRole('button', { name: 'Use API key' }).click();
    const keyInput = deskSetup('Claude Code').getByLabel(/API key/);
    await keyInput.waitFor();
    assert.equal(await keyInput.getAttribute('type'), 'password');
    assert.equal(await keyInput.inputValue(), '');
    await deskSetup('Claude Code').getByRole('button', { name: /^Sign in with account instead/ }).scrollIntoViewIfNeeded();
    await shotBoth(desktopApi, 'web-api-key');

    // Rejected key shows retryable error and clears input.
    await keyInput.fill('sk-ant-e2e-bad-999');
    await deskSetup('Claude Code').getByRole('button', { name: 'Connect' }).click();
    await deskSetup('Claude Code').getByText(/rejected/i).waitFor();
    assert.equal(await keyInput.inputValue(), '');

    // Valid key connects Claude Code without OAuth.
    await keyInput.fill('sk-ant-e2e-good-001');
    await deskSetup('Claude Code').getByRole('button', { name: 'Connect' }).click();
    await deskSetup('Claude Code').getByText('Claude Code is signed in.').waitFor();
    await deskSetup('Claude Code').getByText('Using your API key for Studio agents.').waitFor();
    await deskSetup('Claude Code').getByRole('button', { name: 'Remove API key' }).click();
    await deskSetup('Claude Code').getByRole('button', { name: 'Use API key' }).waitFor();
    await deskHire.getByRole('button', { name: 'Change engine' }).click();

    // Antigravity connects with API key alone.
    await deskHire.getByRole('button', { name: /^Antigravity/ }).click();
    await deskSetup('Antigravity').getByRole('button', { name: 'Use API key' }).click();
    await deskSetup('Antigravity').getByLabel(/API key/).fill('AIzaE2eGood002');
    await deskSetup('Antigravity').getByRole('button', { name: 'Connect' }).click();
    await deskSetup('Antigravity').getByText('Antigravity is signed in.').waitFor();
    await deskSetup('Antigravity').getByText('Using your API key for Studio agents.').waitFor();
    await deskHire.getByRole('button', { name: 'Change engine' }).click();

    // Wave-1: Gemini CLI and OpenCode support API keys; Kimi Code and GitHub Copilot remain account-only.
    for (const key of ['gemini', 'opencode', 'kimi', 'copilot']) {
      try { unlinkSync(join(bin, key + '.ok')); } catch { /* already absent */ }
    }
    await deskHire.getByRole('button', { name: /^Kimi Code/ }).click();
    await deskSetup('Kimi Code').getByRole('button', { name: 'Sign in' }).waitFor();
    assert.equal(await deskSetup('Kimi Code').getByRole('button', { name: 'Use API key' }).count(), 0);
    await deskHire.getByRole('button', { name: 'Change engine' }).click();

    await deskHire.getByRole('button', { name: /^GitHub Copilot/ }).click();
    await deskSetup('GitHub Copilot').getByRole('button', { name: 'Sign in' }).waitFor();
    assert.equal(await deskSetup('GitHub Copilot').getByRole('button', { name: 'Use API key' }).count(), 0);
    await deskHire.getByRole('button', { name: 'Change engine' }).click();

    await deskHire.getByRole('button', { name: /^OpenCode/ }).click();
    await deskSetup('OpenCode').getByRole('button', { name: 'Use API key' }).click();
    await deskSetup('OpenCode').getByLabel('OpenAI API key').fill('sk-openai-e2e-good-003');
    await deskSetup('OpenCode').getByRole('button', { name: 'Connect' }).click();
    await deskSetup('OpenCode').getByText('OpenCode is signed in.').waitFor();
    await deskSetup('OpenCode').getByText('Using your API key for Studio agents.').waitFor();
    await deskSetup('OpenCode').getByRole('button', { name: 'Remove API key' }).click();
    await deskSetup('OpenCode').getByRole('button', { name: 'Use API key' }).waitFor();

    // Verify zero secret leaks in browser storage and SQLite DB.
    const storageDump = await desktopApi.evaluate(() => JSON.stringify({ ls: { ...localStorage }, ss: { ...sessionStorage } }));
    const dbDump = readFileSync(join(home, '.legos/legos-rs.db')).toString('latin1')
      + (existsSync(join(home, '.legos/legos-rs.db-wal')) ? readFileSync(join(home, '.legos/legos-rs.db-wal')).toString('latin1') : '');
    for (const secret of ['sk-ant-e2e-bad-999', 'sk-ant-e2e-good-001', 'AIzaE2eGood002', 'sk-openai-e2e-good-003']) {
      assert.ok(!storageDump.includes(secret), `secret leaked in browser storage`);
      assert.ok(!dbDump.includes(secret), `secret leaked in studio.db`);
    }
    await desktopApi.close();
    pass('macOS desktop API key flow for Claude Code, Antigravity, Gemini CLI & OpenCode (Codex, Kimi & Copilot account-only, zero leaks)');
  }
} catch (error) {
  failed = true;
  console.error(error);
} finally {
  if (protoUrl) {
    try {
      const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      const proto = await ctx.newPage();
      for (const [state, name] of [['pick', 'proto-pick'], ['prep', 'proto-prepare'], ['codex-code', 'proto-device'], ['claude-paste', 'proto-paste'], ['starting', 'proto-starting'], ['chat', 'proto-greeting']]) {
        await proto.goto(`${protoUrl}/?onboarding=v0.3&state=${state}`);
        await sleep(1200);
        await shotBoth(proto, name);
      }
      await ctx.close();
    } catch (error) { failed = true; console.error('prototype capture failed', error); }
  }
  await browser.close();
  cleanup();
}
process.exit(failed ? 1 : 0);
