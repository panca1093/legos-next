import { expect, fileIn, test } from './studio';

const wants = (name: string, kind: 'execute' | 'edit' = 'execute') =>
  ({ permission: { kind, title: `Write ${name}`, write: { path: name, content: 'written' } } });

test('permission: an allowed command runs, a refused one does not, and Plan allows no edit', async ({ page, studio }) => {
  studio.script([
    [wants('allowed.txt'), { text: 'First turn over.' }],
    [wants('refused.txt'), { text: 'Second turn over.' }],
  ]);
  await studio.open(page);
  const { folder } = await studio.startSession(page, 'write a file');
  const question = page.getByText('Allow Rhea to run a command?');
  const send = async (text: string) => {
    await page.getByRole('textbox', { name: 'Message', exact: true }).fill(text);
    await page.getByRole('button', { name: 'Send message' }).click();
  };

  await expect(question).toBeVisible();
  expect(fileIn(folder, 'allowed.txt')).toBeUndefined();
  await page.getByRole('button', { name: 'Allow once' }).click();
  await expect(page.getByText('First turn over.')).toBeVisible();
  await expect(question).toBeHidden();
  expect(fileIn(folder, 'allowed.txt')).toBe('written');

  await send('write another');
  await expect(question).toBeVisible();
  await page.getByRole('button', { name: 'Reject' }).click();
  await expect(page.getByText('Second turn over.')).toBeVisible();
  expect(fileIn(folder, 'refused.txt')).toBeUndefined();

  await page.getByRole('button', { name: /^Chat access level/ }).click();
  await page.getByRole('menuitemradio', { name: /^Plan/ }).click();
  await expect(page.getByRole('button', { name: 'Chat access level · Plan' })).toBeVisible();
  await page.keyboard.press('Escape');
  // Another level starts the engine again, and its script with it.
  studio.script([[wants('planned.txt', 'edit'), { text: 'Third turn over.' }]]);
  await send('and a third');
  await expect(page.getByText('Third turn over.')).toBeVisible();
  expect(fileIn(folder, 'planned.txt')).toBeUndefined();
});
