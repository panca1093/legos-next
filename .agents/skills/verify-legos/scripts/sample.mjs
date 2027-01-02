// Sample data for `verify-env.mjs launch --sample`: something on every screen, made through the real API and the fake
// engine, so it cannot drift from what the server really answers.
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const report = (more) => ({ mcp: 'issue_report', quiet: true, args: { status: 'done', summary: 'Added it and ran the check.', ...more } });
const goal = (title, file, more = []) => [{ mcp: 'goal_propose', quiet: true, args: {
  title, type: 'code', done_criteria: [`${file} is created and passes checks`], limits: { minutes: 30, tokens: 200000 },
  checks: [{ kind: 'command', spec: { run: `test -f ${file}` } }, ...more],
  issues: [{ key: 'build', agent: 'Kai', kind: 'edit', source: 'payments-api', title, brief: `Create ${file}.` }],
} }, { text: 'Here is a goal for it. Nothing starts until you say so.' }];
const job = (key, agent, title, brief, blocked_by = []) => ({ key, agent, kind: 'edit', source: 'payments-api', title, brief, blocked_by });
const COUPONS = [{ mcp: 'goal_propose', quiet: true, args: {
  title: 'Accept coupons at checkout', type: 'code',
  done_criteria: ['A coupon takes off at most half of the price', 'Unknown and expired coupons return clear error texts', 'Tests cover the half-price cap and both errors'],
  limits: { minutes: 60, tokens: 400000 },
  checks: [{ kind: 'command', spec: { run: 'test -f coupon.go' } }, { kind: 'review', spec: { agent: 'Rhea' } }],
  issues: [
    job('rules', 'Kai', 'Coupon rules', 'Write coupon.go. A coupon takes off at most half of the price.'),
    job('words', 'Mira', 'Error texts', 'Say clearly what is wrong with a coupon: unknown, or no longer valid.'),
    job('tests', 'Iris', 'Coupon tests', 'Test the limit of one half, and both errors.', ['rules', 'words']),
  ],
} }, { text: 'This needs code, words and tests, so I made one task for three agents.' }];
const REPLY = `Refunds go through three steps:

1. **Check** the order and what was already paid back.
2. **Ask** the provider, with an idempotency key.
3. **Record** the answer, also when it is a refusal.

| Provider | Retry | Limit |
|---|---|---|
| Stripe | 3 times | 180 days |
| Xendit | 5 times | 30 days |

\`\`\`go
func (s *Service) Refund(ctx context.Context, id string) error {
	return s.provider.Refund(ctx, id, s.key(id))
}
\`\`\`
`;

/** What the fake engine says; "if" picks a turn by the user's words. */
export const SCRIPT = {
  Rhea: [[{ text: 'Ready to help with Payments.' }]],
  'Rhea/home if How do refunds work?': [[{ text: REPLY }, { cost: 0.18 }]],
  'Rhea/home if Which currencies do we take?': [[{ text: 'IDR and USD.' }]],
  'Rhea/home if Limit the refunds': [[{ write: { path: 'limit.go', content: 'package main\n\n// A refund is possible for this many days.\nconst days = 30\n' } }, { text: 'I added the limit in `limit.go`: 30 days.' }, { cost: 0.07 }]],
  'Rhea/home if Clean the test database': [[{ text: 'I need to run one command.' }, { permission: { kind: 'execute', title: 'dropdb payments_test' } }, { text: 'Done.' }]],
  'Rhea/home if Who can audit the login?': [[{ mcp: 'handoff', quiet: true, args: { agent: 'Iris', title: 'Audit the login', summary: 'Look for gaps in the login checks.', reason: 'Iris reviews security.', brief: 'Read the login code and list the gaps.' } }, { text: 'Iris can. I made an offer.' }]],
  'Rhea/home if Plan the health check': [goal('Add a health check', 'health.go')],
  'Rhea/home if Plan the retry': [goal('Retry failed refunds', 'retry.go', [{ kind: 'review', spec: { agent: 'Iris' } }])],
  'Rhea/home if Take coupons at checkout': [COUPONS],
  'Kai/home if Coupon rules': [[{ text: 'I start with the calculation.\n\n' }, { write: { path: 'coupon.go', content: 'package main\n\nfunc discount(price, percent int) int { return price * min(percent, 50) / 100 }\n' } }, report({ summary: 'coupon.go takes off at most half of the price.' }), { cost: 0.21 }]],
  Mira: [[{ write: { path: 'errors.json', content: '{"unknown": "This code does not exist. Check the spelling."}\n' } }, report({ summary: 'Both error texts are in errors.json.' }), { cost: 0.04 }]],
  // Works until the sample server is cleaned up: an engine may be silent only while a tool runs.
  'Iris/home if reason: answered\n- goal: Accept coupons at checkout': [[{ text: 'Clear. I write the tests now.' }, { tool: { sessionUpdate: 'tool_call', toolCallId: 'tests', kind: 'execute', title: 'go test ./...', status: 'in_progress' } }, { sleep_ms: 86_400_000 }]],
  'Iris/home if reason: assigned\n- goal: Accept coupons at checkout': [[{ text: 'The rules and the texts are here.' }, report({ status: 'blocked', summary: '', reason: 'May two coupons be used in one order? The brief does not say.' })]],
  'Rhea/home if Escalated approval request': [[{ text: 'I look at what we agreed for the checkout.' }, report({ summary: 'No, one coupon for each order. Test that the second one is refused.' })]],
  'Rhea/home if Plan the release notes': [goal('Write the release notes', 'NOTES.md')],
  'Rhea/home if Task report for the owner': [[{ text: 'The checks passed and the task is ready for your review.' }]],
  Kai: [[{ write: { path: 'health.go', content: 'package main\n' } }, { write: { path: 'retry.go', content: 'package main\n\nconst retries = 3\n' } }, report(), { cost: 0.42 }]],
  Iris: [[report({ verdict: 'approve', summary: 'It retries safely.', notes: [{ file: 'retry.go', line: 3, text: 'Three tries may be too many when the provider is down.' }] })]],
};

const skill = (name, description, body) => ({ files: { 'SKILL.md': `---\nname: ${name}\ndescription: ${description}\n---\n${body}\n` } });

export async function fill({ api, call, state, dir }) {
  const until = async (what, read) => {
    for (let i = 0; i < 300; i++) {
      const found = await read();
      if (found) return found;
      await new Promise((done) => setTimeout(done, 100));
    }
    throw new Error(`sample data: ${what} did not happen`);
  };
  const patch = async (path, body) => {
    const etag = (await call(path)).headers.get('etag');
    const answer = await call(path, 'PATCH', body, { 'if-match': etag });
    if (!answer.ok) throw new Error(`PATCH ${path}: ${answer.status} ${await answer.text()}`);
  };
  const space = state.space_id;
  const repo = join(dir, 'payments-api');
  mkdirSync(repo);
  writeFileSync(join(repo, 'main.go'), 'package main\n\nfunc main() {}\n');
  writeFileSync(join(repo, 'README.md'), '# payments-api\n\nTakes payments and pays back.\n');
  const git = (...args) => execFileSync('git', ['-c', 'user.name=Sample', '-c', 'user.email=sample@example.test', '-c', 'commit.gpgsign=false', ...args], { cwd: repo, stdio: 'ignore' });
  git('init', '-b', 'main');
  git('add', '.');
  git('commit', '-m', 'Start payments-api');
  const source = await api(`/spaces/${space}/sources`, 'POST', { kind: 'repo', name: 'payments-api', path: repo, base_branch: 'main' });
  await patch(`/agents/${state.agent_id}`, { character: 'planner' });
  const agent = (name, role, character, more) => api('/agents', 'POST', { name, role, character, engine_id: 'eng_codex', can_lead: true, space_ids: [space], ...more });
  const kai = await agent('Kai', 'Builder', 'maker', { reports_to: state.agent_id });
  const iris = await agent('Iris', 'Reviewer', 'mechanic', { reports_to: state.agent_id });
  await agent('Mira', 'Writer', 'flyer', { reports_to: state.agent_id });
  const research = await api('/spaces', 'POST', { name: 'Research', description: 'Reading and comparing', budget_monthly_usd: 20 });
  await agent('Nova', 'Researcher', 'flyer', { space_ids: [research.id] });

  const ask = async (text, where = { mode: 'none' }) => {
    const session = await api(`/spaces/${space}/sessions`, 'POST', { ...where, title: text, lead_agent_id: state.agent_id });
    await api(`/sessions/${session.id}/messages`, 'POST', { text });
    return session.id;
  };
  const answered = (id) => until('an answer', async () => (await api(`/sessions/${id}/messages`)).items.some((m) => m.author.kind === 'agent' && m.state === 'completed'));
  await answered(await ask('How do refunds work?'));
  const closed = await ask('Which currencies do we take?');
  await answered(closed);
  await patch(`/sessions/${closed}`, { in_history: true });
  await answered(await ask('Limit the refunds', { mode: 'branch', source_id: source.id }));
  await ask('Clean the test database');
  await until('a question', async () => (await api('/permissions?state=pending')).items.length);
  await answered(await ask('Who can audit the login?'));

  const proposed = async (text, title) => {
    await answered(await ask(text));
    return until(title, async () => (await api(`/spaces/${space}/goals`)).items.find((item) => item.title === title));
  };
  const reviewed = async (text, title) => {
    const { id, session_id } = await proposed(text, title);
    await api(`/goals/${id}/start`, 'POST');
    await until(`${title} in review`, async () => (await api(`/goals/${id}`)).status === 'review');
    await until(`${title} reported`, async () => (await api(`/sessions/${session_id}/messages`)).items.filter((m) => m.author.kind === 'agent' && m.state === 'completed').length >= 2);
    return id;
  };
  await api(`/goals/${await reviewed('Plan the health check', 'Add a health check')}/accept`, 'POST');
  await reviewed('Plan the retry', 'Retry failed refunds');
  await proposed('Plan the release notes', 'Write the release notes');
  const coupons = await proposed('Take coupons at checkout', 'Accept coupons at checkout');
  await api(`/goals/${coupons.id}/start`, 'POST');
  await until('an answer of the lead', async () => { const [, , tests] = (await api(`/goals/${coupons.id}`)).issues; return tests.status === 'in_progress' && tests.brief.includes('Lead: '); });
  await api('/goals', 'POST', { title: 'Compare the fees of three providers', space_id: space, checks: [], issues: [{ key: 'job', agent_id: iris.id, kind: 'read', title: 'Compare the fees of three providers', brief: 'One table with the fees, and which one you would take.' }] });
  await api('/goals', 'POST', { title: 'Ask the bank about refund times', checks: [], issues: [{ key: 'job', agent_id: '', kind: 'read', title: 'Ask the bank about refund times' }] });

  const note = (title, body, scope, scope_id, more) => api('/memory', 'POST', { title, body, scope, scope_id, ...more });
  await note('Refunds need a key', 'Every refund carries an idempotency key, so a retry never pays back twice.', 'space', space, { pinned: true });
  await note('Xendit is slow on Mondays', 'Wait up to 30 seconds before a retry.', 'space', space);
  await note('Small steps', 'Kai commits after every passing check.', 'agent', kai.id);
  await note('Short answers', 'The owner likes short answers with a table.', 'user');
  await api('/skills/refund-check', 'PUT', skill('Refund check', 'How to check a refund', 'Compare the amounts, then the dates.'));
  await api('/skills/release-notes', 'PUT', skill('Release notes', 'How we write release notes', 'One line for each change that a user sees.'));
  await patch(`/agents/${iris.id}`, { skills: ['refund-check'] });
  const tool = join(dir, 'bin/notes-server');
  writeFileSync(tool, '#!/bin/sh\nexit 0\n');
  chmodSync(tool, 0o755);
  await api('/mcp-servers', 'POST', { name: 'Notes', transport: 'stdio', endpoint: tool, description: 'Reads the team notes' });
  await api(`/spaces/${space}/routines`, 'POST', { agent_id: iris.id, title: 'Nightly check', brief: 'Read what changed today.', cron: '0 2 * * *' });
  await patch('/workspace/settings', { monthly_spend_limit_usd: 50 });
  await patch(`/spaces/${space}`, { budget_monthly_usd: 25 });
  const { code } = await api('/pairing-codes', 'POST');
  await api('/pair', 'POST', { code, device_name: 'Phone', platform: 'ios' });
}
