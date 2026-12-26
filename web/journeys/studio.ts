import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer, type AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test as base, expect, type Page } from '@playwright/test';

export { expect };

const root = resolve(import.meta.dirname, '../..');
const binary = join(root, 'server/target/debug/studio');
const fakeEngine = join(root, 'server/target/fakeengine');
const app = join(root, 'web/dist');

/** One thing the fake engine does; see server/testdata/fakeengine/script.go. */
type Step =
  | { text: string }
  | { sleep_ms: number }
  | { wait_for: string }
  | { permission: { kind: 'execute' | 'edit'; title: string; write?: { path: string; content: string } } };

const freePort = () => new Promise<number>((done) => {
  const server = createServer().listen(0, '127.0.0.1', () => {
    const { port } = server.address() as AddressInfo;
    server.close(() => done(port));
  });
});

/** Two pieces with a pause: the server holds a first piece back until the next one, 150 ms later or more. */
export const say = (first: string, rest: string): Step[] => [{ text: first }, { sleep_ms: 200 }, { text: rest }];

/** A real server with its own home, data and git repository, one space and its lead Rhea on the fake engine. */
export class Studio {
  readonly dir = mkdtempSync(join(tmpdir(), 'legos-journey-'));
  space = '';
  private origin = '';
  private pairing = { origin: '', token: '', deviceId: '' };
  private server?: ReturnType<typeof spawn>;

  async start() {
    for (const file of [binary, fakeEngine, join(app, 'index.html')]) {
      if (!existsSync(file)) throw new Error(`missing ${file}: run scripts/check.sh journeys`);
    }
    const at = (name: string) => join(this.dir, name);
    for (const name of ['home', 'bin', 'repo']) mkdirSync(at(name));
    symlinkSync(fakeEngine, at('bin/codex-acp'));
    this.script([]);
    const env = { HOME: at('home'), PATH: `${at('bin')}:/usr/bin:/bin`, SHELL: '/bin/sh', LEGOS_FAKE_SCRIPT: at('turns.json') };
    const git = (...args: string[]) =>
      execFileSync('git', ['-c', 'user.name=Journey', '-c', 'user.email=journey@example.test', ...args], { cwd: at('repo'), env, stdio: 'ignore' });
    git('init', '-b', 'main');
    git('commit', '--allow-empty', '-m', 'init');

    const port = await freePort();
    const said = execFileSync(binary, ['init', '--port', String(port)], { env, encoding: 'utf8' });
    const code = said.match(/Pairing code \(10 minutes\): ([A-Z0-9]{6})/)?.[1];
    this.server = spawn(binary, ['serve', '--web', app], { env, stdio: 'ignore' });
    this.origin = `http://127.0.0.1:${port}`;
    await expect.poll(() => fetch(`${this.origin}/api/v1/health`).then((answer) => answer.ok, () => false)).toBe(true);

    const paired = await this.api('/pair', { code, device_name: 'Journey', platform: 'macos' });
    this.pairing = { origin: this.origin, token: paired.token, deviceId: paired.device.id };
    this.space = (await this.api('/spaces', { name: 'Payments' })).id;
    await this.api('/agents', { name: 'Rhea', role: 'Lead', engine_id: 'eng_codex', can_lead: true, character: 'maker', space_ids: [this.space] });
    await this.api(`/spaces/${this.space}/sources`, { kind: 'repo', name: 'repo', path: at('repo'), base_branch: 'main' });
  }

  /** What Rhea does in each turn of a session. */
  script(turns: Step[][]) {
    writeFileSync(join(this.dir, 'turns.json'), JSON.stringify({ Rhea: turns }));
  }

  /** The engine waits here until `release` is called with the same name. */
  hold(name: string): Step {
    return { wait_for: join(this.dir, name) };
  }

  release(name: string) {
    writeFileSync(join(this.dir, name), '');
  }

  async api(path: string, body?: unknown) {
    const answer = await fetch(`${this.origin}/api/v1${path}`, {
      method: body ? 'POST' : 'GET',
      body: body ? JSON.stringify(body) : undefined,
      headers: { 'content-type': 'application/json', authorization: `Bearer ${this.pairing.token}` },
    });
    if (!answer.ok) throw new Error(`${path}: ${answer.status} ${await answer.text()}`);
    return answer.json();
  }

  async open(page: Page) {
    await page.addInitScript((value) => sessionStorage.getItem('legos.pairing') || sessionStorage.setItem('legos.pairing', value), JSON.stringify(this.pairing));
    await page.goto(this.origin);
    await page.getByRole('button', { name: 'Sessions & code' }).click();
  }

  /** Starts a session in its own worktree, as a user does, and returns that folder. */
  async startSession(page: Page, message: string): Promise<{ id: string; folder: string }> {
    await page.getByRole('button', { name: 'New session', exact: true }).first().click();
    await page.getByLabel('First message').fill(message);
    await page.getByRole('button', { name: 'Start session' }).click();
    await expect(page.locator('.user-message').getByText(message, { exact: true })).toBeVisible();
    const [session] = (await this.api(`/spaces/${this.space}/sessions`)).items;
    const listed = execFileSync('git', ['worktree', 'list', '--porcelain'], { cwd: join(this.dir, 'repo'), encoding: 'utf8' });
    const [, folder] = [...listed.matchAll(/^worktree (.+)$/gm)].map((line) => line[1]);
    return { id: session.id, folder };
  }

  stop() {
    this.server?.kill();
    rmSync(this.dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
}

export const fileIn = (folder: string, name: string) =>
  existsSync(join(folder, name)) ? readFileSync(join(folder, name), 'utf8') : undefined;

export const test = base.extend<{ studio: Studio }>({
  studio: async ({}, use) => {
    const studio = new Studio();
    try {
      await studio.start();
      await use(studio);
    } finally {
      studio.stop();
    }
  },
});
