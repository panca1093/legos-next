import { realpathSync } from 'node:fs';
import { expect, fileIn, test } from './studio';

test('terminal: it opens in the worktree of its session, works on while hidden, and survives a second view', async ({ page, studio }) => {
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
});
