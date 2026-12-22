import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export async function exerciseSkillLibrary({ page, api, temp, pass }) {
  const skills = page.getByRole('region', { name: 'Skills', exact: true });
  const button = (name, within = skills) => within.getByRole('button', { name, exact: true });
  const add = () => button('Add skill').click();
  const back = () => button('Back to skills').click();
  const [{ id: agent }] = (await api('/agents')).items;
  const skillList = '**/api/v1/skills';
  let observedPrivate = false;
  await page.route(skillList, async (route) => {
    const response = await route.fetch();
    const data = await response.json();
    data.items.push({ slug: 'private-owner-fixture', name: 'Private Owner Fixture', private_agent_id: agent, enabled: true });
    await route.fulfill({ response, json: data });
    observedPrivate = true;
  });

  await add();
  await button('Author a skill').click();
  await skills.getByLabel('Skill name').fill('Version Fixture');
  await skills.getByLabel('Instructions').fill('Review the first version.');
  await skills.getByLabel(/Executable content requires/).check();
  await button('Create skill').click();
  await skills.getByRole('heading', { name: 'Version Fixture' }).waitFor();
  const first = (await api('/skills/version-fixture')).latest;
  const access = skills.getByRole('group', { name: 'Rhea access' });
  await button('Assign', access).click();
  await button('Approve this version', access).click();
  await access.getByText('Execution approved for this hash.').waitFor();
  assert.equal((await api('/agents/' + agent + '/skills')).items.find(item => item.slug === first.slug).hash, first.hash);
  const harnesses = skills.getByRole('group', { name: 'Version Fixture harnesses' });
  await button('Install in Claude', harnesses).waitFor();
  assert(await button('Install in Claude', harnesses).isDisabled());
  const second = await api('/skills/version-fixture', 'PUT', { files: {
    'SKILL.md': '---\nname: Version Fixture\ndescription: Review the second version.\nversion: 2.0.0\n---\n\nReview the changed instructions.\n',
    'scripts/run.sh': '#!/bin/sh\n',
  } });
  assert.notEqual(first.hash, second.hash);
  await button('Approve this version', access).waitFor();
  assert.equal((await api('/agents/' + agent + '/skills')).items.find(item => item.slug === first.slug).confirmed, false);

  await skills.getByText('Version history', { exact: true }).click();
  await skills.getByLabel('Compare version').selectOption(first.hash);
  await button('Compare versions').click();
  await skills.getByRole('heading', { name: 'Stored version', exact: true }).waitFor();
  await skills.getByText('Review the changed instructions.', { exact: false }).last().waitFor();
  await button('Restore version').click();
  await access.getByText('Execution approved for this hash.').waitFor();
  assert.equal((await api('/skills/version-fixture')).latest.hash, first.hash);
  await skills.getByText('Test skill', { exact: true }).click();
  await skills.getByLabel('Test agent').selectOption(agent);
  await skills.getByLabel('Test input').fill('Review fixture coverage.');
  const [response] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith('/skills/version-fixture/test')),
    button('Run test').click(),
  ]);
  assert.equal(response.status(), 200);
  const test = await response.json();
  assert.equal(test.hash, first.hash);
  assert.equal(test.delivered, false, 'fake engine does not advertise additionalDirectories');
  await skills.getByText('Version omitted from the test session.', { exact: true }).waitFor();
  await back();

  const folder = join(temp, 'settings-import');
  mkdirSync(folder);
  writeFileSync(join(folder, 'SKILL.md'), '---\nname: Imported Text Fixture\ndescription: Review only.\n---\n\nReview fixture documentation.\n');
  await add();
  await button('Import skill folder').click();
  await skills.getByLabel('Absolute folder path containing SKILL.md').fill(folder);
  await button('Import skill').click();
  await skills.getByRole('heading', { name: 'Imported Text Fixture' }).waitFor();
  await button('Disable skill').click();
  const importedHarnesses = skills.getByRole('group', { name: 'Imported Text Fixture harnesses' });
  await skills.getByText('Enable this text skill to install it in a harness.', { exact: true }).waitFor();
  assert(await button('Install in Claude', importedHarnesses).isDisabled());
  await button('Enable skill').click();
  await button('Disable skill').waitFor();
  await back();
  assert(observedPrivate);
  assert.equal(await button('Private Owner Fixture').count(), 0);
  await page.unroute(skillList);
  await add();
  await button('Discover in harnesses').click();
  await skills.getByRole('region', { name: 'Found in your harnesses' }).waitFor();
  await back();
  pass('Settings authored and imported skills, preserved exact-hash approval on restore, reviewed history and blocked invalid installs');
}
