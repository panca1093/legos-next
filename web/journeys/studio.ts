import { execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer, type AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { test as base, expect, type Page } from '@playwright/test';

export { expect };

const root = resolve(import.meta.dirname, '../..');
const binary = join(root, 'server/target/debug/studio');
const fakeEngine = join(root, 'server/target/fakeengine');
const app = join(root, 'web/dist');

/** One thing the fake engine does; see server/testdata/fakeengine/script.go. */
type Step =
  | { text: string }
  | { wait_for: string }
  | { cost: number }
  | { tool: Record<string, unknown> }
  | { usage: Record<string, unknown> }
  | { write: { path: string; content: string } }
  | { mcp: string; args: unknown }
  | { permission: { kind: 'execute' | 'edit'; title: string; write?: { path: string; content: string } } };

type Ask = { body?: unknown; method?: string; token?: string; match?: string };

const freePort = () => new Promise<number>((done) => {
  const server = createServer().listen(0, '127.0.0.1', () => {
    const { port } = server.address() as AddressInfo;
    server.close(() => done(port));
  });
});

/** A real server with its own home, data and git repository, one space and its lead Rhea on the fake engine. */
export class Studio {
  readonly dir = mkdtempSync(join(tmpdir(), 'legos-journey-'));
  space = '';
  origin = '';
  code = '';
  private pairing = { origin: '', token: '', deviceId: '' };
  private turns: Record<string, Step[][]> = {};
  private server?: ReturnType<typeof spawn>;
  private serve = () => {};

  /** With `fresh`, nobody is paired yet and there is no agent, space or repository in Studio. */
  async start(fresh: boolean) {
    for (const file of [binary, fakeEngine, join(app, 'index.html')]) {
      if (!existsSync(file)) throw new Error(`missing ${file}: run scripts/check.sh journeys`);
    }
    const at = (name: string) => join(this.dir, name);
    for (const name of ['home', 'bin', 'repo', 'remote.git']) mkdirSync(at(name));
    symlinkSync(fakeEngine, at('bin/codex-acp'));
    this.program('codex', '[ "$*" = "login status" ] && echo "Logged in using ChatGPT"');
    this.program('gh', `echo "$*" >> '${at('gh.log')}'\ncase "$1 $2" in\n"pr view") exit 1;;\n"pr create") echo "https://github.com/acme/repo/pull/42";;\nesac`);
    this.script([]);
    const env = {
      HOME: at('home'), PATH: `${at('bin')}:/usr/bin:/bin`, SHELL: '/bin/sh',
      LEGOS_FAKE_SCRIPT: at('turns.json'), LEGOS_FAKE_NEW_LOG: at('engine-sessions.log'), LEGOS_FAKE_SKILL_DIRS: '1',
    };
    this.git('init', '-b', 'main');
    this.git('commit', '--allow-empty', '-m', 'init');
    this.git('init', '--bare', '-b', 'main', at('remote.git'));
    this.git('remote', 'add', 'origin', at('remote.git'));
    this.git('push', 'origin', 'main');

    const port = await freePort();
    const said = execFileSync(binary, ['init', '--port', String(port)], { env, encoding: 'utf8' });
    this.code = said.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)?.[1] ?? '';
    // The pages get the security policy of the Mac app, so that what it blocks turns a journey red.
    const { csp } = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8')).app.security;
    cpSync(app, at('web'), { recursive: true });
    const index = join(at('web'), 'index.html');
    writeFileSync(index, readFileSync(index, 'utf8').replace('<head>', `<head><meta http-equiv="Content-Security-Policy" content="${csp}">`));
    this.serve = () => { this.server = spawn(binary, ['serve', '--web', at('web')], { env, stdio: 'ignore' }); };
    this.serve();
    this.origin = `http://127.0.0.1:${port}`;
    await expect.poll(() => fetch(`${this.origin}/api/v1/health`).then((answer) => answer.ok, () => false)).toBe(true);

    if (fresh) return;

    const paired = await this.api('/pair', { code: this.code, device_name: 'Journey', platform: 'macos' });
    this.pairing = { origin: this.origin, token: paired.token, deviceId: paired.device.id };
    this.space = (await this.api('/spaces', { name: 'Payments' })).id;
    await this.agent('Rhea', 'Lead');
    await this.api(`/spaces/${this.space}/sources`, { kind: 'repo', name: 'repo', path: at('repo'), base_branch: 'main' });
  }

  /** A small program that the server and its engines find on their path. */
  program(name: string, body: string) {
    const path = join(this.dir, 'bin', name);
    writeFileSync(path, `#!/bin/sh\n${body}\n`);
    chmodSync(path, 0o755);
    return path;
  }

  /** In the repository that sessions and goals start from. */
  git(...args: string[]) {
    return execFileSync('git', ['-c', 'user.name=Journey', '-c', 'user.email=journey@example.test', '-c', 'commit.gpgsign=false', ...args], { cwd: join(this.dir, 'repo'), encoding: 'utf8', stdio: 'pipe' });
  }

  /** The folders of the worktrees that Studio made, oldest first. */
  worktrees() {
    return [...this.git('worktree', 'list', '--porcelain').matchAll(/^worktree (.+)$/gm)].map((line) => line[1]).slice(1);
  }

  agent(name: string, role: string) {
    return this.api('/agents', { name, role, engine_id: 'eng_codex', can_lead: true, character: 'maker', space_ids: [this.space] });
  }

  /** What an agent does in each turn after its engine started. */
  script(turns: Step[][], agent = 'Rhea') {
    this.turns[agent] = turns;
    writeFileSync(join(this.dir, 'turns.json'), JSON.stringify(this.turns));
  }

  /** The engine waits here until `release` is called with the same name. */
  hold(name: string): Step {
    return { wait_for: join(this.dir, name) };
  }

  release(name: string) {
    writeFileSync(join(this.dir, name), '');
  }

  request(path: string, { body, method = body ? 'POST' : 'GET', token = this.pairing.token, match = '' }: Ask = {}) {
    return fetch(`${this.origin}/api/v1${path}`, {
      method,
      body: body ? JSON.stringify(body) : undefined,
      headers: { 'content-type': 'application/json', authorization: `Bearer ${token}`, 'idempotency-key': randomUUID(), ...(match && { 'if-match': match }) },
    });
  }

  async api(path: string, body?: unknown) {
    const answer = await this.request(path, { body });
    if (!answer.ok) throw new Error(`${path}: ${answer.status} ${await answer.text()}`);
    return answer.json();
  }

  async open(page: Page) {
    await page.addInitScript((value) => localStorage.getItem('legos.pairing') || localStorage.setItem('legos.pairing', value), JSON.stringify(this.pairing));
    await page.goto(this.origin);
    await page.getByRole('button', { name: 'Sessions & code' }).click();
  }

  /** Starts a session for the repository, as a user does, and returns the folder it works in: the repository itself. */
  async startSession(page: Page, message: string): Promise<{ id: string; folder: string }> {
    await page.getByRole('button', { name: 'New session', exact: true }).first().click();
    await page.getByLabel('First message').fill(message);
    await page.getByRole('button', { name: 'Start session' }).click();
    await expect(page.locator('.user-message').getByText(message, { exact: true })).toBeVisible();
    const [session] = (await this.api(`/spaces/${this.space}/sessions`)).items;
    return { id: session.id, folder: join(this.dir, 'repo') };
  }

  /** How many issues wait for money. No route tells it. */
  waitingForBudget() {
    const db = new DatabaseSync(join(this.dir, 'home/.legos/legos-rs.db'), { readOnly: true });
    try {
      return db.prepare("SELECT count(*) AS n FROM entities WHERE kind = 'budget_wait'").get()?.n;
    } finally {
      db.close();
    }
  }

  /** The token that a page keeps after it was paired. */
  async tokenOf(page: Page) {
    const kept = JSON.parse(await page.evaluate(() => localStorage.getItem('legos.pairing') ?? '{}'));
    return (kept.nodes ? kept.nodes[0] : kept).token as string;
  }

  /** From now on `api` asks as the device of this page. */
  async askAs(page: Page) {
    this.pairing.token = await this.tokenOf(page);
  }

  /** The server dies and comes back at the same address. */
  async crash() {
    const gone = new Promise((done) => this.server?.once('exit', done));
    this.server?.kill('SIGKILL');
    await gone;
    this.serve();
    await expect.poll(() => fetch(`${this.origin}/api/v1/health`).then((answer) => answer.ok, () => false)).toBe(true);
  }

  /** The server takes requests but answers none, until it crashes. */
  freeze() {
    this.server?.kill('SIGSTOP');
  }

  /** The server is gone; the page stays open. */
  quit() {
    this.server?.kill('SIGKILL');
  }

  stop() {
    this.quit();
    rmSync(this.dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
}

export const fileIn = (folder: string, name: string) =>
  existsSync(join(folder, name)) ? readFileSync(join(folder, name), 'utf8') : undefined;

/** Types a message and sends it. */
export async function send(page: Page, text: string) {
  await page.getByRole('textbox', { name: 'Message', exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
}

/** Pairs a page that Studio does not know, with a code. */
export async function pair(page: Page, studio: Studio, code: string) {
  await page.goto(studio.origin);
  await page.getByRole('button', { name: 'I have a pairing code' }).click();
  await page.getByLabel('Code character 1').fill(code);
  await page.getByRole('button', { name: /^Pair/ }).click();
}

export async function forgetNode(page: Page) {
  await page.getByTitle(/^Daemon · /).click();
  await page.getByRole('button', { name: /^Forget .*…$/ }).click();
  await page.getByRole('button', { name: 'Forget', exact: true }).click();
}

export async function openSettings(page: Page, section: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: section, exact: true }).click();
}

export const test = base.extend<{ fresh: boolean; studio: Studio }>({
  page: async ({ page }, use) => {
    const refused: string[] = [];
    page.context().on('console', (said) => { if (said.text().includes('Content Security Policy')) refused.push(said.text()); });
    await use(page);
    expect(refused).toEqual([]);
  },
  fresh: [false, { option: true }],
  studio: async ({ fresh }, use) => {
    const studio = new Studio();
    try {
      await studio.start(fresh);
      await use(studio);
    } finally {
      studio.stop();
    }
  },
});
