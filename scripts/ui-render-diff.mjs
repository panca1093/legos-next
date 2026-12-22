#!/usr/bin/env node
// Renders the same screens in prototype/ and web/ and prints only where they differ: missing elements and computed-style mismatches.
// Usage (from the repo root): node scripts/ui-render-diff.mjs [--studio daemon/target/debug/studio] [--fakeengine daemon/target/fakeengine] [--screen name]
import { spawn, execFileSync } from 'node:child_process';
import { chmodSync, mkdtempSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import assert from 'node:assert/strict';

const root = resolve(import.meta.dirname, '..');
const { chromium } = createRequire(join(root, 'web/package.json'))('playwright-core');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const studio = resolve(arg('studio', 'daemon/target/debug/studio'));
const fakeengine = resolve(arg('fakeengine', 'daemon/target/fakeengine'));
const only = arg('screen', '');
const CAP = 8;

// Each screen: prototype query, whether web shows it unpaired, and the nav button both sides click.
const SCREENS = [
  { name: 'onboarding', proto: '?onboarding=v0.3&state=pick', webUnpaired: true },
  { name: 'home', nav: 'Agent Dashboard' },
  { name: 'sessions', nav: 'Sessions & code' },
  { name: 'board', nav: 'Work Items' },
  { name: 'agents', nav: 'Org chart & A2A' },
].filter((s) => !only || s.name === only);
const GEOMETRY = ['height', 'radius', 'padding', 'fontSize', 'fontWeight'];
const COLOUR = ['color', 'background', 'border', 'shadow'];

const freePort = () => new Promise((done) => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const waitUp = async (url) => { for (let i = 0; ; i++) { try { if ((await fetch(url)).ok) return; } catch { /* not up yet */ } assert(i < 150, `${url} did not start`); await sleep(100); } };

const dir = mkdtempSync(join(tmpdir(), 'legos-render-diff-'));
mkdirSync(join(dir, 'home')); mkdirSync(join(dir, 'bin'));
symlinkSync(fakeengine, join(dir, 'bin/codex-acp'));
chmodSync(join(dir, 'bin'), 0o755);
writeFileSync(join(dir, 'turns.json'), JSON.stringify({ Rhea: [[{ text: 'Ready.' }]] }));
const env = { ...process.env, HOME: join(dir, 'home'), PATH: `${join(dir, 'bin')}:/usr/bin:/bin`, LEGOS_FAKE_SCRIPT: join(dir, 'turns.json') };
const [daemonPort, webPort, protoPort] = [await freePort(), await freePort(), await freePort()];
const code = execFileSync(studio, ['init', '--port', String(daemonPort)], { env, encoding: 'utf8' }).match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)[1];
const vite = (pkg, port) => spawn(join(root, pkg, 'node_modules/.bin/vite'), ['--port', String(port), '--strictPort', '--host', '127.0.0.1'], { cwd: join(root, pkg), stdio: 'ignore' });
const procs = [spawn(studio, ['serve'], { env, stdio: 'ignore' }), vite('web', webPort), vite('prototype', protoPort)];
process.on('exit', () => procs.forEach((p) => p.kill()));
await Promise.all([`http://127.0.0.1:${daemonPort}/api/v1/health`, `http://127.0.0.1:${webPort}/`, `http://127.0.0.1:${protoPort}/`].map(waitUp));

const origin = `http://127.0.0.1:${daemonPort}`;
let token = '';
const api = async (path, method = 'GET', body) => {
  const response = await fetch(`${origin}/api/v1${path}`, { method, body: body && JSON.stringify(body), headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) } });
  const data = await response.json().catch(() => null);
  assert(response.ok, `${method} ${path}: ${response.status} ${JSON.stringify(data)}`);
  return data;
};
const paired = await api('/pair', 'POST', { code, device_name: 'Render diff', platform: 'macos' });
token = paired.token;
const space = (await api('/spaces', 'POST', { name: 'Payments' })).id;
const lead = (await api('/agents', 'POST', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, space_ids: [space] })).id;
await api('/engines/eng_codex/test', 'POST', { agent_id: lead, space_id: space });

// Runs in the page: visible headings and focusable or interactive elements with their accessible name and computed style.
function collect() {
  const ROLES = { BUTTON: 'button', A: 'link', SELECT: 'combobox', TEXTAREA: 'textbox', H1: 'heading', H2: 'heading', H3: 'heading' };
  const INPUTS = { checkbox: 'checkbox', radio: 'radio', range: 'slider', search: 'searchbox' };
  const text = (el) => (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const nameOf = (el) => (el.getAttribute('aria-label') || text(document.getElementById(el.getAttribute('aria-labelledby'))) || (el.labels?.[0] && text(el.labels[0]))
    || el.getAttribute('placeholder') || el.getAttribute('title') || (el.tagName === 'INPUT' ? '' : text(el))).slice(0, 40);
  const dialogs = [...document.querySelectorAll('[role=dialog],[aria-modal=true],dialog[open]')].filter((d) => d.getBoundingClientRect().width);
  const scope = dialogs.at(-1) ?? document;
  const pill = (v) => (parseFloat(v) >= 999 ? 'pill' : v);
  const border = (s) => (!parseFloat(s.borderTopWidth) || /, 0\)$|transparent/.test(s.borderTopColor) ? 'none' : `${s.borderTopWidth} ${s.borderTopColor}`);
  return [...(scope === document ? [] : [scope]), ...scope.querySelectorAll('button,a[href],input,select,textarea,h1,h2,h3,[role],[tabindex]')].flatMap((el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    if (!r.width || !r.height || s.visibility === 'hidden' || el.type === 'hidden') return [];
    const role = el.getAttribute('role') || ROLES[el.tagName] || (el.tagName === 'INPUT' ? INPUTS[el.type] || 'textbox' : el.tabIndex >= 0 ? 'focusable' : '');
    if (!role || ['presentation', 'none', 'group', 'list', 'listitem', 'region', 'navigation', 'main', 'status', 'img', 'separator', 'log', 'tabpanel', 'toolbar', 'tablist'].includes(role)) return [];
    return [{ role, name: nameOf(el), focusable: el.tabIndex >= 0 && !el.disabled,
      height: `${Math.round(r.height)}px`, radius: pill(s.borderTopLeftRadius), padding: `${s.paddingTop} ${s.paddingRight} ${s.paddingBottom} ${s.paddingLeft}`,
      fontSize: text(el) ? s.fontSize : '', fontWeight: text(el) ? s.fontWeight : '', color: s.color, background: s.backgroundColor, border: border(s), shadow: s.boxShadow }];
  });
}

const keyed = (items) => {
  const seen = new Map();
  return new Map(items.map((e) => { const k = `${e.role} "${e.name}"`; const n = (seen.get(k) ?? 0) + 1; seen.set(k, n); return [n > 1 ? `${k}#${n}` : k, e]; }));
};
const list = (keys) => `${keys.slice(0, CAP).join(', ')}${keys.length > CAP ? ` +${keys.length - CAP} more` : ''}`;

function diff(proto, web, props) {
  const [p, w] = [keyed(proto), keyed(web)];
  const groups = new Map();
  for (const [k, a] of p) {
    const b = w.get(k);
    if (!b) continue;
    const changes = [...props, 'focusable'].filter((x) => a[x] !== b[x] && a[x] !== '' && b[x] !== '').map((x) => `${x} ${a[x]} → ${b[x]}`).join('; ');
    if (changes) (groups.get(changes) ?? groups.set(changes, []).get(changes)).push(k);
  }
  const unnamed = (m) => [...m].filter(([, e]) => e.focusable && !e.name).map(([k]) => k);
  return { matched: [...p.keys()].filter((k) => w.has(k)).length, groups, onlyProto: [...p.keys()].filter((k) => !w.has(k)), onlyWeb: [...w.keys()].filter((k) => !p.has(k)), unnamed: [...unnamed(p).map((k) => `prototype ${k}`), ...unnamed(w).map((k) => `web ${k}`)] };
}
{
  const e = (role, name, height) => ({ role, name, focusable: true, height });
  const d = diff([e('button', 'Send', '28px'), e('button', 'Send', '28px'), e('link', 'Docs', '20px')], [e('button', 'Send', '32px'), e('button', 'Send', '32px'), e('button', '', '20px')], ['height']);
  assert.deepEqual([...d.groups], [['height 28px → 32px', ['button "Send"', 'button "Send"#2']]]);
  assert.deepEqual([d.onlyProto, d.onlyWeb, d.unnamed], [['link "Docs"'], ['button ""'], ['web button ""']]);
}

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const open = async (side, screen, theme) => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 860 }, reducedMotion: 'reduce' });
  await context.addInitScript(([side, theme, pairing, unpaired]) => {
    localStorage.setItem('legos.theme', theme);
    localStorage.setItem('legos.onboarded.v1', 'true');
    if (side === 'web' && !unpaired) sessionStorage.setItem('legos.pairing', pairing);
  }, [side, theme, JSON.stringify({ origin, token, deviceId: paired.device.id }), Boolean(screen.webUnpaired)]);
  const page = await context.newPage();
  const query = side === 'proto' ? `${screen.proto ?? '?'}${theme === 'dark' ? '&theme=dark' : ''}` : '';
  await page.goto(`http://127.0.0.1:${side === 'proto' ? protoPort : webPort}/${query}`);
  if (screen.nav === 'Org chart & A2A') await page.getByRole('navigation', { name: 'Primary navigation' }).getByRole('button', { name: 'Settings', exact: true }).click();
  if (['Agent Dashboard', 'Work Items'].includes(screen.nav)) await page.getByRole('button', { name: 'Sessions & code', exact: true }).click();
  const destination = side === 'proto' && screen.nav === 'Org chart & A2A' ? 'View organization' : screen.nav;
  if (destination) await page.getByRole('button', { name: destination, exact: true }).click({ timeout: 20000 });
  else await page.getByRole('heading').first().waitFor({ timeout: 20000 });
  await sleep(600);
  const items = await page.evaluate(collect);
  await context.close();
  return items;
};

const out = ['# Render diff: prototype → web', '', `Light theme compares ${GEOMETRY.join(', ')} and colours; dark compares colours only. Elements match by role and accessible name.`, ''];
let failures = 0;
for (const screen of SCREENS) {
  for (const theme of ['light', 'dark']) {
    let proto, web;
    try { [proto, web] = await Promise.all([open('proto', screen, theme), open('web', screen, theme)]); }
    catch (error) { failures++; out.push(`## ${screen.name} (${theme})`, '', `Could not render: ${error.message.split('\n')[0]}`, ''); continue; }
    const d = diff(proto, web, theme === 'light' ? [...GEOMETRY, ...COLOUR] : COLOUR);
    out.push(`## ${screen.name} (${theme}): ${proto.length} prototype, ${web.length} web, ${d.matched} matched, ${[...d.groups.values()].flat().length} differ`, '');
    for (const [changes, keys] of [...d.groups].sort((a, b) => b[1].length - a[1].length).slice(0, CAP)) out.push(`- ${changes}: ${list(keys)}`);
    if (d.groups.size > CAP) out.push(`- +${d.groups.size - CAP} more style groups`);
    if (theme === 'light') {
      if (d.onlyProto.length) out.push(`- **only in prototype (${d.onlyProto.length}):** ${list(d.onlyProto)}`);
      if (d.onlyWeb.length) out.push(`- **only in web (${d.onlyWeb.length}):** ${list(d.onlyWeb)}`);
      if (d.unnamed.length) out.push(`- **focusable, no accessible name (${d.unnamed.length}):** ${list(d.unnamed)}`);
    }
    out.push('');
  }
}
await browser.close();
console.log(out.join('\n'));
process.exit(failures ? 1 : 0);
