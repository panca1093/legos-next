import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';

const script = join(import.meta.dirname, 'pr-text.mjs');
const dir = mkdtempSync(join(tmpdir(), 'pr-text-'));
after(() => rmSync(dir, { recursive: true }));
const git = (...args) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { cwd: dir, encoding: 'utf8' }).trim();
const write = (file, text) => {
  mkdirSync(join(dir, file, '..'), { recursive: true });
  writeFileSync(join(dir, file), text);
};
const commit = (file, text) => {
  write(file, text);
  git('add', '-A');
  git('commit', '-qm', file);
  return git('rev-parse', 'HEAD');
};

git('init', '-q', '-b', 'main');
write('.gitignore', 'bin\n*.json');
write('AGENTS.md', '| `race` | x | - |\n| `logic` | x | - |\n');
write('scripts/check-docs.mjs', "console.log('docs: 3 files: ok');");
write('scripts/repeats.mjs', "console.log('4 of 9 pull requests have a Kinds line');\nconsole.error('race: came back');\nconsole.error('and more');\nprocess.exitCode = 1;");
write('scripts/test-gaps.mjs', "console.log(`2 changed decisions, 5 lines not judged${process.argv.slice(3).join(' ')}`);");
const main = commit('server/a.rs', '1');
git('update-ref', 'refs/remotes/origin/main', main);
const early = commit('server/a.rs', '2');
const api = commit('api/openapi.yaml', '2');
const changed = commit('web/src/lib/a.ts', '2');
const head = commit('docs/a.md', '2');
git('checkout', '-q', main);
const elsewhere = commit('docs/b.md', 'other');
// A commit for each place; only documents can change without running the slow checks again.
const PLACES = ['server/b.rs', 'web/b.tsx', 'api/b.yaml', 'scripts/b.sh', 'docs/design-system/b.css', '.github/b.yml', 'src-tauri/b.rs', '.agents/skills/verify-legos/scripts/b.mjs', 'install.sh', 'docs/b.mdx', 'b.md/c'];
const places = PLACES.map((file) => (git('checkout', '-q', main), [file, commit(file, 'x')]));
git('checkout', '-q', main);
const documents = ['a.md', 'server/a.md', 'docs/design-system/a.md'].map((file) => commit(file, 'x')).at(-1);
git('checkout', '-q', head);
write('bin/gh', '#!/bin/sh\n[ "$*" = "pr view 7 --json body,headRefOid,baseRefName" ] || { echo "asked for $*" >&2; exit 1; }\ncat "$BODY"\n');
chmodSync(join(dir, 'bin/gh'), 0o755);

let runs = 0;
async function run(body, commit = head, baseRefName = 'main') {
  const file = join(dir, `${++runs}.json`);
  writeFileSync(file, JSON.stringify({ body, headRefOid: commit, baseRefName }));
  const env = { ...process.env, BODY: file, PATH: `${join(dir, 'bin')}:${process.env.PATH}` };
  const { code, stdout, stderr } = await new Promise((done) => execFile(process.execPath, [script, '7'], { cwd: join(dir, 'scripts'), env }, (error, stdout, stderr) => done({ code: error?.code ?? 0, stdout, stderr })));
  assert.doesNotMatch(stderr, /node:internal/, 'the script did not finish');
  assert.equal(code, stdout === 'pr text: ok\n' ? 0 : 1);
  assert.equal(stderr === '', code === 0);
  return stderr;
}
// Eight at a time.
async function each(cases, check) {
  const left = [...cases];
  await Promise.all(Array.from({ length: 8 }, async () => {
    while (left.length) await check(...left.shift());
  }));
}

const good = `## Title

Some words, and a table:

| a | b |
|---|---|
| 1 | 2 |

### Checks

\`\`\`
$ node scripts/check-docs.mjs
  docs: 3 files: ok
  exit 0
$ node scripts/repeats.mjs
  race: came back
  and more
  exit 1
$ node scripts/test-gaps.mjs --count
  2 changed decisions, 5 lines not judged
  exit 0
$ scripts/check.sh server
  ok on ${changed}
$ scripts/check.sh web
  ok on ${changed}
$ scripts/check.sh journeys
  ok on ${head}
$ node scripts/test-gaps.mjs <bugs>
  ok on ${changed}
\`\`\`

### Risks

- None.

### Review 1 of \`${early.slice(0, 8)}\`: REQUEST_CHANGES, 2 findings

| # | Kind | Finding |
|---|---|---|
| 1 | race | A | B |
| 2 | none | C |

### Owner's comments: 1 finding

| # | Kind | Finding |
|---|---|---|
| 1 | logic | D |

### Review 2 of \`${head.slice(0, 8)}\`: APPROVE, 0 findings

Kinds: logic, race

**Merge:** the owner.

| 1 | a table after all that |
`;
const first = good.replace(/### Review 1[\s\S]*$/, 'Not reviewed: the review comes next\n\nKinds: none\n');
const change = (from, to, text = good) => {
  assert.ok(text.includes(from), from);
  return text.replace(from, () => to);
};

test('pr text: right before the first review, after the last, and with a commit after it', async () => {
  await each([
    ['reviewed', good],
    ['before the review', first],
    ['line ends of Windows', good.replace(/\n/g, '\r\n')],
    ['a review that could not decide', change('APPROVE', 'ABSTAIN')],
    ['a table about kinds that has no findings', change('- None.', '| Kind | Before |\n|---|---|\n| `race` | x |')],
    ['repaired after the review', change(`of \`${head.slice(0, 8)}\``, `of \`${changed.slice(0, 8)}\``).replace('Kinds:', 'Not reviewed: a word was repaired\n\nKinds:')],
  ], async (what, body) => assert.equal(await run(body), '', what));
});

test('pr text: anything else than what is true is reported', async () => {
  const lines = good.split('\n');
  const from = lines.indexOf('### Checks');
  const counts = (text, i) => i >= from && text.trim() && !/^\|[-|]+$|^\| # |^### Risks|^- None|^\*\*Merge|a table after/.test(text);
  const cases = [
    ...lines.flatMap((text, i) => (counts(text, i) ? [[`without: ${text}`, lines.toSpliced(i, 1).join('\n')], [`twice: ${text}`, lines.toSpliced(i, 0, text).join('\n')]] : [])),
    ['a result that is no longer true', change('race: came back\n  and more\n  exit 1', 'repeats: ok\n  exit 0'), /the part Checks is there once and says:\n\n### Checks/],
    ['a number that is no longer true', change('3 files', '2 files'), /the part Checks is there once/],
    ['an old number of lines not judged', change('5 lines', '4 lines'), /the part Checks is there once/],
    ['a file changed since', change(`server\n  ok on ${changed}`, `server\n  ok on ${api}`), /server": web\/src\/lib\/a\.ts changed since .*: run it again/],
    ['a commit of another branch', change(`journeys\n  ok on ${head}`, `journeys\n  ok on ${elsewhere}`), /journeys" was right on .*, which is not in this branch/],
    ['no such commit', change(`journeys\n  ok on ${head}`, `journeys\n  ok on ${'a'.repeat(40)}`), /not in this branch/],
    ['a short commit', change(`journeys\n  ok on ${head}`, `journeys\n  ok on ${head.slice(0, 8)}`), /journeys" is followed by/],
    ['not needed, but it is', change(`server\n  ok on ${changed}`, 'server\n  not needed: only documents'), /server": api\/openapi\.yaml, server\/a\.rs, web\/src\/lib\/a\.ts changed since/],
    ['a word behind the result', change(`server\n  ok on ${changed}`, `server\n  ok on ${changed}, almost`), /server" is followed by/],
    ['words after the block', change('```\n\n### Risks', '```\n\nAll fine.\n\n### Risks'), /the part Checks is there once/],
    ['a finding without a row', change('CHANGES, 2 findings', 'CHANGES, 3 findings'), /needs a table whose rows .* up to 3/],
    ['a kind that nobody knows', change('| race |', '| speed |'), /row 1: "speed" is not a kind/],
    ['a kind left out', change('Kinds: logic, race', 'Kinds: race'), /stand on one line: "Kinds: logic, race"/],
    ['a kind too many', change('Kinds: logic, race', 'Kinds: caller, logic, race'), /stand on one line/],
    ['bold kinds', change('Kinds: logic, race', '**Kinds:** logic, race'), /stand on one line/],
    ['a second line of kinds, in bold', change('Kinds: logic, race', 'Kinds: logic, race\n\n> **Kinds:** none'), /stand on one line/],
    ['a verdict in other words', change('REQUEST_CHANGES', 'some changes'), /should be "### Review 1 of/],
    ['words behind the title', change('CHANGES, 2 findings', 'CHANGES, 2 findings, repaired'), /should be "### Review 1 of/],
    ['reviews in the wrong order', change('Review 1', 'Review 3'), /should be "### Review 1 of/],
    ['a commit after the review', change(`of \`${head.slice(0, 8)}\``, `of \`${changed.slice(0, 8)}\``), /has no review: add a line/],
    ['reviewed and not reviewed', change('Kinds:', 'Not reviewed: later\n\nKinds:'), /the last commit is reviewed/],
    ['no reason why it is not reviewed', change('Not reviewed: the review comes next', 'Not reviewed: ', first), /has no review: add a line/],
    ...['### Owner\u2019s comments: 1 finding', '### Second review of `12345678`: REQUEST_CHANGES, 1 finding', '## Review 2 of `12345678`: APPROVE, 0 findings', '#### Review 2', '# Comments', ' ### Re-review', '### What the reviewer said', '### Findings']
      .map((title) => [`another title: ${title}`, change('### Risks', `${title}\n\n### Risks`), /is not read: write "### Review/]),
    ['a table of findings outside a review', change('- None.', '| # | Kind | Finding |\n|---|---|---|\n| 1 | race | E |'), /a table with kinds and findings/],
    ...['1. Kinds: logic', '_Kinds_: logic', '- Kinds: logic', '| Kinds: logic |', '+ Kinds: logic'].map((text) => [`a second line of kinds: ${text}`, change('Kinds: logic, race', `Kinds: logic, race\n\n${text}`), /stand on one line/]),
    ['no text', '', /the part Checks is there once/],
  ];
  const missed = [];
  await each(cases, async (what, body, want = /./) => want.test(await run(body)) || missed.push(what));
  assert.deepEqual(missed, []);
});

test('pr text: a slow check holds while only documents changed, and no longer after anything else', async () => {
  const COMMANDS = ['scripts/check.sh server', 'scripts/check.sh web', 'scripts/check.sh journeys', 'node scripts/test-gaps.mjs <bugs>'];
  for (const said of ['not needed: only documents', `ok on ${main}`]) {
    const body = first.replace(/ok on [0-9a-f]{40}/g, said);
    git('checkout', '-q', documents);
    assert.equal(await run(body, documents), '');
    for (const [file, commit] of said.startsWith('ok') ? places.slice(0, 1) : places) {
      git('checkout', '-q', commit);
      const want = COMMANDS.map((command) => `"$ ${command}": ${file} changed since ${main.slice(0, 8)}: run it again\n`).join('');
      assert.equal(await run(body, commit), want, file);
    }
  }
  git('checkout', '-q', head);
});

test('pr text: a pull request on top of another one is compared with that one', async () => {
  git('update-ref', 'refs/remotes/origin/team/below', changed);
  const body = first.replace(/ok on [0-9a-f]{40}/g, 'not needed: only documents');
  const above = body.replaceAll('test-gaps.mjs --count', 'test-gaps.mjs --count --base team/below').replace('not judged', 'not judged--base team/below').replace('<bugs>', '<bugs> --base team/below');
  assert.equal(await run(above, head, 'team/below'), '');
  assert.match(await run(above, head), /server": .*server\/a\.rs.* changed since/);
  assert.match(await run(body, head, 'team/below'), /--count --base team\/below/);
});

test('pr text: it says so when it looks at another state, or GitHub does not answer', async () => {
  write('docs/new.md', 'not committed');
  assert.match(await run(good), /^run this on the last commit of the pull request/);
  rmSync(join(dir, 'docs/new.md'));
  git('checkout', '-q', changed);
  assert.match(await run(good), /^run this on the last commit of the pull request/);
  git('checkout', '-q', head);
  write('bin/gh', '#!/bin/sh\necho no network >&2\nexit 1\n');
  assert.match(await run(good), /^gh pr view failed: no network/);
});
