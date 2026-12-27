import { realpathSync } from 'node:fs';
import { expect, fileIn, test } from './studio';

test('terminal: it opens in the worktree of its session, works on while hidden, survives a second view and a reload, and comes back from the list', async ({ page, studio }) => {
  studio.script([[{ text: 'Ready.' }]]);
  await studio.open(page);
  const { folder } = await studio.startSession(page, 'open a shell');
  await expect(page.getByText('Ready.')).toBeVisible();
  const toggle = page.getByRole('button', { name: 'Toggle terminal' });
  const screen = page.locator('.xterm-rows');
  const run = async (command: string) => {
    await page.locator('.xterm').click();
    await page.keyboard.type(`${command}\n`);
  };

  await toggle.click();
  await expect(screen).toContainText('$');
  await run('pwd > where.txt; echo first-$((40+2))');
  await expect(screen).toContainText('first-42');
  expect(realpathSync(fileIn(folder, 'where.txt')!.trim())).toBe(realpathSync(folder));

  await run('(sleep 1; echo away-$((6*7)); echo away > away.txt) &');
  await toggle.click();
  await expect(screen).toBeHidden();
  await expect.poll(() => fileIn(folder, 'away.txt')).toBe('away\n');

  // Another window looks at the same terminal, then closes.
  const [terminal] = (await studio.api('/terminals')).items;
  const { ticket } = await studio.api('/stream-tickets', { target: 'terminal', terminal_id: terminal.id });
  const other = new WebSocket(`${studio.origin.replace('http', 'ws')}/api/v1/terminals/${terminal.id}/stream?ticket=${ticket}`);
  other.binaryType = 'arraybuffer';
  let seen = '';
  other.onmessage = ({ data }) => { if (typeof data !== 'string') seen += Buffer.from(data).toString(); };
  await expect.poll(() => seen).toContain('away-42');
  other.close();
  await expect.poll(() => other.readyState).toBe(WebSocket.CLOSED);

  await toggle.click();
  await expect(screen).toContainText('away-42');
  await run('echo still-$((50+5))');
  await expect(screen).toContainText('still-55');
  expect((await studio.api('/terminals')).items).toEqual([expect.objectContaining({ id: terminal.id, state: 'running' })]);

  // Another load of the page goes on with it.
  await page.reload();
  await expect(page.getByLabel('1 open')).toBeVisible();
  await toggle.click();
  await expect(screen).toContainText('still-55');
  const open = async () => (await studio.api('/terminals')).items.map((item: { id: string; command?: string }) => [item.id, item.command]);
  expect(await open()).toEqual([[terminal.id, undefined]]);

  // The list cannot be read at first: that is no reason to start another one.
  const lists = /\/api\/v1\/terminals$/;
  const unreadable = () => page.route(lists, (route) => route.request().method() === 'GET' ? route.abort() : route.continue());
  await unreadable();
  const refused = page.waitForEvent('requestfailed', (request) => lists.test(request.url()));
  await page.reload();
  await refused;
  await toggle.click();
  await expect(page.getByLabel('Terminal workspace')).toBeVisible();
  await page.waitForTimeout(500);
  await page.unroute(lists);
  await expect(screen).toContainText('still-55');
  expect(await open()).toEqual([[terminal.id, undefined]]);

  // Closing its pane while a command runs only hides it; the list brings it back.
  await run('sleep 61');
  await expect.poll(open).toEqual([[terminal.id, 'sleep 61']]);
  const close = page.getByRole('button', { name: 'Close pane' });
  await page.locator('.terminal-pane').hover();
  await close.click();
  await expect(screen).toBeHidden();
  const list = page.getByRole('navigation', { name: 'Open terminals' });
  await expect(list.getByRole('button', { name: /^sleep 61/ })).toBeVisible();
  expect(await list.locator('li').evaluateAll((rows) => rows.every((row) => row.scrollWidth <= row.clientWidth))).toBe(true);
  expect(await list.evaluate((box) => box.scrollWidth <= box.clientWidth)).toBe(true);
  await list.getByRole('button', { name: /^sleep 61/ }).click();
  await expect(screen).toContainText('sleep 61');
  expect(await open()).toEqual([[terminal.id, 'sleep 61']]);

  // An idle shell ends with its pane.
  await page.locator('.xterm').click();
  await page.keyboard.press('Control+c');
  await expect.poll(open).toEqual([[terminal.id, undefined]]);
  await page.locator('.terminal-pane').hover();
  await close.click();
  await expect.poll(open).toEqual([]);
  await expect(list).toBeHidden();

  // The list still says that nothing runs. End asks nevertheless.
  await page.getByRole('button', { name: 'New terminal' }).click();
  await expect(screen).toContainText('$');
  await page.locator('.terminal-pane').hover();
  await page.getByRole('button', { name: 'Split right' }).click();
  await expect(list.locator('li')).toHaveCount(2);
  await expect(screen.last()).toContainText('$');
  await unreadable();
  await page.locator('.xterm').last().click();
  await page.keyboard.type('sleep 77\n');
  const commands = async () => (await open()).map(([, command]: string[]) => command).filter(Boolean);
  await expect.poll(commands).toEqual(['sleep 77']);
  const row = list.locator('li[data-current]');
  await row.hover();
  await row.getByRole('button', { name: /^End / }).click();
  await expect(list.getByText('It is still running')).toBeVisible();
  expect(await commands()).toEqual(['sleep 77']);
  await list.getByRole('button', { name: 'End', exact: true }).click();
  await expect.poll(async () => (await open()).length).toBe(1);
  await page.unroute(lists);
  await expect(list).toBeHidden();

  // A server that dies takes its terminals along, and the status bar does not go on counting them.
  const stream = page.waitForEvent('websocket', (socket) => socket.url().includes('/api/v1/stream?'));
  await toggle.click();
  await expect(page.getByLabel('1 open')).toBeVisible();
  await (await stream).waitForEvent('framereceived');
  await studio.crash();
  await expect(page.getByLabel('1 open')).toBeHidden({ timeout: 15_000 });
});
