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
write('scripts/test-gaps.mjs', "console.log(`${process.argv.slice(2)}: 3 lines`);");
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

| Before | Now |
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
  --count: 3 lines
  exit 0
$ scripts/check.sh server
  ok on ${changed}
$ scripts/check.sh web
  ok on ${changed}
$ scripts/check.sh journeys
  ok on ${head}
$ scripts/check.sh app
  not needed: nothing of the app build changed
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

| Case | Rule | Result | Proof |
|---|---|---|---|
| 1 | a table after all that | x | y |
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
    ['no text', '', /the part Checks is there once/],
  ];
  const missed = [];
  await each(cases, async (what, body, want = /./) => want.test(await run(body)) || missed.push(what));
  assert.deepEqual(missed, []);
});

test('pr text: a slow check holds while only documents changed, and no longer after anything else', async () => {
  const COMMANDS = ['scripts/check.sh server', 'scripts/check.sh web', 'scripts/check.sh journeys', 'scripts/check.sh app', 'node scripts/test-gaps.mjs <bugs>'];
  for (const said of ['not needed: only documents', `ok on ${main}`]) {
    const body = first.replace(/ok on [0-9a-f]{40}|not needed: .*/g, said);
    git('checkout', '-q', documents);
    assert.equal(await run(body, documents), '');
    for (const [file, commit] of said.startsWith('ok') ? places.slice(0, 1) : places) {
      git('checkout', '-q', commit);
      // The app build is only needed when ci-scope.mjs says so.
      const needed = COMMANDS.filter((command) => said.startsWith('ok') || command !== 'scripts/check.sh app' || file.startsWith('src-tauri/'));
      const want = needed.map((command) => `"$ ${command}": ${file} changed since ${main.slice(0, 8)}: run it again\n`).join('');
      assert.equal(await run(body, commit), want, file);
    }
  }
  git('checkout', '-q', head);
});

const other = (text) => change('- None.', `- None.\n\n${text}`);

test('pr text: a review in another form is reported and never skipped', async () => {
  const cases = [
    ...[
      `### Second review of \`${head.slice(0, 8)}\`: REQUEST_CHANGES, 2 findings`, `#### Review 3 of \`${head.slice(0, 8)}\`: APPROVE, 0 findings`, '# The review', '  ## Reviewed twice', 'Second review\n---', 'Second review\n===', '**Second review**', '__Review 3__:',
      '<h3>Review 3</h3>', '<details><summary>Review 3</summary>', '- **Review 3**', '### Findings', "### Owner's remarks and comments", '> ### Review 3', 'The review of last week had 5 findings.', 'It said REQUEST_CHANGES.', 'One finding: a race', '| # | Kind | Finding |\n|---|---|---|\n| 1 | race | x |', '| ID | Level | kind |', '| `Kind` | what |',
      '```json\n[{"file": "a", "line": "b", "put": "c"}, {"file": "a", "line": "b", "kind": "race"}]\n```', '```json\n{"id": "F1", "kind": "logic", "detail": "x"}\n```', '```json\n[{"file": "a", "line": "b", "kind": "race"}]\n```', '```\n### Second review\n```', 'It has two blockers.', '*Review 3*', '_Second review_', '> **Review:** changes', 'Review 3: changes requested', 'Review 3 asked for changes', 'Findings: 3', 'zero findings',
      'Not reviewed: the review of last week asked for changes (5 findings)',
    ].map((text) => [text, other(text)]),
    ['the same table a second time', other('### Risks again\n\n| # | Kind | Finding |\n|---|---|---|\n| 1 | race | A | B |')],
    ['inside a review', change('| 1 | race | A | B |', '| 1 | race | A | B |\n\n#### Review 2 again')],
    ['a row without a number', change('| 2 | none | C |', '| 2 | none | C |\n| F3 | logic | E |')],
    ['a row that is moved in', change('| 2 | none | C |', '| 2 | none | C |\n  | 3 | logic | E |')],
    ...['1. Kinds: race', '_Kinds_: race', '| Kinds: race |', '+ Kinds: race', '<b>Kinds:</b> race', '&nbsp;Kinds: race', '<b>Kinds</b>: race', '- [x] Kinds: race', '1. [X] Kinds: race', '- [ ] Kinds: race', '<p align="left">Kinds: race</p>', '<!-- Kinds: race -->'].map((text) => [text, other(text), /stand on one line/]),
  ];
  const missed = [];
  await each(cases, async (what, body, want = /is not read|is not a table|needs a table/) => want.test(await run(body)) || missed.push(what));
  assert.deepEqual(missed, []);
  await each([
    ['other words', other('### Limits\n\nThe reviewer reads the preview. **A comment** in the code says why.\n\nA review page and its _words_: fine.\n\n---\n\n**Merge:** after the review.')],
    ['planted bugs', other('### Bugs\n\n```json\n[\n{"file": "a", "line": "### Review 9", "put": "REQUEST_CHANGES, 2 findings"},\n{"file": "a", "line": "# Review", "why": "moved"}\n]\n```')],
    ['a verdict of ABSTAIN', change('REQUEST_CHANGES', 'ABSTAIN')],
  ], async (what, body) => assert.equal(await run(body), '', what));
});

const fence = (text, open = '```json', close = '```') => `${open}\n${text}\n${close}`;
const PLANTED = '[{"file":"scripts/copy.mjs","line":12,"level":"FIX","kind":"race","why":"it hangs"}]';

test('pr text: a block of JSON that is not a list of planted bugs is reported as one, in every fence', async () => {
  const bug = '"file":"a","line":"b","put":"c"';
  const blocks = [
    fence(PLANTED), fence(PLANTED, '```JSON'), fence(PLANTED, '~~~json', '~~~'), fence(PLANTED, '  ```json', '  ```'), fence(PLANTED, '``` json title="x"'),
    fence(PLANTED, '````jsonc', '````'), fence(PLANTED, '```'), fence(PLANTED, '```json', '````'), `> \`\`\`json\n> ${PLANTED}\n> \`\`\``, `- \`\`\`json\n  ${PLANTED}\n  \`\`\``, `\`\`\`json\n${PLANTED}`,
    ...['[]', '{}', `{${bug}}`, '[null]', '[["a"]]', '[1]', `[{${bug},"id":"F1"}]`, `[{${bug},"kind":"race"}]`, `[{${bug}},{"id":"F1"}]`, '{"length":1}', '[{"file":"a","line":12,"put":"c"}]', '[{"file":"","line":"b","put":"c"}]', '[{"file":"a","line":"","put":"c"}]',
      '[{"file":["a"],"line":"b","put":"c"}]', '[{"line":"b","put":"c"}]', '[{"file":"a","put":"c"}]', '[{"file":"a","line":"b"}]', '[{"file":"a","line":"b","put":1}]', `[{${bug}},]`, 'not JSON'].map((text) => fence(text)),
  ];
  const one = '{"id": "F21", "detail": "hangs"}';
  blocks.push(
    ...['```text', '```js', '```', '~~~'].map((open) => fence(one, open, open.startsWith('~') ? '~~~' : '```')),
    ...['[1]', '[\n  1\n]', `${one}\n${one}`, `[${one},]`, '{\n  "id": "F21",', '[\n  {\n    id: 1', '[ [1,', "{'id': 'F21'}"].map((text) => fence(text, '```text')),
  );
  const missed = [];
  await each(blocks.map((block) => [block]), async (block) => {
    const said = await run(other(block));
    // One line, and it names the fence, not a line inside it.
    if (!/^"(?:[>-] )?(?:```|~~~).*" is not read: .*\n$/.test(said)) missed.push([block, said]);
  });
  assert.deepEqual(missed, []);
  await each([
    ['a list in another fence', other(fence(`[{${bug},"test":"t","in":"x","why":"w"}]`, '~~~JSON', '~~~'))],
    ['a list without a label', other(fence(`[{${bug}}]`, '```'))],
    ['other code', other(fence('const a = [1];', '```js'))],
    ['other output', other(fence('[ok] 3 files', '```'))],
    ['a number alone', other(fence('12', '```'))],
    ['no value', other(fence('null', '```'))],
    ['a list under another label', other(fence(`[{${bug}}]`, '```text'))],
    ['code that opens with brackets', other(fence('[]string{"a"}\n{ return }', '```go'))],
    ['a diagram', other(fence('flowchart LR\n  A{"x"} -->|yes| B', '```mermaid'))],
    ['a link that starts with a quote', other('["quoted" words](http://a): fine.')],
    ['a quote in a sentence', other('The key "id": is a word here.')],
    ['a quoted list', other(`> \`\`\`json\n> [\n> {${bug}}\n> ]\n> \`\`\``)],
    ['closed by a longer fence', other(`${fence(`[{${bug}}]`, '```json', '````')}\n\nWords.`)],
    ['the word in a sentence', other('```json``` is the form.\n\nWords.')],
  ], async (what, body) => assert.equal(await run(body), '', what));
});

test('pr text: a row of a finding outside the Review Ledger is reported', async () => {
  const rows = ['| F1 | 1 | R1 |', '| F1 score | 0.9 |', '- F1: fixed | or not', '| F1 (repaired) | x |', '| ~~F1~~ race | x |', '| **F1** | x |', '| `F1` | x |', '| [F1](http://a) | x |', '| [F1][a] | x |', '| <b>F1</b> | x |', '|F12|x|', '> | F1 | x |', 'F1 | race | x', '<tr><td>F1</td><td>race</td></tr>', '<table><tr>\n<td>F1</td>\n</tr></table>', '<tr><th>F1</th></tr>', '\t| F1 | x |', '| ~~F1~~ | x |', '<b>F1</b> | x', '- [x] F1 | x'];
  const missed = [];
  await each([
    ...['### Round 3 ledger', '### Round 3 by Codex'].map((title) => [title, other(`${title}\n\n| F1 | race |`)]),
    ...rows.map((row) => [row, other(row)]),
  ], async (what, body) => (/^[\t> ]*\||<t[drh]/.test(what) || what.startsWith('###') ? /is not a table/ : /is not read/).test(await run(body)) || missed.push(what));
  assert.deepEqual(missed, []);
  await each(['F1 and F2 are fixed.', ...['| Key | F1 |', '| f32 | a float |', '| F1a | x |', '| UTF8 | x |'].map((row) => `| Now | Later |\n|---|---|\n${row}`)].map((text) => [text]), async (text) => assert.equal(await run(other(text)), '', text));
});

const LEDGER = `### Review Ledger

| ID | Round | Origin | Pass / Checkpoint | Level | Kind | Status | Summary |
|---|---|---|---|---|---|---|---|
| F1 | 1 | R1 | Pass C: D4 | BLOCKER | race | FIXED (abc, a test) | 2 findings in one, blocker |
| F2 | 1 | DELTA | Pass A | NIT | none | DEFERRED | x |`;

const SEP = '|---|---|---|---|---|---|---|---|';

test('pr text: the Review Ledger is read in the form of pr-review, and its kinds count', async () => {
  const text = other(LEDGER);
  const missed = [];
  await each([
    ['as it should be', text, /^$/],
    ['escaped pipes in a cell', text.replace(' | x |', ' | a \\|\\| b |'), /^$/],
    ['an aligned line below the head', text.replace(SEP, `| :--- | ---: ${SEP.slice(8)}`), /^$/],
    ['no line below the head', text.replace(`${SEP}\n`, ''), /Review Ledger/],
    ['a row in place of that line', text.replace(SEP, '| F9 | 1 | R1 | a | NIT | speed | b | c |'), /Review Ledger/],
    ['a line with too few cells', text.replace(SEP, SEP.slice(4)), /Review Ledger/],
    ['a line with too many cells', text.replace(SEP, `|---${SEP}`), /Review Ledger/],
    ['a head without a line', other(LEDGER.split('\n').slice(0, 3).join('\n')), /Review Ledger/],
    ['a kind behind an escaped pipe', text.replace('Pass C: D4 | BLOCKER | race', 'Pass C \\| D4 | BLOCKER | speed'), /F1: "speed" is not a kind/],
    ['an empty cell', text.replace(' | x |', ' ||'), /Review Ledger/],
    ['a row without its pipe', text.replace('| F2 |', 'F2 |'), /is not read/],
    ['a kind that is only in the ledger', text.replace('Kinds: logic, race', 'Kinds: logic').replace('| 1 | race | A | B |', '| 1 | none | A | B |'), /stand on one line: "Kinds: logic, race"/],
    ['a kind that nobody knows', text.replace('BLOCKER | race', 'BLOCKER | speed'), /"speed" is not a kind/],
    ['a level that nobody knows', text.replace('| BLOCKER |', '| BAD |'), /Review Ledger/],
    ['another head', text.replace('| Origin ', ''), /Review Ledger/],
    ['a row that is too short', text.replace(' | x |', ' |'), /Review Ledger/],
    ['a finding twice', text.replace('| F2 |', '| F1 |'), /Review Ledger/],
    ['two ledgers', other(`${LEDGER}\n\n${LEDGER}`), /Review Ledger/],
    ['no rows', other(LEDGER.split('\n').slice(0, 4).join('\n')), /^$/],
    ['another title', text.replace('Review Ledger', 'The Review Ledger'), /is not a table/],
  ], async (what, body, want) => want.test(await run(body)) || missed.push(what));
  assert.deepEqual(missed, []);
});

test('pr text: the app build is needed when ci-scope.mjs says so', async () => {
  const app = places.find(([file]) => file.startsWith('src-tauri/'))[1];
  const body = first.replace(/ok on [0-9a-f]{40}/g, `ok on ${app}`);
  git('checkout', '-q', app);
  assert.match(await run(body, app), /^"\$ scripts\/check\.sh app": src-tauri\/b\.rs changed since/);
  assert.equal(await run(body.replace(/not needed: .*/, `ok on ${app}`), app), '');
  git('checkout', '-q', head);
});

test('pr text: code for macOS needs the server check on macOS, also when it is taken out', async () => {
  git('checkout', '-q', '-b', 'mac', main);
  const added = commit('server/mac.rs', '#[cfg(target_os = "macos")]');
  git('update-ref', 'refs/remotes/origin/mac', added);
  const removed = commit('server/mac.rs', 'nothing');
  for (const [at, base] of [[added, 'main'], [removed, 'mac']]) {
    git('checkout', '-q', at);
    const below = base === 'main' ? '' : ` --base ${base}`;
    const body = first.replace(/ok on [0-9a-f]{40}/g, `ok on ${at}`).replace('mjs --count\n  --count', `mjs --count${below}\n  --count${below.replaceAll(' ', ',').replace(/^,/, ',')}`).replace('<bugs>', `<bugs>${below}`);
    assert.match(await run(body, at, base), /"\$ scripts\/check\.sh server # on macOS" is followed by/);
    assert.equal(await run(body.replace('check.sh server', 'check.sh server # on macOS'), at, base), '');
  }
  git('checkout', '-q', head);
});

test('pr text: a pull request on top of another one is compared with that one', async () => {
  git('update-ref', 'refs/remotes/origin/below', changed);
  const body = first.replace(/ok on [0-9a-f]{40}/g, 'not needed: only documents').replace('--count\n  --count:', '--count --base below\n  --count,--base,below:').replace('<bugs>', '<bugs> --base below');
  assert.equal(await run(body, head, 'below'), '');
  assert.match(await run(body, head), /server": .* changed since/);
  assert.match(await run(body, head, 'gone'), /origin\/gone is not here: run git fetch/);
});

const HEADS = ['Now | Later', 'Before | Now', 'Problem | Before | Now', 'Promise | Proof', 'Rule | Proof', 'Case | Rule | Result | Proof', 'Case | Rule | State / Input | History | Entry | Expected | Proof', 'Target | Callers found | Inspected | Result', 'Risk | What limits it', 'Light | Dark'];
const table = (head, row = 'x') => `| ${head} |\n|${head.split(' | ').map(() => '---').join('|')}|\n| ${row} |`;

test('pr text: a table that is not on the list is reported once, by its first line', async () => {
  const use = `is not a table of this text: use one of ${HEADS.join(' · ')}, or a list\n`;
  const tables = [
    '### Round 3 by Codex\n\n| # | Level | Problem |\n|---|---|---|\n| 1 | FIX | copy.mjs hangs |',
    '| ID | Level | Status | Summary |\n|---|---|---|---|\n| R3-1 | FIX | OPEN | hangs |',
    '| Target | Callers | Read | Result |\n|---|---|---|---|\n| a | b | c | d |',
    '| Now | Later | More |\n|---|---|---|', '| Now | Later |\n| a | b |', '| Now | Later |\n|---|', '| Now | Later |\n|---|---|---|', '| Now | Later |\n| - | x |',
    '| Now | Later\n|---|---|', 'x | Now | Later |\n|---|---|', '|x|', '> | a | b |', '- | a |', '* | a |', '+ | a |', '12. | a |', '3) | a |', '  | a |', '> - | a |',
    '> | Now | Later |\n> |---|---|', 'Now | Later\n---|---\n1 | 2', 'a | b\n:-- | --:', '> a | b\n> --- | ---\n> c | d', '- a | b\n  ---|---', 'a |\n---|',
    '<table>\n<tr>\n<td>1</td>\n</tr>\n</table>', '<TABLE border="1">', 'Words <td>1</td>', '<th scope="col">', '</tr>',
    '| # | Level |\n|---|---|\n| F1 | APPROVE |',
  ];
  const missed = [];
  await each(tables.map((text) => [text]), async (text) => {
    const lines = text.split('\n');
    const first = lines[0].startsWith('###') ? lines[2] : lines[0];
    const said = await run(other(text));
    if (said !== `"${first.trim()}" ${use}`) missed.push([text, said]);
  });
  assert.deepEqual(missed, []);
  await each([
    ...HEADS.map((head) => [table(head)]),
    ['|Now|  Later |\n| :--- | ---: |\n|a|b'],
    ['  | Now | Later |\n  |---|---|\n  | a \\| b | c |'],
    ['Run `ls | wc -l` and then a || b.\n\n---'],
    ['Words with a | pipe.\n---'],
    ['A line.\n|---|'.split('\n')[0]],
    ['The `<table>` and `<td>` tags.'],
    ['- [ ] a task\n- [x] [a link](http://a) ![image](a.png)'],
    [fence('ls \\\n  | sort\n<table>\na | b\n---+---', '```sh')],
    [fence(' id | name\n----+------\n  1 | a', '```')],
    [fence('let f = |a| a + 1;\n| b', '```rust')],
    [fence('graph TD\n  A -->|yes| B', '```mermaid')],
  ], async (text) => assert.equal(await run(other(text)), '', text));
  const inside = [table('Now | Later', 'F1 | x'), table('Now | Later', '2 findings | x'), table('Before | Now', 'APPROVE | x'), table('Light | Dark', 'Review 2: | x'), `${table('Now | Later')}\n| F2 | y |`];
  await each(inside.map((text) => [text]), async (text) => assert.match(await run(other(text)), /^"\| .*" is not read: .*\n$/, text));
  // In a block any head counts, one of the list too, because no table there is read.
  const review = '| # | Level | Problem |\n|---|---|---|\n| 1 | FIX | copy.mjs hangs |';
  const hidden = [
    fence(review, '```text'), fence(review, '```markdown'), fence(review, '~~~', '~~~'), fence(table('Now | Later'), '```sh'), fence('| a |\n|---|', '```'),
    fence(`Words\n\n${review}`, '```text'), fence('a | b\n--- | ---', '```text'), fence('> | a |\n> |---|', '```text'),
  ];
  await each(hidden.map((text) => [text]), async (text) => {
    const head = text.split('\n').find((row, i, rows) => row.includes('|') && /^[> |:-]+$/.test(rows[i + 1] ?? ''));
    assert.equal(await run(other(text)), `"${head.trim()}" ${use}`, text);
  });
  // What is wrongly taken for a fence hides no table. The fixture's own table after it is then in a block too.
  await each([`<!--\n\`\`\`\n-->\n\n${review}`, `    \`\`\`\n\n${review}`].map((text) => [text]), async (text) => {
    assert.ok((await run(other(text))).startsWith(`"| # | Level | Problem |" ${use}`), text);
  });
  // The last line of all has none below it.
  assert.equal(await run(`${first.trimEnd()}\n\n| Now | Later |`), `"| Now | Later |" ${use}`);
  assert.equal(await run(other('Words\n|---|')), `"|---|" ${use}`);
  assert.equal(await run(other('| a |\n\n| b |')), `"| a |" ${use}"| b |" ${use}`);
});

test('pr text: a line that starts like JSON is reported', async () => {
  const lines = ['{"id": "F21", "detail": "hangs"}', '[{"a": 1}]', '"key": value', '  "key" : 1,', '- {"a": 1}', '> [ {"a": 1}', '2. {"a": 1}', '[\n  {\n    "id": "F21",\n  }\n]'];
  const missed = [];
  await each(lines.map((text) => [text]), async (text) => /^".*" is not read: /.test(await run(other(text))) || missed.push(text));
  assert.deepEqual(missed, []);
});

test('pr text: it says so when it looks at another state, or GitHub does not answer', async () => {
  write('docs/new.md', 'not committed');
  assert.match(await run(good), new RegExp(`^run this on the last commit of the pull request, ${head.slice(0, 8)}, with`));
  rmSync(join(dir, 'docs/new.md'));
  git('checkout', '-q', changed);
  assert.match(await run(good), /^run this on the last commit of the pull request/);
  git('checkout', '-q', head);
  write('bin/gh', '#!/bin/sh\necho no network >&2\nexit 1\n');
  assert.match(await run(good), /^gh pr view failed: no network/);
});
