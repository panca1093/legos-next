import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Locator } from '@playwright/test';
import { expect, send, test } from './studio';

const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
const report = { mcp: 'issue_report', args: { status: 'done', summary: 'Added the file' } };

test('goal: proposed, started, repaired after a failed check, read and accepted as a pull request', async ({ page, studio }) => {
  await studio.agent('Kai', 'Builder');
  studio.script([[{ text: 'Ready.' }], [
    { mcp: 'goal_propose', args: {
      title: 'Add a hello file', type: 'code', done_criteria: ['hello.txt exists with greeting'], limits: { minutes: 5, tokens: 100000 },
      checks: [{ kind: 'command', spec: { run: 'test -f hello.txt' } }],
      issues: [{ key: 'impl', agent: 'Kai', kind: 'edit', source: 'repo', title: 'Add a hello file', brief: 'Create hello.txt.' }],
    } },
    { text: 'Here is the plan for hello.txt.' },
  ]]);
  studio.script([[{ text: 'Ready for your review.' }]], 'Rhea/home if Task report for the owner');
  studio.script([[{ write: { path: 'wrong.txt', content: 'oops\n' } }, report]], 'Kai');
  studio.script([[{ write: { path: 'hello.txt', content: 'hello\n' } }, report]], 'Kai/home if Check failed');
  await studio.open(page);
  await studio.startSession(page, 'be ready');
  await expect(page.getByText('Ready.')).toBeVisible();

  await send(page, 'propose a hello file');
  const proposalReply = page.locator('.agent-message').filter({ hasText: 'Here is the plan for hello.txt.' });
  await expect(proposalReply.getByRole('button', { name: 'Start task' })).toBeVisible();
  await expect(page.locator('.chat-column header', { hasText: 'Legos' })).toHaveCount(0);
  await proposalReply.getByRole('button', { name: 'Start task' }).click();
  const reportReply = page.locator('.agent-message').filter({ hasText: 'Ready for your review.' });
  const accept = reportReply.getByRole('button', { name: 'Accept and open PR' });
  await expect(accept).toBeVisible({ timeout: 20_000 });
  await expect(page.getByRole('button', { name: 'Accept and open PR' })).toHaveCount(1);
  await expect(page.locator('.chat-column header', { hasText: 'Legos' })).toHaveCount(0);
  expect(studio.git('ls-remote', '--heads', 'origin').trim().split('\n')).toHaveLength(1);

  const [goal] = (await studio.api(`/spaces/${studio.space}/goals`)).items;
  const stray = join(studio.worktrees().at(-1)!, 'stray.txt');
  writeFileSync(stray, 'made after the checks\n');
  await page.getByRole('button', { name: 'Preview diff' }).first().click();
  const files = page.getByRole('combobox').filter({ hasText: 'hello.txt' });
  await expect(files).toBeVisible();
  await expect(files).not.toContainText('stray.txt');
  rmSync(stray);

  await page.getByRole('tab', { name: /be ready/ }).click();
  await accept.click();
  await expect(page.getByText('PR #42 opened').first()).toBeVisible();
  const { candidate } = await studio.api(`/goals/${goal.id}`);
  const pushed = studio.git('ls-remote', '--heads', 'origin', candidate.branch).split('\t')[0];
  expect(pushed).toBe(candidate.sha);
  expect(studio.git('ls-tree', '--name-only', pushed)).toContain('hello.txt');
  const asked = readFileSync(join(studio.dir, 'gh.log'), 'utf8').split('\n').filter((line) => line.startsWith('pr create'));
  expect(asked).toHaveLength(1);
  expect(asked[0]).toContain(candidate.branch);
});

test('goal: written on the page Tasks, paused, resumed and read job by job', async ({ page, studio }) => {
  const go = join(studio.dir, 'go');
  studio.script([[{ text: 'I read the shop.' }, { wait_for: go }, { mcp: 'issue_report', args: { status: 'done', summary: 'The shop sells tea' } }]]);
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  const todo = page.getByRole('region', { name: 'To do' });
  await todo.getByRole('textbox', { name: 'Add task' }).fill('Look at the names');
  await page.keyboard.press('Enter');
  await expect(todo.getByRole('button', { name: /Look at the names/ }).first()).toBeVisible();
  // Nobody has it yet, so the start asks for the rest first.
  await todo.getByRole('button', { name: 'Start' }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  await expect(editor.getByRole('alert')).toContainText('Choose who does it');
  await editor.getByRole('combobox', { name: 'Space and repository' }).fill('No repository');
  await page.keyboard.press('Enter');
  await editor.getByRole('radio', { name: /Rhea/ }).check();
  await editor.getByRole('textbox', { name: 'What should be done' }).click();
  await page.keyboard.type('All of them.');
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor).toBeHidden();
  await expect(todo.getByRole('combobox', { name: 'Agent of Look at the names' })).toHaveValue('Rhea');
  const [kept] = (await studio.api('/goals')).items;
  expect([kept.space_id, kept.issues[0].brief]).toEqual([studio.space, 'All of them.']);

  await page.getByRole('button', { name: 'New task' }).click();
  const drawer = page.getByRole('dialog', { name: 'New task' });
  await drawer.getByRole('button', { name: 'Add to list' }).click();
  await expect(drawer.getByRole('alert')).toHaveText('Write what should be done.');
  await drawer.getByLabel('Title').fill('Read the shop');
  await drawer.getByRole('textbox', { name: 'What should be done' }).click();
  await page.keyboard.type('- names');
  await page.keyboard.press('Enter');
  await page.keyboard.type('prices');
  await expect(drawer.getByRole('textbox', { name: 'What should be done' })).toHaveAttribute('data-value', '- names\n- prices');
  await drawer.locator('input[type=file]').first().setInputFiles({ name: 'prices.txt', mimeType: 'text/plain', buffer: Buffer.from('tea 12345') });
  await drawer.getByRole('radio', { name: /Read and report/ }).check();
  await drawer.getByRole('button', { name: 'Start now' }).click();
  await expect(drawer).toBeHidden();

  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Read the shop/ }).click();
  await expect(page.getByRole('heading', { name: 'Rhea is working' })).toBeVisible();
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect(page.getByRole('heading', { name: 'Pausing. Rhea finishes first' })).toBeVisible();
  writeFileSync(go, '');
  await expect(page.getByRole('heading', { name: 'Paused' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible();

  await expect(page.getByText('I read the shop.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Preview prices.txt' })).toBeVisible();
  await page.getByRole('button', { name: 'Tasks', exact: true }).last().click();
  // The owner wrote it, so there is no chat to open: Needs you leads to its page.
  await page.getByRole('button', { name: 'Needs you & activity' }).click();
  await page.getByRole('button', { name: /Read the shop.*waiting for your accept/ }).click();
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Done', exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'Accept findings' }).click();
  await expect(page.getByRole('heading', { name: 'Done', exact: true })).toBeVisible();
});

test('goal: a stuck agent asks the lead first, and the user only when it is stuck again', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const says = (status: string, words: string) => ({ mcp: 'issue_report', args: { status, ...(status === 'done' ? { summary: words } : { reason: words }) } });
  studio.script([[says('blocked', 'Which currency?')], [says('blocked', 'Which key?')], [says('done', 'The prices are in')]], 'Kai');
  studio.script([[says('done', 'Use rupiah')]], 'Rhea/home if Escalated approval request');
  const issues = [{ key: 'job', agent_id: kai.id, kind: 'read', title: 'Read the prices', brief: 'Read them.' }];
  await studio.api('/goals', { title: 'Read the prices', space_id: studio.space, checks: [], issues });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Read the prices/ }).click();
  await expect(page.getByRole('heading', { name: 'Blocked. It needs you' })).toBeVisible();
  const said = page.getByRole('region', { name: 'Activity' });
  await expect(said).toContainText(/Which currency\?.*Use rupiah.*Which key\?/s);
  await page.getByRole('textbox', { name: 'Answer Kai' }).fill('The blue one');
  await page.keyboard.press('Enter');
  await expect(said).toContainText('The prices are in');
});

test('goal: a new title or another space does not change what a task may do', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const [source] = (await studio.api(`/spaces/${studio.space}/sources`)).items;
  const issues = [{ key: 'job', agent_id: kai.id, kind: 'read', source_id: source.id, title: 'Read the shop', brief: 'Read it.' }];
  const { id } = await studio.api('/goals', { title: 'Read the shop', space_id: studio.space, checks: [], issues });
  const other = (await studio.api('/spaces', { name: 'Research' })).id;
  await studio.api('/agents', { name: 'Nova', role: 'Reader', engine_id: 'eng_codex', can_lead: true, character: 'flyer', space_ids: [other] });
  await studio.api(`/spaces/${studio.space}/routines`, { agent_id: kai.id, title: 'Nightly look', brief: 'Look.', cron: '0 2 * * *', enabled: false });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  const save = async () => { await editor.getByRole('button', { name: 'Save', exact: true }).click(); await expect(editor).toBeHidden(); };
  await page.getByRole('button', { name: 'Read the shop', exact: true }).hover();
  await page.getByRole('button', { name: 'Edit Read the shop' }).click();
  await editor.getByLabel('Title').fill('Read the whole shop');
  await save();
  const kept = await studio.api(`/goals/${id}`);
  expect([kept.title, kept.type, kept.issues[0].kind, kept.issues[0].source_id]).toEqual(['Read the whole shop', 'research', 'read', source.id]);

  // A schedule that is off stays off, also when it is made again elsewhere.
  await page.getByRole('region', { name: 'Scheduled' }).getByRole('button', { name: /^Nightly look/ }).click();
  await editor.getByRole('combobox', { name: 'Space and repository' }).fill('Research');
  await page.keyboard.press('Enter');
  await editor.getByRole('radio', { name: /Nova/ }).check();
  await save();
  const [moved] = (await studio.api(`/spaces/${other}/routines`)).items;
  expect([moved.title, moved.enabled]).toEqual(['Nightly look', false]);
  expect((await studio.api(`/spaces/${studio.space}/routines`)).items).toEqual([]);

  // Moving and renaming a multi-job task saves in one PATCH.
  const multi = await studio.api('/goals', {
    title: 'Two jobs', space_id: studio.space, checks: [],
    issues: [
      { key: 'one', agent_id: kai.id, kind: 'read', title: 'First', brief: 'First.' },
      { key: 'two', agent_id: kai.id, kind: 'read', title: 'Second', brief: 'Second.' },
    ],
  });
  let patches = 0;
  page.on('request', (req) => { if (req.method() === 'PATCH' && req.url().endsWith(`/goals/${multi.id}`)) patches++; });
  await page.getByRole('button', { name: /Two jobs/ }).first().hover();
  await page.getByRole('button', { name: 'Edit Two jobs' }).click();
  await editor.getByLabel('Title').fill('Two jobs moved');
  await editor.getByRole('combobox', { name: 'Space and repository' }).fill('Research');
  await page.keyboard.press('Enter');
  await save();
  const multiAfter = await studio.api(`/goals/${multi.id}`);
  expect([patches, multiAfter.space_id, multiAfter.title]).toEqual([1, other, 'Two jobs moved']);
});

test('goal: every check stays when a task is edited or moved', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  await studio.agent('Iris', 'Reviewer');
  const [source] = (await studio.api(`/spaces/${studio.space}/sources`)).items;
  const other = (await studio.api('/spaces', { name: 'Research' })).id;
  await studio.api('/agents', { name: 'Nova', role: 'Reader', engine_id: 'eng_codex', can_lead: true, character: 'flyer', space_ids: [other] });
  const command = (run: string, more = {}) => ({ kind: 'command', spec: { run, ...more } });
  const issues = [{ key: 'job', agent_id: kai.id, kind: 'edit', source_id: source.id, title: 'Write tea.txt', brief: 'Add it.' }];
  // A plan may name its reviewer by name.
  const checks = [command('npm test', { timeout_s: 9 }), command('npm run lint'), { kind: 'review', spec: { agent: 'iris' } }];
  const { id } = await studio.api('/goals', { title: 'Add tea', space_id: studio.space, checks, issues });
  const specs = async () => (await studio.api(`/goals/${id}`)).checks.map((check: { spec: unknown }) => check.spec);

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  await page.getByRole('button', { name: 'Add tea', exact: true }).hover();
  await page.getByRole('button', { name: 'Edit Add tea' }).click();
  await editor.getByLabel('Check, optional').fill('npm run test');
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor).toBeHidden();
  expect((await studio.api(`/goals/${id}`)).issues[0].title).toBe('Write tea.txt');

  await page.getByRole('button', { name: 'Edit Add tea' }).click();
  await editor.getByLabel('Title').fill('Add green tea');
  await editor.getByLabel('Check, optional').fill('npm run all');
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor).toBeHidden();
  expect(await specs()).toEqual([{ run: 'npm run all', timeout_s: 9 }, { run: 'npm run lint' }, { agent: 'iris' }]);
  expect((await studio.api(`/goals/${id}`)).issues[0].title).toBe('Write tea.txt');

  const where = page.getByRole('combobox', { name: 'Space and repository of Add green tea' });
  const move = async (to: string) => { await where.click(); await where.fill(to); await page.keyboard.press('Enter'); };
  await move('No repository');
  await expect.poll(specs).toEqual([{ agent: 'iris' }]);
  // Nobody of that name works there, so whoever reviews there is chosen when it runs.
  await move('Research');
  await expect.poll(specs).toEqual([{}]);
});

test('goal: a form that is older than the task saves nothing, and a review stays a review', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const job = (key: string, title: string, kind = 'read') => ({ key, agent_id: kai.id, kind, title, brief: `${title}.` });
  const made = await studio.api('/goals', { title: 'Look at tea', space_id: studio.space, checks: [], issues: [job('one', 'Look at tea')] });
  const review = await studio.api('/goals', { title: 'Judge the tea', space_id: studio.space, checks: [], issues: [job('one', 'Judge the tea', 'review')] });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  const edit = async (title: string, next: string) => {
    await page.getByRole('button', { name: title, exact: true }).hover();
    await page.getByRole('button', { name: `Edit ${title}` }).click();
    await editor.getByLabel('Title').fill(next);
  };
  await edit('Judge the tea', 'Judge all tea');
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor).toBeHidden();
  expect((await studio.api(`/goals/${review.id}`)).issues[0].kind).toBe('review');

  const place = page.getByRole('combobox', { name: 'Space and repository of Judge all tea' });
  await place.fill('repo');
  await page.keyboard.press('Enter');
  await expect.poll(async () => (await studio.api(`/goals/${review.id}`)).issues[0].source_id).toBeTruthy();
  expect((await studio.api(`/goals/${review.id}`)).type).toBe(review.type);

  await edit('Look at tea', 'Green tea');
  // Meanwhile the plan is made anew elsewhere.
  const seen = await studio.request(`/goals/${made.id}`);
  const plan = { title: 'Look at tea', checks: [], issues: [job('one', 'Black tea'), job('two', 'White tea')] };
  await studio.request(`/goals/${made.id}`, { method: 'PATCH', body: plan, match: seen.headers.get('etag')! });
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor.getByRole('alert')).toContainText('This task changed');
  const kept = await studio.api(`/goals/${made.id}`);
  expect(kept.issues.map((issue: { title: string }) => issue.title)).toEqual(['Black tea', 'White tea']);
});

test('goal: moving a schedule refuses a stale enabled flag', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const other = (await studio.api('/spaces', { name: 'Research' })).id;
  await studio.api('/agents', { name: 'Nova', role: 'Reader', engine_id: 'eng_codex', can_lead: true, character: 'flyer', space_ids: [other] });
  const routine = await studio.api(`/spaces/${studio.space}/routines`, { agent_id: kai.id, title: 'Nightly look', brief: 'Look.', cron: '0 2 * * *', enabled: true });
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('region', { name: 'Scheduled' }).getByRole('button', { name: /^Nightly look/ }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  await editor.getByRole('combobox', { name: 'Space and repository' }).fill('Research');
  await page.keyboard.press('Enter');
  await editor.getByRole('radio', { name: /Nova/ }).check();
  const path = `/routines/${routine.id}`;
  const match = (await studio.request(path)).headers.get('etag') || undefined;
  expect((await studio.request(path, { method: 'PATCH', body: { enabled: false }, match })).status).toBe(200);
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor.getByRole('alert')).toContainText('changed in the meantime');
  expect((await studio.api(path)).enabled).toBe(false);
  expect((await studio.api(`/spaces/${other}/routines`)).items).toEqual([]);
});

test('goal: a schedule or an offer that changed meanwhile is not written over, and nothing is lost on the way', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const rhea = (await studio.api('/agents')).items.find((agent: { name: string }) => agent.name === 'Rhea');
  const other = (await studio.api('/spaces', { name: 'Research' })).id;
  const zoe = await studio.api('/agents', { name: 'Zoe', role: 'Reader', engine_id: 'eng_codex', can_lead: true, character: 'flyer', space_ids: [other] });
  const patch = async (path: string, body: unknown) => {
    const match = (await studio.request(path)).headers.get('etag') || undefined;
    expect((await studio.request(path, { method: 'PATCH', body, match })).status).toBe(200);
  };
  const routine = await studio.api(`/spaces/${studio.space}/routines`, { agent_id: kai.id, title: 'Nightly look', brief: 'Look.', cron: '0 2 * * *' });
  const session = await studio.api(`/spaces/${studio.space}/sessions`, { mode: 'none', lead_agent_id: rhea.id });
  const offer = { chat_kind: 'session', chat_id: session.id, title: 'Audit the login', brief: 'Read it.', agent_id: zoe.id };
  const { id } = await studio.api('/handoffs', offer);
  const checks = [{ kind: 'command', spec: { run: 'npm test' } }, { kind: 'command', spec: { run: 'npm run lint' } }];
  const [source] = (await studio.api(`/spaces/${studio.space}/sources`)).items;
  const issues = [{ key: 'job', agent_id: kai.id, kind: 'edit', source_id: source.id, title: 'Add tea', brief: 'Add it.' }];
  const tea = await studio.api('/goals', { title: 'Add tea', space_id: studio.space, checks, issues });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  const save = () => editor.getByRole('button', { name: 'Save', exact: true }).click();
  const edit = async (title: string) => {
    await page.getByRole('main', { name: 'Tasks' }).getByRole('button', { name: title }).first().hover();
    await page.getByRole('button', { name: `Edit ${title}` }).click();
  };

  await edit('Nightly look');
  await patch(`/routines/${routine.id}`, { title: 'Nightly look', agent_id: kai.id, cron: '0 5 * * *' });
  await editor.getByLabel('Title').fill('Old words');
  await save();
  await expect(editor.getByRole('alert')).toContainText('changed in the meantime');
  expect((await studio.api(`/routines/${routine.id}`)).cron).toBe('0 5 * * *');
  await editor.getByRole('button', { name: 'Cancel' }).click();

  // An agent from outside the space is part of the offer and stays on screen.
  await expect(page.getByRole('combobox', { name: 'Agent of Audit the login' })).toHaveValue('Zoe');
  await edit('Audit the login');
  await expect(editor.getByRole('radio', { name: /Zoe/ })).toBeChecked();
  await patch(`/handoffs/${id}`, { brief: 'Read all of it.' });
  await editor.getByLabel('Title').fill('Old words');
  await save();
  await expect(editor.getByRole('alert')).toContainText('changed in the meantime');
  expect((await studio.api(`/handoffs/${id}`)).title).toBe('Audit the login');
  await editor.getByRole('button', { name: 'Cancel' }).click();

  // What a schedule cannot hold is said before it is saved.
  await edit('Add tea');
  await editor.getByRole('radio', { name: 'Every day' }).check();
  await expect(editor.getByRole('note')).toContainText('2 checks');
  await editor.getByRole('radio', { name: 'Once' }).check();
  await expect(editor.getByRole('note')).toBeHidden();
  await editor.getByRole('button', { name: 'Cancel' }).click();
  expect((await studio.api(`/goals/${tea.id}`)).checks).toHaveLength(2);
});

for (const [kind, repo] of [['read', false], ['review', false], ['review', true]] as const) test(`goal: a ${kind} task of a chat that moves to another space keeps its job and limits${repo ? ' with a new repository' : ''}`, async ({ page, studio }) => {
  await studio.agent('Kai', 'Builder');
  const other = (await studio.api('/spaces', { name: 'Research' })).id;
  await studio.api('/agents', { name: 'Nova', role: 'Reader', engine_id: 'eng_codex', can_lead: true, character: 'flyer', space_ids: [other] });
  if (repo) await studio.api(`/spaces/${other}/sources`, { kind: 'repo', name: 'samples', path: join(studio.dir, 'repo'), base_branch: 'main' });
  studio.script([[{ mcp: 'goal_propose', args: { title: 'Name the teas', type: 'doc', done_criteria: ['Every tea is named'], limits: { minutes: 7, tokens: 90000 }, checks: [{ kind: 'review', spec: {} }],
    issues: [{ key: 'one', agent: 'Kai', kind, title: 'Check every tea', brief: 'All of them.' }] } }]]);
  await studio.open(page);
  await studio.startSession(page, 'name them');
  await expect(page.getByRole('button', { name: 'Start task' })).toBeVisible();
  const [old] = (await studio.api('/goals')).items;

  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Name the teas' }).first().hover();
  await page.getByRole('button', { name: 'Edit Name the teas' }).click();
  const editor = page.getByRole('dialog', { name: 'Edit task' });
  await editor.getByRole('combobox', { name: 'Space and repository' }).fill(repo ? 'samples' : 'Research');
  await page.keyboard.press('Enter');
  await expect(editor.getByRole('note')).toContainText('does not hear the result');
  await editor.getByRole('radio', { name: /Nova/ }).check();
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editor).toBeHidden();
  const [moved] = (await studio.api(`/spaces/${other}/goals`)).items;
  expect([moved.title, moved.type, moved.limits]).toEqual(['Name the teas', 'doc', { minutes: 7, tokens: 90000 }]);
  expect(moved.done_criteria).toEqual(['Every tea is named']);
  expect((await studio.api(`/goals/${old.id}`)).status).toBe('discarded');
  expect([moved.issues[0].kind, moved.issues[0].title]).toEqual([kind, 'Check every tea']);
  expect(moved.checks.map((check: { kind: string }) => check.kind)).toEqual(['review']);
});

test('goal: the card in the chat and home say that a task is paused', async ({ page, studio }) => {
  const go = join(studio.dir, 'go');
  await studio.agent('Kai', 'Builder');
  const job = (key: string, blocked_by: string[]) => ({ key, agent: 'Kai', kind: 'read', title: `Part ${key}`, brief: 'Read it.', blocked_by });
  studio.script([[{ mcp: 'goal_propose', args: { title: 'Read the shop', type: 'research', done_criteria: ['Shop inventory summarized'], checks: [], issues: [job('one', []), job('two', ['one'])] } }]]);
  studio.script([[{ wait_for: go }, { mcp: 'issue_report', args: { status: 'done', summary: 'Read' } }]], 'Kai');
  await studio.open(page);
  await studio.startSession(page, 'read it');
  await page.getByRole('button', { name: 'Start task' }).click();
  const card = page.getByRole('region', { name: 'Read the shop' });
  await expect(card).toContainText('Working');
  const [{ id }] = (await studio.api('/goals')).items;
  await studio.request(`/goals/${id}/pause`, { method: 'POST' });
  await expect(card).toContainText('Paused');
  writeFileSync(go, '');
  await expect.poll(async () => (await studio.api(`/goals/${id}`)).issues[0].status).toBe('done');
  await expect(card).toContainText('Paused');
  await card.getByRole('button', { name: 'Open task' }).click();
  await expect(page.getByRole('heading', { name: 'Paused' })).toBeVisible();
});

// A check that keeps failing uses up the fix rounds: the task is blocked and none of its jobs is.
for (const way of ['Continue', 'Run again']) test(`goal: blocked by its check with no blocked job, ${way} goes on`, async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([[{ write: { path: 'hello.txt', content: 'hello\n' } }, report]], 'Kai');
  const cause = join(studio.dir, 'fixed');
  const [source] = (await studio.api(`/spaces/${studio.space}/sources`)).items;
  const issues = [{ key: 'job', agent_id: kai.id, kind: 'edit', source_id: source.id, title: 'Add a hello file', brief: 'Create hello.txt.' }];
  await studio.api('/goals', { title: 'Add a hello file', space_id: studio.space, checks: [{ kind: 'command', spec: { run: `test -f '${cause}'` } }], issues });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Add a hello file/ }).click();
  await expect(page.getByRole('heading', { name: 'Blocked. It needs you' })).toBeVisible({ timeout: 30_000 });
  writeFileSync(cause, '');
  if (way === 'Run again') await page.getByRole('tab', { name: 'Review' }).click();
  await page.getByRole('button', { name: way, exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible({ timeout: 20_000 });
});

for (const who of ['the lead that works alone', 'a worker whose lead cannot answer', 'a worker who finished while its lead cannot answer']) test(`goal: the question of ${who} stands under Needs you as its task`, async ({ page, studio }) => {
  const says = (status: string, words: string) => ({ mcp: 'issue_report', args: { status, ...(status === 'done' ? { summary: words } : { reason: words }) } });
  const alone = who.includes('alone');
  const worker = alone ? (await studio.api('/agents')).items.find(({ name }: { name: string }) => name === 'Rhea') : await studio.agent('Kai', 'Builder');
  const asks = who.includes('finished') ? [{ mcp: 'a2a_send', args: { type: 'ESCALATE_APPROVAL', to: 'user', summary: 'Which currency?' } }, says('done', 'Read them')] : [says('blocked', 'Which currency?')];
  studio.script([asks, [says('done', 'The prices are in')]], alone ? 'Rhea' : 'Kai');
  if (!alone) studio.script([[says('blocked', 'I do not know')]], 'Rhea/home if Escalated approval request');
  const issues = [{ key: 'job', agent_id: worker.id, kind: 'read', title: 'Compare the prices', brief: 'Read them.' }];
  await studio.api('/goals', { title: 'Compare the prices', space_id: studio.space, checks: [], issues });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Running' })).toContainText('Blocked');
  await page.getByRole('button', { name: 'Needs you & activity' }).click();
  const entry = page.getByRole('button', { name: alone ? /Compare the prices.*Which currency\?/ : /Compare the prices.*I do not know/ });
  await expect(entry).toBeVisible();
  await expect(page.getByText('ESCALATE_APPROVAL')).toHaveCount(0);
  await entry.click();
  await expect(page.getByRole('heading', { name: 'Blocked. It needs you' })).toBeVisible();
  await page.getByRole('textbox', { name: /^Answer/ }).fill('Rupiah');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible();
  const { items } = await studio.api('/questions');
  expect(items.filter(({ kind }: { kind?: string }) => kind === 'packet')).toEqual([]);
});

test('goal: the card in the chat goes on with a task that its check blocked', async ({ page, studio }) => {
  const cause = join(studio.dir, 'fixed');
  await studio.agent('Kai', 'Builder');
  studio.script([[{ mcp: 'goal_propose', args: { title: 'Add a hello file', type: 'code', done_criteria: ['hello.txt exists'], checks: [{ kind: 'command', spec: { run: `test -f '${cause}'` } }],
    issues: [{ key: 'job', agent: 'Kai', kind: 'edit', source: 'repo', title: 'Add a hello file', brief: 'Create hello.txt.' }] } }]]);
  studio.script([[{ write: { path: 'hello.txt', content: 'hello\n' } }, report]], 'Kai');
  studio.script([[{ text: 'The last check failed.' }]], 'Rhea/home if Inspect this stopped task');
  studio.script([[{ text: 'The checks passed.' }]], 'Rhea/home if Task report for the owner');
  await studio.open(page);
  const { id } = await studio.startSession(page, 'add a file');
  await page.getByRole('button', { name: 'Start task' }).click();
  const card = page.getByRole('region', { name: 'Add a hello file' }).first();
  await expect(card).toContainText('Blocked', { timeout: 30_000 });
  const messages = async () => JSON.stringify(await studio.api(`/sessions/${id}/messages`));
  expect(await messages()).not.toMatch(/Needs you:|Retrying |The last check failed/);
  await page.getByRole('button', { name: 'Needs you & activity' }).click();
  await page.getByRole('button', { name: /^Add a hello file/ }).first().click();
  await expect(page.getByRole('region', { name: 'Activity' })).toContainText('The last check failed.');
  await page.getByRole('tab', { name: /add a file/ }).click();
  writeFileSync(cause, '');
  await card.getByRole('button', { name: 'Continue', exact: true }).click();
  await expect(page.locator('.agent-message')).toContainText(['The checks passed.']);
  expect(await messages()).not.toMatch(/Needs you:|Retrying |The last check failed/);
  await expect(page.getByRole('button', { name: 'Accept and open PR' })).toBeVisible({ timeout: 20_000 });
});

test('goal: a turn that broke offers to try again, and asks for no answer', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  studio.script([[{ text: 'Hm.' }], [report]], 'Kai');
  await studio.api('/goals', { title: 'Read the shop', space_id: studio.space, checks: [], issues: [{ key: 'job', agent_id: kai.id, kind: 'read', title: 'Read the shop', brief: 'Read it.' }] });
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Read the shop/ }).click();
  await expect(page.getByRole('heading', { name: 'Blocked. It needs you' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: /^Answer/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Try again', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible();
});

test('goal: a task that cannot go on says so and offers nothing that does not help', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const { issues: [job] } = await studio.api('/goals', { title: 'Read the shop', space_id: studio.space, checks: [], issues: [{ key: 'job', agent_id: kai.id, kind: 'read', title: 'Read the shop', brief: 'Read it.' }] });
  await studio.api(`/issues/${job.id}/cancel`, {});
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Read the shop/ }).click();
  await expect(page.getByRole('heading', { name: 'Blocked. It cannot go on' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Continue/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible();
});

test('goal: a review that nobody could do goes on when an agent joins, without a reload', async ({ page, studio }) => {
  const go = join(studio.dir, 'go');
  const small = (await studio.api('/spaces', { name: 'Small' })).id;
  const reader = (name: string) => studio.api('/agents', { name, role: 'Reader', engine_id: 'eng_codex', character: 'maker', space_ids: [small] });
  const kai = await reader('Kai');
  studio.script([[{ wait_for: go }, report]], 'Kai');
  studio.script([[report]], 'Nova');
  const { id } = await studio.api('/goals', { title: 'Read the shop', space_id: small, checks: [{ kind: 'review', spec: {} }], issues: [{ key: 'job', agent_id: kai.id, kind: 'read', title: 'Read the shop', brief: 'Read it.' }] });
  await studio.api(`/goals/${id}/start`, {});
  const etag = (await studio.request(`/agents/${kai.id}`)).headers.get('etag')!;
  await studio.request(`/agents/${kai.id}`, { method: 'PATCH', match: etag, body: { space_ids: [studio.space] } });
  writeFileSync(go, '');

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Read the shop/ }).first().click();
  await expect(page.getByRole('heading', { name: 'Blocked. It cannot go on' })).toBeVisible();
  await expect(page.getByText('Nobody in this space can review')).toBeVisible();
  await reader('Nova');
  await page.getByRole('button', { name: 'Continue', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible();
});

for (const via of ['Tasks', 'Progress']) test(`goal: opening the second asking job from ${via} sends the answer only to that job`, async ({ page, studio }) => {
  const [lead] = (await studio.api('/agents')).items;
  const path = `/agents/${lead.id}`;
  const match = (await studio.request(path)).headers.get('etag')!;
  expect((await studio.request(path, { method: 'PATCH', match, body: { can_receive: false } })).ok).toBe(true);
  const issues = [];
  for (const [name, item] of [['Kai', 'key'], ['Iris', 'door']]) {
    const agent = await studio.agent(name, 'Builder');
    studio.script([[{ mcp: 'issue_report', args: { status: 'blocked', reason: `Which ${item}?` } }], [report]], name);
    issues.push({ key: item, agent_id: agent.id, kind: 'read', title: `Choose a ${item}`, brief: 'Choose one.' });
  }
  const { id } = await studio.api('/goals', { title: 'Get inside', space_id: studio.space, checks: [], issues });
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Running' })).toContainText('Blocked');
  await page.getByRole('button', { name: 'Jobs of Get inside' }).click();
  await page.getByRole('button', { name: 'Choose a door' }).click();
  const iris = page.getByRole('textbox', { name: 'Answer Iris' });
  await iris.fill('The red door');
  if (via === 'Progress') {
    await page.getByRole('button', { name: /^For ·/ }).click();
    await page.getByRole('menuitemradio', { name: /Which key/ }).click();
    await expect(page.getByRole('textbox', { name: 'Answer Kai' })).toBeVisible();
    await page.getByRole('tab', { name: 'Progress' }).click();
    await page.getByRole('button', { name: /Choose a door/ }).click();
    await expect(iris).toHaveAttribute('data-value', 'The red door');
  }
  await iris.press('Enter');
  const jobs = async () => (await studio.api(`/goals/${id}`)).issues;
  await expect.poll(async () => (await jobs())[1].brief).toContain('The red door');
  expect((await jobs())[0].brief).not.toContain('The red door');
});

test('goal: two asking jobs of the same agent are distinguished in For and only the chosen job receives the answer', async ({ page, studio }) => {
  const [lead] = (await studio.api('/agents')).items;
  const path = `/agents/${lead.id}`;
  const match = (await studio.request(path)).headers.get('etag')!;
  expect((await studio.request(path, { method: 'PATCH', match, body: { can_receive: false } })).ok).toBe(true);
  const kai = await studio.agent('Kai', 'Builder');
  const ask = { mcp: 'issue_report', args: { status: 'blocked', reason: 'Which currency?' } };
  studio.script([[ask], [ask], [report]], 'Kai');
  const issues = [
    { key: 'old', agent_id: kai.id, kind: 'read', title: 'Compare old prices', brief: 'Read old.' },
    { key: 'new', agent_id: kai.id, kind: 'read', title: 'Compare new prices', brief: 'Read new.' },
  ];
  const { id } = await studio.api('/goals', { title: 'Compare prices', space_id: studio.space, checks: [], issues });
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Running' })).toContainText('Blocked');
  await page.getByRole('button', { name: 'Jobs of Compare prices' }).click();
  await page.getByRole('button', { name: 'Compare old prices' }).click();
  await expect(page.getByRole('textbox', { name: 'Answer Compare old prices' })).toBeVisible();
  await page.getByRole('button', { name: /^For ·/ }).click();
  await expect(page.getByRole('menuitemradio', { name: /Which currency\?.*Compare old prices/ })).toBeVisible();
  await page.getByRole('menuitemradio', { name: /Which currency\?.*Compare new prices/ }).click();
  const box = page.getByRole('textbox', { name: 'Answer Compare new prices' });
  await expect(box).toBeVisible();
  await box.fill('Rupiah');
  await box.press('Enter');
  const jobs = async () => (await studio.api(`/goals/${id}`)).issues;
  await expect.poll(async () => (await jobs())[1].brief).toContain('Rupiah');
  expect((await jobs())[0].brief).not.toContain('Rupiah');
});

test('goal: written to while it works, with a file; queued until read, then before the answer', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const done = (summary: string) => ({ mcp: 'issue_report', args: { status: 'done', summary } });
  const long = 'x'.repeat(300);
  studio.script([[{ text: 'Starting.' }, studio.hold('never')]], 'Kai');
  studio.script([[done('Reviewed')]]);
  const issues = [{ key: 'one', agent_id: kai.id, kind: 'read', title: 'Read the prices', brief: 'Read them.' }, { key: 'two', agent_id: (await studio.api('/agents')).items[0].id, kind: 'read', title: 'Sum them up', brief: 'Sum.', blocked_by: ['one'] }];
  const attachments = [{ name: 'menu.png', kind: 'file', files: [{ path: 'menu.png', data: PNG }] }];
  await studio.api('/goals', { title: 'Prices', space_id: studio.space, checks: [], issues, attachments });

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByText('Prices', { exact: true }).click();
  const said = page.getByRole('region', { name: 'Activity' });
  await page.getByRole('tab', { name: 'Activity' }).click();
  await expect(said).toContainText('Starting.');
  // The first turn never ends by itself: only the shortcut brings the next one, whose engine starts its script again.
  studio.script([[{ text: 'Looking.' }, studio.hold('go'), done('First look')], [{ text: 'Now with the cap.' }, studio.hold('again'), { text: ' All of it.' }, done('Capped')]], 'Kai');
  await page.getByRole('textbox', { name: 'Message Kai' }).fill('Read the menu first');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(said).toContainText(/Read the menu first.*Looking\./s);

  // Sent while Progress is open: the page goes to the message.
  await page.getByRole('tab', { name: 'Progress' }).click();
  await page.locator('.task-write input[type=file]').first().setInputFiles([{ name: 'cap.txt', mimeType: 'text/plain', buffer: Buffer.from('cap 100') }, { name: 'cap.png', mimeType: 'image/png', buffer: Buffer.from(PNG, 'base64') }]);
  // A picture is really drawn: in the head of the task, the editor, a message and the dialog.
  const drawn = (picture: Locator) => expect.poll(() => picture.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
  await drawn(page.getByRole('button', { name: 'Preview menu.png' }).locator('img'));
  await drawn(page.locator('.task-write').getByRole('button', { name: 'Preview cap.png' }).locator('img'));
  await page.getByRole('textbox', { name: 'Message Kai' }).fill(`Mind the cap\n\n\`\`\`\n${long}\n\`\`\``);
  await page.keyboard.press('Enter');
  const waiting = said.getByRole('group', { name: 'Queued message' });
  await expect(waiting).toContainText('Mind the cap');
  await expect(waiting).toBeInViewport();
  await expect(page.getByRole('textbox', { name: 'Message Kai' })).toHaveAttribute('data-value', '');

  await page.setViewportSize({ width: 390, height: 760 });
  expect(await page.locator('.task-scroll').evaluate((box) => box.scrollWidth - box.clientWidth)).toBe(0);
  await page.getByRole('button', { name: 'Wrap long lines' }).click();
  await expect(page.getByRole('button', { name: 'Wrap long lines' })).toHaveAttribute('aria-pressed', 'false');
  expect(await page.locator('.task-scroll').evaluate((box) => box.scrollWidth - box.clientWidth)).toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });

  await waiting.getByRole('button', { name: 'Preview cap.txt' }).click();
  await expect(page.getByRole('dialog', { name: 'cap.txt' })).toContainText('cap 100');
  await page.keyboard.press('Escape');
  await drawn(waiting.getByRole('button', { name: 'Preview cap.png' }).locator('img'));
  // A picture that is drawn late makes the page longer, and the page still follows.
  await waiting.locator('img').evaluate((image) => { image.style.height = '500px'; image.style.maxHeight = 'none'; image.dispatchEvent(new Event('load')); });
  await expect.poll(() => page.locator('.task-scroll').evaluate((box) => Math.round(box.scrollHeight - box.scrollTop - box.clientHeight))).toBeLessThan(80);

  // The next turn reads it; its answer comes piece by piece, also across a restart of the page.
  studio.release('go');
  await expect(said).toContainText('Now with the cap.');
  await expect(waiting).toBeHidden();
  const inOrder = /Looking\..*Mind the cap.*Now with the cap\./s;
  await expect(said).toContainText(inOrder);
  await page.reload();
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByText('Prices', { exact: true }).click();
  await page.getByRole('tab', { name: 'Activity' }).click();
  await expect(said).toContainText(inOrder);
  studio.release('again');
  await expect(said).toContainText('Now with the cap. All of it.');
  await expect(said.getByText('Mind the cap')).toHaveCount(1);
  await expect(said.getByText(/Now with the cap/)).toHaveCount(1);
  await expect(said.getByRole('button', { name: 'Preview cap.txt' })).toBeVisible();
  const sent = said.getByRole('button', { name: 'Preview cap.png' });
  await drawn(sent.locator('img'));
  await sent.click();
  await drawn(page.getByRole('dialog', { name: 'cap.png' }).locator('img'));
});

test('goal: acceptance criteria stand under Done when on cards and task pages, above checks, or say No criteria written', async ({ page, studio }) => {
  await studio.agent('Kai', 'Builder');
  studio.script([[
    { mcp: 'goal_propose', args: {
      title: 'Audit tea prices', type: 'research',
      done_criteria: ['Every tea has a price', 'Currency is noted'],
      checks: [],
      issues: [{ key: 'read', agent: 'Kai', kind: 'read', title: 'Read menu', brief: 'Read all prices.' }],
    } },
    { mcp: 'goal_propose', args: {
      title: 'Add price list', type: 'code',
      done_criteria: ['prices.md lists all teas'],
      checks: [{ kind: 'command', spec: { run: 'test -f prices.md' } }],
      issues: [{ key: 'edit', agent: 'Kai', kind: 'edit', source: 'repo', title: 'Write prices.md', brief: 'Create prices.md.' }],
    } },
    { text: 'Proposed both tasks.' },
  ]]);

  await studio.open(page);
  await studio.startSession(page, 'propose both tasks');
  await expect(page.getByText('Proposed both tasks.')).toBeVisible();

  // A-C2: read-only task without checks shows its acceptance criteria under Done when on its card.
  const readCard = page.getByRole('region', { name: 'Audit tea prices' });
  await expect(readCard).toContainText(/Done when.*Every tea has a price.*Currency is noted/s);

  // A-C3: task with criteria and checks shows both under Done when, criteria above checks.
  const codeCard = page.getByRole('region', { name: 'Add price list' });
  await expect(codeCard).toContainText(/Done when.*prices\.md lists all teas.*test -f prices\.md/s);

  // Open both on the task page via Tasks to verify TaskPage shows Done when above Checks.
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('region', { name: 'To do' }).getByRole('button', { name: 'Audit tea prices', exact: true }).click();
  const readDoneWhen = page.getByRole('region', { name: 'Done when' });
  await expect(readDoneWhen).toContainText(/Every tea has a price.*Currency is noted/s);

  await page.getByRole('button', { name: 'Tasks', exact: true }).last().click();
  await page.getByRole('region', { name: 'To do' }).getByRole('button', { name: 'Add price list', exact: true }).click();
  const codeDoneWhen = page.getByRole('region', { name: 'Done when' });
  await expect(codeDoneWhen).toContainText('prices.md lists all teas');
  await page.getByRole('tab', { name: 'Review' }).click();
  await expect(page.getByRole('region', { name: 'Review' })).toContainText('test -f prices.md');
  const doneWhenBox = await codeDoneWhen.boundingBox();
  const reviewBox = await page.getByRole('region', { name: 'Review' }).boundingBox();
  expect(doneWhenBox!.y).toBeLessThan(reviewBox!.y);

  // A-C6: one line written by the owner shows No criteria written without forcing criteria.
  await page.getByRole('button', { name: 'Tasks', exact: true }).last().click();
  const todo = page.getByRole('region', { name: 'To do' });
  await todo.getByRole('textbox', { name: 'Add task' }).fill('Check supplier hours');
  await page.keyboard.press('Enter');
  await todo.getByRole('button', { name: 'Check supplier hours', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Done when' })).toContainText('No criteria written');
});

test('goal: context popover under the composer shows per-job context, cache and tokens and fits at 390 px in light and dark', async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const iris = await studio.agent('Iris', 'Reviewer');
  studio.script([[
    { tool: { sessionUpdate: 'usage_update', used: 33105, size: 258400 } },
    { mcp: 'issue_report', args: { status: 'done', summary: 'Rules checked.' } },
    { usage: { inputTokens: 33045, outputTokens: 56, totalTokens: 65685, cachedReadTokens: 32584 } },
  ]], 'Kai');
  studio.script([[
    { tool: { sessionUpdate: 'usage_update', size: 200000 } },
    { mcp: 'issue_report', args: { status: 'done', summary: 'Texts checked.' } },
    { usage: { inputTokens: 800, outputTokens: 200, totalTokens: 1000 } },
  ]], 'Iris');

  const { id } = await studio.api('/goals', {
    title: 'Measure tokens',
    space_id: studio.space,
    checks: [],
    issues: [
      { key: 'rules', agent_id: kai.id, kind: 'read', title: 'Check rules', brief: 'Read rules.' },
      { key: 'texts', agent_id: iris.id, kind: 'read', title: 'Check texts', brief: 'Read texts.' },
    ],
  });
  await studio.api(`/goals/${id}/start`, {});
  await expect.poll(async () => (await studio.api(`/goals/${id}`)).status).toBe('review');

  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /^Measure tokens/ }).click();

  const trigger = page.locator('.task-page .lx-ctx-trigger');
  await expect(trigger).toBeVisible();
  await trigger.click();
  const panel = page.getByRole('dialog', { name: 'Task tokens and context' });
  await expect(panel).toContainText('Check rules');
  await expect(panel).toContainText('Context 33.1k / 258k (13%)');
  await expect(panel).toContainText('Cache 50%');
  await expect(panel).toContainText('36,359');
  await expect(panel).toContainText('Check texts');
  await expect(panel).toContainText('Context unknown / 200k');
  await expect(panel).toContainText('Cache unknown');
  await expect(panel).toContainText('1,000');

  // Expand a job row to inspect its own breakdown.
  await panel.locator('.lx-ctx-job-btn').first().click();
  await expect(panel).toContainText('Cached tokens');
  await expect(panel).toContainText('Uncached input');

  // U-C8: fits at 390 px in both light and dark with nothing wider than the page.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    const box = await panel.boundingBox();
    expect(box, colorScheme).not.toBeNull();
    expect(box!.x, colorScheme).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width, colorScheme).toBeLessThanOrEqual(390);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    expect(overflow, colorScheme).toBe(0);
  }
});

for (const route of ['card', 'Now']) test(`goal: lead repair stays in Activity until the owner retries via ${route}`, async ({ page, studio }) => {
  const kai = await studio.agent('Kai', 'Builder');
  const { id, issues: [job] } = await studio.api('/goals', {
    title: 'Check CSV exports', space_id: studio.space, checks: [],
    issues: [{ key: 'csv', agent_id: kai.id, kind: 'read', title: 'Export tests', brief: 'Run the export tests.' }],
  });
  studio.script([[{ text: 'The connection timed out.' }, { usage: { totalTokens: 135 } }], [report]], 'Kai');
  studio.script([[
    { text: 'The test server is responding again.' }, studio.hold('explain'),
    { mcp: 'propose_repair', args: { kind: 'retry', blocker_id: `${job.id}:failed` } },
    { usage: { totalTokens: 237 } },
  ]]);
  studio.script([[{ text: 'The last log shows a timeout.' }, { usage: { totalTokens: 521 } }]], 'Rhea/home if Which log?');
  await studio.open(page);
  await page.getByRole('button', { name: 'Tasks', exact: true }).click();
  await page.getByRole('button', { name: 'Start', exact: true }).click();
  await page.getByRole('region', { name: 'Running' }).getByRole('button', { name: /Check CSV exports/ }).click();
  const activity = page.getByRole('region', { name: 'Activity' });
  const repair = activity.getByRole('region', { name: 'Proposed repair' });
  await expect(activity).toContainText('The test server is responding again.');
  const ask = page.getByRole('textbox', { name: 'Message Rhea' });
  if (route === 'card') {
    await ask.fill('Which log?');
    await ask.press('Enter');
    await expect(activity).toContainText('Queued');
  }
  studio.release('explain');
  if (route === 'Now') {
    await expect(repair).toContainText('Needs you');
    await ask.fill('Which log?');
    await ask.press('Enter');
  }
  await expect(activity).toContainText(/Which log\?.*The last log shows a timeout\./s);
  await expect(activity).not.toContainText('Queued');
  await expect(repair).toContainText('Kai');
  await expect(activity.getByRole('article').filter({ hasText: 'The test server is responding again.' }).getByRole('region', { name: 'Proposed repair' })).toBeVisible();
  await expect(activity.getByRole('button', { name: /Tokens: 758/ })).toBeVisible();
  await expect(page.locator('.task-write').getByRole('button', { name: /Tokens: 135/ })).toBeVisible();
  const read = () => studio.api(`/goals/${id}`);
  expect((await read()).phase).toBe('blocked');
  const approve = repair.getByRole('button', { name: 'Try again' });
  if (route === 'card') await approve.click();
  else {
    const repairId = (await read()).looks[0].repair.id as string;
    await page.getByRole('region', { name: 'Now' }).getByRole('button', { name: 'Try again' }).click();
    await expect(repair).toContainText('Outdated');
    const stale = await studio.request(`/goals/${id}/repairs/${repairId}`, { method: 'POST' });
    expect(stale.status).toBe(409);
  }
  await expect(page.getByRole('heading', { name: 'Ready. The decision is yours' })).toBeVisible();
  await expect(repair).toContainText(route === 'card' ? 'Applied' : 'Outdated');
  await expect(repair.getByRole('button')).toHaveCount(0);
  expect((await read()).issues).toMatchObject([{ id: job.id, status: 'done', attempt: 2 }]);
});

test('goal: declining a proposal posts no second message and Legos never signs the thread', async ({ page, studio }) => {
  await studio.agent('Kai', 'Builder');
  studio.script([[
    { mcp: 'goal_propose', args: {
      title: 'Skip this task', type: 'research', done_criteria: ['Checked'],
      issues: [{ key: 'r', agent: 'Kai', kind: 'read', title: 'Read', brief: 'Read.' }],
    } },
    { text: 'I can run this research if you want.' },
  ]]);
  await studio.open(page);
  await studio.startSession(page, 'propose something');
  const reply = page.locator('.agent-message').filter({ hasText: 'I can run this research if you want.' });
  await expect(reply.getByRole('button', { name: 'Discard' })).toBeVisible();
  await reply.getByRole('button', { name: 'Discard' }).click();
  await expect(reply).toContainText('Discarded');
  await expect(page.getByText('Skip this task: declined')).toHaveCount(0);
  await expect(page.locator('.chat-column header', { hasText: 'Legos' })).toHaveCount(0);
});
