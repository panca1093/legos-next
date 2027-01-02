import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { Schema } from './client.ts';
import type { Message } from './conversations.ts';
import { afterSent, cronOf, graph, jobUsage, keyOf, queued, repairMeta, repeatOf, steps, targetOf, taskOf, tasksOf, threads, titleOf, unready, whenOf, type Run, type Target } from './tasks.ts';
import { applyRun, loaded, unread } from './talk.ts';

const issue = (key: string, more: Partial<Schema['Issue']> = {}): Schema['Issue'] => ({ id: `iss_${key}`, key, agent_id: `agt_${key}`, kind: 'edit', title: key, brief: `Do ${key}`, status: 'todo', blocked_by: [], ...more });
const goal = (more: Partial<Schema['Goal']> = {}): Schema['Goal'] => ({ id: 'gol_1', title: 'Coupons', status: 'running', phase: 'working', proposed_by: 'agt_lead', issues: [issue('code')], checks: [], ...more });
const handoff = (more: Partial<Schema['Handoff']> = {}): Schema['Handoff'] => ({
  id: 'hof_1', chat_id: 'c', chat_kind: 'session', chat_external_id: 'ses_from', engine_id: 'eng', engine_name: 'Codex', title: 'Audit', brief: 'Read it', created_at: '2026-01-01T00:00:00Z',
  agent: { id: 'agt_iris', name: 'Iris', role: 'Reviewer', engine_id: 'eng', engine_name: 'Codex', placement: 'in_space' }, state: 'accepted', status: 'working', ...more,
});

it('gives goals and handoffs the four stages of the board', () => {
  const cases: [string, ReturnType<typeof taskOf>, string, string][] = [
    ['proposed', taskOf(goal({ status: 'proposed', phase: null })), 'planned', 'Planned'],
    ['running', taskOf(goal()), 'working', 'Working'],
    ['checking', taskOf(goal({ phase: 'checking' })), 'working', 'Checking'],
    ['paused', taskOf(goal({ paused: true })), 'working', 'Paused'],
    ['blocked', taskOf(goal({ phase: 'blocked', reason: 'Why' })), 'needs', 'Blocked'],
    ['blocked and paused', taskOf(goal({ phase: 'blocked', paused: true })), 'needs', 'Blocked'],
    ['review', taskOf(goal({ status: 'review', phase: null })), 'needs', 'Ready for you'],
    ['done', taskOf(goal({ status: 'done', phase: null })), 'done', 'Done'],
    ['stopped', taskOf(goal({ status: 'discarded', outcome: 'cancelled', phase: null })), 'done', 'Stopped'],
    ['offered', taskOf(handoff({ state: 'pending', status: null })), 'planned', 'Planned'],
    ['handed off', taskOf(handoff()), 'working', 'Working'],
    ['handoff failed', taskOf(handoff({ status: 'failed', error: 'Stopped' })), 'needs', 'Failed'],
    ['handoff done', taskOf(handoff({ status: 'done' })), 'done', 'Done'],
  ];
  for (const [name, task, column, label] of cases) assert.deepEqual([task.column, task.label], [column, label], name);
});

it('lists what is or was wanted, not what was refused', () => {
  const goals = [goal({ id: 'gol_a' }), goal({ id: 'gol_b', status: 'discarded', outcome: 'declined' })];
  assert.deepEqual(tasksOf(goals, [handoff(), handoff({ id: 'hof_2', state: 'declined' })]).map(({ id }) => id), ['gol_a', 'hof_1']);
});

it('marks the stage a task is in, and what lies behind it', () => {
  assert.deepEqual(steps(taskOf(goal())).map(({ state }) => state), ['done', 'working', 'later', 'later']);
  assert.deepEqual(steps(taskOf(goal({ status: 'review' }))).map(({ state }) => state), ['done', 'done', 'needs', 'later']);
  assert.deepEqual(steps(taskOf(goal({ status: 'done' }))).map(({ state }) => state), ['done', 'done', 'done', 'done']);
  assert.deepEqual(steps(taskOf(goal({ status: 'discarded', outcome: 'cancelled' }))).map(({ state }) => state), ['done', 'done', 'done', 'failed']);
});

it('keeps planned dependencies and task labels for ordinary keys with reserved-looking prefixes', () => {
  const issues = [issue('docs'), issue('fix-tests'), issue('review-schema', { blocked_by: ['docs'] }), issue('followup-email')];
  const task = taskOf(goal({ issues: issues.map((item) => ({ ...item, status: 'done' })) }));
  assert.deepEqual(graph(task.jobs).edges, [['docs', 'review-schema']]);
  assert.deepEqual(threads(task, {}, {}).map(({ entries }) => entries[0].kind), ['Task', 'Task', 'Task', 'Task']);
});

it('honours declared dependencies even when a job key looks generated', () => {
  const issues = [issue('docs'), issue('build'), issue('fix-01KAZ1B2', { blocked_by: ['docs'], status: 'done' })];
  const task = taskOf(goal({ issues }));
  assert.deepEqual(graph(task.jobs).edges, [['docs', 'fix-01KAZ1B2']]);
  assert.equal(threads(task, {}, {})[0].entries[0].kind, 'Task');
});

it('draws a job right of all that it waits for, and later work after what came before', () => {
  const issues = [issue('code'), issue('text'), issue('test', { blocked_by: ['code', 'text'] }), issue('fix-01KAZ1B2'), issue('review-01KAZ3C4', { kind: 'review' })];
  const { nodes, edges } = graph(taskOf(goal({ issues })).jobs);
  assert.deepEqual(nodes.map(({ job, column, row }) => [job.key, column, row]), [['code', 0, 0], ['text', 0, 1], ['test', 1, 0], ['fix-01KAZ1B2', 2, 0], ['review-01KAZ3C4', 3, 0]]);
  assert.deepEqual(edges, [['code', 'test'], ['text', 'test'], ['test', 'fix-01KAZ1B2'], ['fix-01KAZ1B2', 'review-01KAZ3C4']]);
  const circle = [issue('a', { blocked_by: ['b'] }), issue('b', { blocked_by: ['a'] })];
  assert.equal(graph(taskOf(goal({ issues: circle })).jobs).nodes.length, 2, 'a circle ends');
});

const message = (id: string, kind: 'agent' | 'user' | 'system', text: string, created_at: string): Message => ({
  id, seq: 1, chat_id: 'c', author: kind === 'agent' ? { kind, agent_id: 'agt_iris' } : { kind }, parts: [{ type: 'text', text }], state: 'completed', created_at, completed_at: created_at,
}) as Message;

it('tells job by job who said what to whom', () => {
  const issues = [
    issue('text', { status: 'done', report: { status: 'done', summary: 'Named' } }),
    issue('code', { status: 'done', report: { status: 'done', summary: 'Written' } }),
    issue('fix-01KAZ1B2', { status: 'blocked', reason: 'No access', brief: 'Check failed: test' }),
    issue('later'),
  ];
  const said = {
    iss_text: [message('m0', 'agent', 'Named', '2026-01-01T00:02:00Z')],
    iss_code: [message('m1', 'agent', 'I look first', '2026-01-01T00:00:00Z'), message('m2', 'agent', 'I write it', '2026-01-01T00:01:00Z')],
    'iss_fix-01KAZ1B2': [message('m3', 'agent', '', '2026-01-01T00:05:00Z')],
  };
  const notes = { iss_code: [{ id: 'cmt_1', seq: 1, issue_id: 'iss_code', author: 'user' as const, body: 'Mind the cap', created_at: '2026-01-01T00:00:30Z', read_at: '2026-01-01T00:00:30Z', files: [] }] };
  const told = threads(taskOf(goal({ issues })), said, notes);
  assert.deepEqual(told.map(({ job, n, entries }) => [n, job.key, entries.map(({ kind, text }) => `${kind}: ${text}`)]), [
    [2, 'code', ['Task: Do code', 'Said: I look first', 'Note: Mind the cap', 'Said: I write it', 'Result: Written']],
    [1, 'text', ['Task: Do text', 'Said: Named']],
    [3, 'fix-01KAZ1B2', ['Feedback: Check failed: test', 'Said: ', 'Blocked: No access']],
  ]);
  assert.deepEqual(told[0].entries.map(({ from, to }) => `${from} ${to}`).slice(0, 3), ['agt_lead agt_code', 'agt_iris agt_lead', 'you agt_code']);
  assert.equal(threads(taskOf(goal({ issues, origin: { by: 'user' } })), said, notes)[0].entries[0].from, 'you');
});

it('puts what a stuck job asked its lead between its own words', () => {
  const ask = (more: Partial<Schema['Issue']>) => issue('esc_1', { agent_id: 'agt_lead', escalates: 'iss_code', question: 'Which currency?', ...more });
  const stuck = issue('code', { status: 'blocked', reason: 'Which currency?' });
  const waits = taskOf(goal({ issues: [stuck, ask({ status: 'in_progress' })] }));
  assert.deepEqual([waits.jobs.length, waits.jobs[0].state, waits.jobs[0].label], [1, 'queued', 'Waiting for an answer']);

  const answered = taskOf(goal({ issues: [issue('code', { status: 'done', brief: 'Do code\n\nLead: Rupiah\n\nAnswer: Go', report: { summary: 'Written' } }), ask({ status: 'done', report: { summary: 'Rupiah' } })] }));
  const said = {
    iss_code: [message('m1', 'agent', 'I am stuck', '2026-01-01T00:00:00Z'), message('m3', 'agent', 'I go on', '2026-01-01T00:02:00Z')],
    iss_esc_1: [message('m2', 'agent', 'I look', '2026-01-01T00:01:00Z')],
  };
  assert.deepEqual(threads(answered, said, {}).map(({ entries }) => entries.map(({ from, to, kind, text }) => `${from} ${to} ${kind}: ${text}`)), [[
    'agt_lead agt_code Task: Do code\n\nAnswer: Go', 'agt_iris agt_lead Said: I am stuck', 'agt_code agt_lead Question: Which currency?', 'agt_iris agt_code Said: I look',
    'agt_lead agt_code Answer: Rupiah', 'agt_iris agt_lead Said: I go on', 'agt_code agt_lead Result: Written']]);

  const [thread] = threads(taskOf(goal({ phase: 'blocked', issues: [stuck, ask({ status: 'blocked', reason: 'Only you know' })] })), said, {});
  assert.deepEqual([thread.job.state, thread.entries.at(-1)?.from, thread.entries.at(-1)?.text], ['needs', 'agt_lead', 'Only you know']);
});

it('reads a handed-off session as one job, without the brief twice', () => {
  const session = [message('m1', 'user', 'Read it', '2026-01-01T00:00:00Z'), message('m2', 'agent', 'All fine', '2026-01-01T00:01:00Z'), message('m3', 'user', 'Sure?', '2026-01-01T00:02:00Z')];
  assert.deepEqual(threads(taskOf(handoff()), { hof_1: session }, {})[0].entries.map(({ kind, text }) => [kind, text]), [['Task', 'Read it'], ['Said', 'All fine'], ['Note', 'Sure?']]);
});

it('says a schedule in words and writes the same one', () => {
  for (const [repeat, words] of [['day', 'Every day at 08:30'], ['weekday', 'Every weekday at 08:30'], ['1', 'Every Monday at 08:30']] as const) assert.equal(whenOf(cronOf(repeat, '08:30')), words);
  assert.equal(whenOf('*/5 * * * *'), '*/5 * * * *');
  for (const cron of ['30 8 * * *', '30 8 * * 1-5', '5 17 * * 0']) {
    const { when, day, time } = repeatOf(cron)!;
    assert.equal(cronOf(when === 'week' ? day : when, time), cron);
  }
  assert.equal(repeatOf('*/5 * * * *'), undefined);
});

it('names a task after the first words of its brief', () => {
  assert.equal(titleOf('\n- Look at **three** shops:\n- price'), 'Look at three shops');
  assert.equal(titleOf('## Fix `retry_count` now'), 'Fix retry_count now');
  assert.equal(titleOf(`${'word '.repeat(20)}`), `${'word '.repeat(14).trim()}…`);
  assert.equal(titleOf('  \n '), '');
});

it('knows when a task cannot start yet', () => {
  const planned = (more: Partial<Schema['Goal']>) => unready(taskOf(goal({ status: 'proposed', space_id: 'spc_1', ...more })));
  assert.deepEqual([planned({}), planned({ space_id: '' }), planned({ issues: [issue('code', { agent_id: '' })] })], [false, true, true]);
  assert.equal(unready(taskOf(handoff({ state: 'pending', status: null }))), false);
});

const note = (id: string, more: Partial<Schema['IssueComment']> = {}): Schema['IssueComment'] => ({ id, seq: 1, issue_id: 'iss_code', author: 'user', body: id, created_at: '2026-01-01T00:00:30.000Z', read_at: null, files: [], ...more });
const answered = (id: string, from: string, to?: string): Message => ({ ...message(id, 'agent', id, from), completed_at: to, state: to ? 'completed' : 'streaming' }) as Message;

it('M-C13: a message is queued until a turn has read it, then stands right before the answer of that turn', () => {
  const task = taskOf(goal({ issues: [issue('code', { status: 'in_progress' })] }));
  const messages = { iss_code: [answered('first', '2026-01-01T00:00:00.000Z', '2026-01-01T00:01:00.000Z'), answered('second', '2026-01-01T00:01:00.100Z')] };
  const order = (notes: Schema['IssueComment'][]) => threads(task, messages, { iss_code: notes })[0].entries.slice(1).map(({ text }) => text);

  assert.deepEqual(order([note('n')]), ['first', 'second']);
  assert.deepEqual(queued(task, { iss_code: [note('n')] }).map(({ text }) => text), ['n']);
  // Sent while the first answer was written, read when the second turn began.
  for (const read_at of ['2026-01-01T00:01:00.050Z', '2026-01-01T00:01:00.100Z', '2026-01-01T00:01:00.900Z'])
    assert.deepEqual(order([note('n', { read_at }), note('m', { read_at, seq: 2 })]), ['first', 'n', 'm', 'second'], read_at);
  assert.deepEqual(queued(task, { iss_code: [note('n', { read_at: '2026-01-01T00:01:00.050Z' })] }), []);
});

it('M-C13: a message to a job that has not started is shown too', () => {
  const task = taskOf(goal({ issues: [issue('code')] }));
  assert.deepEqual(threads(task, {}, { iss_code: [note('n')] }), []);
  assert.deepEqual(queued(task, { iss_code: [note('n', { files: [{ index: 3, name: 'a.txt', kind: 'file', size: 1 }] })] }).map(({ from, text, files }) => [from, text, files?.[0].index]), [['you', 'n', 3]]);
});

it('M-C22: what the owner wrote with Request changes stands as theirs, with its files', () => {
  const file = { index: 0, name: 'shot.png', kind: 'file' as const, size: 9 };
  for (const [brief, files] of [['Again, please', []], ['Again, please', [file]], ['', [file]]] as const) {
    const task = taskOf(goal({ issues: [issue('code', { status: 'done' }), issue('followup-01KAZ1B2', { status: 'in_progress', brief, files: [...files] })] }));
    const [given] = threads(task, {}, {})[1].entries;
    assert.deepEqual([given.from, given.kind, given.files], ['you', 'Note', [...files]]);
  }
});

const to = (id: string, more: Partial<Target> = {}): Target => ({ mode: 'message', id, job: id, title: id, state: 'working', ...more });

it('keeps a draft with whom it was written for, until that is refused', () => {
  const [kai, nova] = [to('kai'), to('nova')];
  const review = to('review', { mode: 'review' });
  assert.equal(targetOf([nova, kai], {})?.id, 'nova');
  assert.equal(targetOf([nova, kai], { choice: 'kai' })?.id, 'kai');
  assert.equal(targetOf([to('nova', { state: 'queued' }), kai], {})?.id, 'kai');
  assert.equal(targetOf([nova, kai], { startJob: 'kai' })?.id, 'kai');
  // The job ends, or the task goes to review, while the owner types.
  assert.equal(targetOf([nova], { held: kai })?.id, 'kai');
  assert.equal(targetOf([], { held: kai })?.id, 'kai');
  assert.equal(targetOf([review], { held: kai })?.mode, 'message');
  assert.equal(targetOf([review], { held: kai, refused: true })?.mode, 'review');
  assert.equal(targetOf([], { held: kai, refused: true })?.id, 'kai');
  assert.equal(targetOf([], {}), undefined);
});

it('takes out of the editor only what was sent', () => {
  assert.equal(afterSent('Mind the cap', 'Mind the cap'), '');
  assert.equal(afterSent('Mind the cap\nand more', 'Mind the cap'), 'and more');
  assert.equal(afterSent('Something else', 'Mind the cap'), 'Something else');
  assert.equal(afterSent('typed while files were sent', ''), 'typed while files were sent');
});

it('keeps one key for one message over a retry', () => {
  const files: never[] = [];
  const first = keyOf(null, ['kai', 'Mind the cap', false], files);
  assert.equal(keyOf(first, ['kai', 'Mind the cap', false], files).key, first.key);
  for (const [parts, picked] of [[['nova', 'Mind the cap', false], files], [['kai', 'Mind it', false], files], [['kai', 'Mind the cap', true], files], [['kai', 'Mind the cap', false], []]] as const)
    assert.notEqual(keyOf(first, [...parts], picked as never[]).key, first.key);
});

it('M-C38: a note is queued only while its job can still read it, else it is an ordinary message', () => {
  const cases: [string, Partial<Schema['Goal']>, Partial<Schema['Issue']>, boolean][] = [
    ['works', {}, { status: 'in_progress' }, true], ['waits', {}, { status: 'todo' }, true], ['blocked', { phase: 'blocked' }, { status: 'blocked' }, true],
    ['job done', {}, { status: 'done' }, false], ['job cancelled', {}, { status: 'cancelled' }, false],
    ['task stopped', { status: 'discarded', outcome: 'cancelled' }, { status: 'cancelled' }, false], ['task stopped, job not started', { status: 'discarded', outcome: 'cancelled' }, { status: 'todo' }, false],
    ['ready to accept', { status: 'review' }, { status: 'done' }, false],
  ];
  for (const [name, more, job, waits] of cases) {
    const task = taskOf(goal({ ...more, issues: [issue('code', job)] }));
    const notes = { iss_code: [note('n')] };
    const told = threads(task, {}, notes).flatMap(({ entries }) => entries).filter(({ text }) => text === 'n');
    assert.deepEqual([queued(task, notes).length, told.map(({ at }) => at)], waits ? [1, []] : [0, ['2026-01-01T00:00:30.000Z']], name);
  }
});

const run = (id: string, more: Partial<Run> = {}): Run => ({
  id, agent_id: 'agt_kai', state: 'ended', created_at: '2027-01-01T00:00:00Z',
  usage: null, context_used: null, context_size: null, ...more,
});

it('U-C3, U-C4, U-C5, U-C6, U-C7: job usage shows last context, cache share over reporting turns, and counted tokens', () => {
  // U-C3: turn with cached tokens counts cached as a tenth and shows cache share + last context
  const codex = jobUsage([
    run('run_1', { created_at: '2027-01-01T00:00:00Z', usage: { input_tokens: 33045, output_tokens: 56, total_tokens: 65685, cached_tokens: 32584 }, context_used: 32872, context_size: 258400 }),
    run('run_2', { created_at: '2027-01-01T00:01:00Z', usage: { input_tokens: 344, output_tokens: 63, total_tokens: 66153, cached_tokens: 65746 }, context_used: 33105, context_size: 258400 }),
  ]);
  assert.deepEqual([codex.context, codex.cache, codex.tokens, codex.counted], ['33.1k / 258k (13%)', '75%', '43,340', 43340]);

  // U-C4: missing cached count vs explicit zero
  const noCache = jobUsage([run('run_1', { usage: { input_tokens: 800, output_tokens: 200, total_tokens: 1000, cached_tokens: null } })]);
  assert.deepEqual([noCache.context, noCache.cache, noCache.tokens], ['unknown', 'unknown', '1,000']);
  const zeroCache = jobUsage([run('run_1', { usage: { input_tokens: 800, output_tokens: 200, total_tokens: 1000, cached_tokens: 0 } })]);
  assert.deepEqual([zeroCache.context, zeroCache.cache, zeroCache.tokens], ['unknown', '0%', '1,000']);

  // U-C5: old run from before Step 3a (missing cached_tokens and context fields)
  const legacy = jobUsage([{ id: 'run_old', agent_id: 'agt_kai', state: 'ended', created_at: '2026-12-20T00:00:00Z', usage: { input_tokens: 100, output_tokens: 50, total_tokens: 150 } } as Run]);
  assert.deepEqual([legacy.context, legacy.cache, legacy.tokens], ['unknown', 'unknown', '150']);

  // U-C6: only context size, only context used, and while a newer turn is still running
  const sizeOnly = jobUsage([run('run_1', { context_used: null, context_size: 200000 })]);
  assert.equal(sizeOnly.context, 'unknown / 200k');
  const usedOnly = jobUsage([run('run_1', { context_used: 12400, context_size: null })]);
  assert.equal(usedOnly.context, '12.4k / unknown');
  const runningNext = jobUsage([
    run('run_2', { state: 'running', created_at: '2027-01-01T00:02:00Z', usage: null, context_used: null, context_size: null }),
    run('run_1', { state: 'ended', created_at: '2027-01-01T00:01:00Z', usage: { input_tokens: 100, output_tokens: 50, total_tokens: 150, cached_tokens: 0 }, context_used: 5000, context_size: 100000 }),
  ]);
  assert.equal(runningNext.context, '5k / 100k (5%)');

  // U-C7: multi-turn job where one turn omitted cached count — share covers ONLY turns that sent one
  const partial = jobUsage([
    run('run_1', { created_at: '2027-01-01T00:00:00Z', usage: { input_tokens: 900, output_tokens: 100, total_tokens: 1000, cached_tokens: null }, context_used: 10000, context_size: 200000 }),
    run('run_2', { created_at: '2027-01-01T00:01:00Z', usage: { input_tokens: 150, output_tokens: 50, total_tokens: 1000, cached_tokens: 800 }, context_used: 20000, context_size: 200000 }),
  ]);
  assert.deepEqual([partial.context, partial.cache, partial.tokens, partial.counted], ['20k / 200k (10%)', '80%', '1,280', 1280]);
});

it('U-C9: an older /issues/{id}/runs response never overwrites newer loaded runs', () => {
  const newer = [run('run_1', { context_used: 20000, context_size: 200000 })];
  const older = [run('run_1', { state: 'running', context_used: null, context_size: null })];
  const afterNew = loaded(unread<Run>(), newer, 12, applyRun);
  const afterOld = loaded(afterNew, older, 10, applyRun);
  assert.equal(afterOld.items?.[0]?.context_used, 20000);
});

it('shows the lead conversation in Activity without turning it into a job or repeating its internal brief', () => {
  const look = issue('look', { kind: 'read', look: true, status: 'done', agent_id: 'agt_iris', brief: 'Inspect this stopped task' });
  const task = taskOf(goal({ phase: 'blocked', issues: [issue('code', { status: 'blocked', reason: 'Timeout' })], looks: [look], current_look_id: look.id }));
  const said = { iss_look: [message('m1', 'agent', 'The test timed out.', '2026-01-01T00:01:00Z'), message('m2', 'agent', 'In the test log.', '2026-01-01T00:02:00Z')] };
  const notes = { iss_look: [{ id: 'n', seq: 1, issue_id: 'iss_look', author: 'user' as const, body: 'Where?', created_at: '2026-01-01T00:01:30Z', read_at: '2026-01-01T00:01:35Z', files: [] }] };
  assert.deepEqual(task.jobs.map(({ id }) => id), ['iss_code']);
  assert.deepEqual(threads(task, said, notes).map(({ entries }) => entries.map(({ text }) => text)), [['Do code', 'Timeout'], ['The test timed out.', 'Where?', 'In the test log.']]);
});

it('keeps a message to the lead queued only while its look can still read it', () => {
  const notes = { iss_look: [{ id: 'n', seq: 1, issue_id: 'iss_look', author: 'user' as const, body: 'Which test?', created_at: '2026-01-01T00:01:30Z', read_at: null, files: [] }] };
  const look = issue('look', { kind: 'read', look: true, status: 'in_progress' });
  const blocked = taskOf(goal({ phase: 'blocked', looks: [look], current_look_id: look.id }));
  assert.deepEqual(queued(blocked, notes).map(({ text }) => text), ['Which test?']);
  const repaired = taskOf(goal({ looks: [{ ...look, status: 'cancelled' }] }));
  assert.deepEqual(queued(repaired, notes), []);
  assert.deepEqual(threads(repaired, {}, notes).flatMap(({ entries }) => entries.map(({ text }) => text)), ['Which test?']);
});

it('keeps the server’s retry line in the job while ignoring system instructions and unrelated handoff lines', () => {
  const line = message('m1', 'system', 'Retrying code (1/2): timeout', '2026-01-01T00:01:00Z');
  const internal = message('m2', 'system', 'Internal', '2026-01-01T00:02:00Z');
  const task = taskOf(goal({ issues: [issue('code', { status: 'done' })] }));
  assert.deepEqual(threads(task, { iss_code: [line, internal] }, {})[0].entries.map(({ text }) => text), ['Do code', 'Retrying code (1/2): timeout']);
  assert.deepEqual(threads(taskOf(handoff()), { hof_1: [line] }, {})[0].entries.map(({ text }) => text), ['Read it']);
});

it('keeps the answer selected when a lead starts explaining the same blocker', () => {
  const answer: Target = { mode: 'answer', id: 'blocker', title: 'Which branch?', state: 'needs' };
  const look: Target = { mode: 'look', id: 'inspection', title: 'Ask about the blocker', state: 'working' };
  assert.equal(targetOf([answer, look], {}), answer);
  assert.equal(targetOf([answer, look], { choice: look.id }), look);
  assert.equal(targetOf([answer], { held: look }), look);
});

it('maps known repair kinds and states and ignores unknown ones from a newer server', () => {
  assert.deepEqual(repairMeta('retry', 'pending'), { verb: 'Retry', label: 'Try again', icon: 'refresh', badgeState: 'needs', badgeLabel: 'Needs you' });
  assert.deepEqual(repairMeta('continue', 'applied'), { verb: 'Continue', label: 'Continue', icon: 'play', badgeState: 'done', badgeLabel: 'Applied' });
  assert.deepEqual(repairMeta('answer', 'outdated'), { verb: 'Answer', label: 'Send answer', icon: 'check', badgeState: 'queued', badgeLabel: 'Outdated' });
  assert.deepEqual(repairMeta('message', 'pending'), { verb: 'Message', label: 'Send and try again', icon: 'refresh', badgeState: 'needs', badgeLabel: 'Needs you' });
  assert.equal(repairMeta('rollback', 'pending'), null);
  assert.equal(repairMeta('retry', 'expired'), null);
  assert.equal(repairMeta(undefined, 'pending'), null);
});
