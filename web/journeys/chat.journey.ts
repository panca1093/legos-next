import { expect, say, test } from './studio';

test('chat: a reply grows, one is stopped, and history is there once', async ({ page, studio }) => {
  studio.script([
    [...say('First ', 'piece. '), studio.hold('second'), ...say('Second ', 'piece. '), studio.hold('end'), ...say('The ', 'end.')],
    [...say('Working ', 'on it. '), studio.hold('never'), ...say('Should not ', 'be said.')],
  ]);
  await studio.open(page);
  const { id } = await studio.startSession(page, 'explain the plan');
  const reply = page.locator('.agent-message').last();
  const working = page.getByRole('status').filter({ hasText: 'Responding' });

  await expect(reply).toContainText('First piece.');
  await expect(reply).not.toContainText('Second piece.');
  studio.release('second');
  await expect(reply).toContainText('First piece. Second piece.');
  await expect(working).toBeVisible();
  studio.release('end');
  await expect(reply).toContainText('First piece. Second piece. The end.');
  await expect(working).toBeHidden();

  const message = page.getByRole('textbox', { name: 'Message', exact: true });
  await message.fill('now do it');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(reply).toContainText('Working on it.');
  await page.getByRole('button', { name: /^Stop/ }).click();
  await expect(reply).toContainText('Stopped');
  // Stopping ends the engine; the next one starts its script again.
  studio.script([[{ text: 'Still here.' }]]);
  studio.release('never');

  await message.fill('are you there?');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(reply).toContainText('Still here.');
  await expect(working).toBeHidden();

  await page.reload();
  await page.getByRole('button', { name: 'Sessions & code' }).click();
  await page.getByRole('complementary', { name: 'Workspace tree' }).getByRole('button', { name: /explain the plan/ }).first().click();
  for (const text of ['explain the plan', 'now do it', 'are you there?']) {
    await expect(page.locator('.user-message').getByText(text, { exact: true })).toHaveCount(1);
  }
  await expect(page.getByText('First piece. Second piece. The end.')).toHaveCount(1);
  await expect(page.getByText('Should not be said.')).toHaveCount(0);

  const saved = JSON.stringify(await studio.api(`/sessions/${id}/messages`));
  expect(saved.split('Second piece.')).toHaveLength(2);
  expect(saved).not.toContain('Should not be said.');
});
