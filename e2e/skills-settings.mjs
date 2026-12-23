import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export async function exerciseSkillLibrary({ page, api, temp, pass }) {
  const skills = page.getByRole('region', { name: 'Skills', exact: true });
  const button = (name, within = skills) => within.getByRole('button', { name, exact: true });
  const way = (label) => skills.getByRole('button', { name: new RegExp('^' + label) });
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
  await way('Write one').click();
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
  await way('Import a folder').click();
  await skills.getByLabel('Absolute folder path containing SKILL.md').fill(folder);
  await button('Import skill').click();
  await skills.getByRole('heading', { name: 'Imported Text Fixture' }).waitFor();
  await button('Assign', access).click();
  await access.getByText('Execution approval is unnecessary for text skills.').waitFor();
  await button('Disable skill').click();
  await access.getByText('Skill disabled.').waitFor();
  await button('Unassign', access).waitFor();
  const importedHarnesses = skills.getByRole('group', { name: 'Imported Text Fixture harnesses' });
  await skills.getByText('Enable this text skill to install it in a harness.', { exact: true }).waitFor();
  assert(await button('Install in Claude', importedHarnesses).isDisabled());
  await button('Enable skill').click();
  await button('Disable skill').waitFor();
  await access.getByText('Execution approval is unnecessary for text skills.').waitFor();
  await button('Unassign', access).waitFor();
  pass('Assigned text skill retains its agent through disable and re-enable');
  await exerciseStaleSkillAssignment({ page, api, access, agent, pass });
  const path = '/skills/imported-text-fixture';
  const grant = skills.getByRole('combobox', { name: 'Studio grant for Rhea', exact: true });
  await page.route('**/api/v1' + path, async (route) => {
    if (route.request().method() === 'PATCH') {
      await api(path, 'PATCH', { scope: { harnesses: 'all', agents: { kai: 'exclude' } } });
    }
    await route.continue();
  });
  const [saved] = await Promise.all([
    page.waitForResponse((res) => res.url().endsWith(path) && res.request().method() === 'PATCH'),
    grant.selectOption('include'),
  ]);
  assert.equal(saved.status(), 200);
  assert.deepEqual((await saved.json()).scope.agents, { kai: 'exclude', [agent]: 'include' });
  await page.unroute('**/api/v1' + path);
  pass('Changing a skill grant preserves a concurrent exclusion for another agent');
  await back();
  assert(observedPrivate);
  await way('Version Fixture,').waitFor();
  assert.equal(await way('Private Owner Fixture').count(), 0);
  await page.unroute(skillList);
  await add();
  await way('Find on this').click();
  await skills.getByRole('region', { name: /^On this (computer|server)$/ }).waitFor();
  await back();
  pass('Settings authored and imported skills, preserved exact-hash approval on restore, reviewed history and blocked invalid installs');
  await exerciseAssignedSkillLinks({ page, api, pass });
}

async function exerciseStaleSkillAssignment({ page, api, access, agent, pass }) {
  const slug = 'imported-text-fixture';
  const path = `/agents/${agent}`;
  const agentRoute = `**/api/v1${path}`;
  const { latest } = await api(`/skills/${slug}`);
  const { skills } = await api(path);
  const otherSkills = skills.filter((entry) => entry !== slug);
  const pinnedSkills = [...otherSkills, `${slug}@${latest.hash}`];

  async function clickWithConcurrentChange(action, nextSkills) {
    await page.route(agentRoute, async (route) => {
      const fresh = await route.fetch();
      assert.equal(fresh.status(), 200);
      const changed = await route.fetch({
        method: 'PATCH',
        headers: { ...await route.request().allHeaders(), 'If-Match': fresh.headers().etag, 'Content-Type': 'application/json' },
        postData: { skills: nextSkills },
      });
      assert.equal(changed.status(), 200, 'apply concurrent skill assignment');
      await route.continue();
    }, { times: 1 });
    await access.getByRole('button', { name: action, exact: true }).click();
    await access.getByRole('button', { name: /^(Assign|Unassign)$/ }).and(page.locator(':enabled')).waitFor();
    assert.deepEqual((await api(path)).skills, nextSkills, `stale ${action} preserves the current assignments`);
  }

  await clickWithConcurrentChange('Unassign', otherSkills);
  await clickWithConcurrentChange('Assign', pinnedSkills);
  await access.getByText(/Pinned to/).waitFor();
  await access.getByRole('button', { name: 'Unassign', exact: true }).click();
  await access.getByRole('button', { name: 'Assign', exact: true }).waitFor();
  assert.deepEqual((await api(path)).skills, otherSkills, 'Unassign removes only the selected pinned skill');
  pass('Stale skill actions preserve concurrent removals and pinned assignments');
}

async function exerciseAssignedSkillLinks({ page, api, pass }) {
  const skillName = 'Version Fixture';
  const skills = page.getByRole('region', { name: 'Skills', exact: true });
  const settingsNav = page.getByRole('navigation', { name: 'Settings sections' });
  const panel = page.getByRole('dialog', { name: 'Rhea settings', exact: true });
  const appSkills = panel.getByRole('region', { name: 'Apps & skills', exact: true });
  const skill = appSkills.getByRole('region', { name: skillName, exact: true });
  const button = (name, within = page) => within.getByRole('button', { name, exact: true });
  const viewTools = button('View Rhea’s tools', skills);
  const manage = button(`Manage ${skillName} in Studio`, skill);
  const heading = skills.getByRole('heading', { name: skillName, exact: true });
  const grant = skills.getByRole('combobox', { name: 'Studio grant for Rhea', exact: true });
  const waitFocused = (locator) => locator.and(page.locator(':focus')).waitFor();
  const version = (await api('/skills/version-fixture')).latest.hash;

  const row = skills.getByRole('button', { name: new RegExp('^' + skillName + ',') });
  await row.click();
  await viewTools.click();
  await skill.getByText(/Shared assignment/).waitFor();
  await skill.getByText(version, { exact: true }).waitFor();
  await waitFocused(manage);
  await manage.click();
  await panel.waitFor({ state: 'hidden' });
  await heading.waitFor();
  await waitFocused(viewTools);
  pass('Studio → assigned skill in Rhea’s tools → Studio restores the same resource and agent row');

  await button('General', settingsNav).click();
  await button('View organization').click();
  await page.getByRole('tab', { name: /^Agent roster/ }).click();
  await button('Open Rhea').click();
  const inspector = page.getByLabel('Rhea inspector', { exact: true });
  await button('Rhea settings', inspector).click();
  await button('Apps & skills', panel.getByRole('navigation', { name: 'Agent settings sections' })).click();
  await manage.click();
  await heading.waitFor();
  await waitFocused(grant);
  await button('Back from settings').click();
  await waitFocused(manage);
  await button('Close agent settings', panel).click();
  await button('Settings', page.getByRole('navigation', { name: 'Primary navigation' })).click();
  await button('Skills', settingsNav).click();
  await row.waitFor();
  pass('Rhea’s assigned skill → Studio → Rhea restores the selected skill and keyboard focus');
}
