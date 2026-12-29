import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('./check-docs.mjs', import.meta.url));

const page = (body) => `---\ntype: Standard\n---\n${body}\n`;

const good = {
  'README.md': [
    '# Studio',
    '[wiki](docs/wiki/index.md) [root](/AGENTS.md) [folder](docs/wiki/) [code](src/a%20b.js "title")',
    '![logo](logo.png) [![badge](logo.png)](https://example.com) <mailto:a@b.c> [mail](mailto:a@b.c)',
    '[here](#studio) [there](docs/wiki/page.md#the-goal-api_key--v2)',
    '[twice](docs/wiki/page.md#same) [again](docs/wiki/page.md#same-1) [linked](docs/wiki/page.md#see-the-guide)',
    '[code line](src/a%20b.js#L1) [angle](<src/a b.js>)',
    '[ref]: logo.png',
    '[letters](docs/more.md#über-uns) [html](docs/more.md#a-b) [image](docs/more.md#big--logo)',
  ].join('\n'),
  'AGENTS.md': '# Agents',
  'logo.png': 'png',
  'src/a b.js': '',
  'docs/more.md': '---\nnote: "[gone](gone.md)"\n---\n## Über _uns_\n## a<br> b\n## Big ![x](../logo.png) logo',
  'docs/wiki/index.md': '# Wiki\n[page](page.md)',
  'docs/wiki/log.md': '# Log',
  'docs/wiki/page.md': page("## The **goal**: `api_key` & v2\n## Same\n## Same\n## See [the guide](index.md) ##"),
  // Not one of the checked places.
  'server/notes.md': '[gone](gone.md)',
};

const cases = [
  { name: 'a good repo', files: {}, want: [] },
  { name: 'a broken link', files: { 'AGENTS.md': 'text\n[gone](docs/gone.md)' }, want: ['AGENTS.md:2: broken link: docs/gone.md'] },
  { name: 'a link out of the repo', files: { 'AGENTS.md': '[up](../x.md)' }, want: ['AGENTS.md:1: broken link: ../x.md'] },
  { name: 'a broken definition', files: { 'AGENTS.md': '[ref]: gone.md' }, want: ['AGENTS.md:1: broken link: gone.md'] },
  // Works on a Mac, breaks on GitHub.
  { name: 'wrong upper case', files: { 'docs/a.md': '[page](WIKI/page.md)' }, want: ['docs/a.md:1: broken link: WIKI/page.md'] },
  { name: 'a missing image', files: { 'docs/a.md': '![shot](shot.png)' }, want: ['docs/a.md:1: broken link: shot.png'] },
  { name: 'a broken heading in the same file', files: { '.agents/a.md': '# One\n[two](#two)' }, want: ['.agents/a.md:2: broken heading: #two'] },
  {
    name: 'a broken heading in another file',
    files: { 'docs/a.md': '[same](wiki/page.md#same-2)' },
    want: ['docs/a.md:1: broken heading: wiki/page.md#same-2'],
  },
  {
    name: 'a heading inside a code block',
    files: { 'docs/a.md': '```\n# Hidden\n```\n[hidden](#hidden)' },
    want: ['docs/a.md:4: broken heading: #hidden'],
  },
  {
    name: 'links inside code are ignored',
    files: {
      'docs/a.md': '```md\n[gone](gone.md)\n```\n~~~~\n~~~\n[gone](gone.md)\n~~~~\n> ```\n> [gone](gone.md)\n> ```\n`[gone](gone.md)` and ``a ` [gone](gone.md)``',
    },
    want: [],
  },
  {
    name: 'a code block that starts on a list line',
    files: { 'docs/a.md': '1. ```bash\n   [gone](gone.md)\n   ```\n- ```\n  x\n  ```\n[late](late.md)\n## Later\n[later](#later)' },
    want: ['docs/a.md:7: broken link: late.md'],
  },
  {
    name: 'a file deleted but not yet removed from git',
    files: { 'docs/a.md': '[old](old.md)', 'docs/old.md': '# Old' },
    deleted: 'docs/old.md',
    want: ['docs/a.md:1: broken link: old.md'],
  },
  { name: 'a wiki page without a header', files: { 'docs/wiki/page.md': '# Page\n## The **goal**: `api_key` & v2\n## Same\n## Same\n## See the guide' }, want: ['docs/wiki/page.md:1: no header with a type'] },
  {
    name: 'a wiki page with an empty type',
    files: { 'docs/wiki/new.md': '---\ntype: ""\n---', 'docs/wiki/index.md': '[page](page.md) [new](new.md)' },
    want: ['docs/wiki/new.md:1: no header with a type'],
  },
  { name: 'a wiki page missing in the index', files: { 'docs/wiki/new.md': page('') }, want: ['docs/wiki/new.md:1: not linked from docs/wiki/index.md'] },
  { name: 'a wiki folder without an index', files: { 'docs/wiki/sub/new.md': page('') }, want: ['docs/wiki/sub/new.md:1: not linked from docs/wiki/sub/index.md'] },
  {
    name: 'a named section that moved, in each way of naming it',
    files: {
      'docs/a.md': 'AGENTS.md "Gone"\n`AGENTS.md`, "Gone"\n[AGENTS.md](../AGENTS.md) *Gone*\n[the rules](../AGENTS.md) ("Gone")\n`docs/wiki/page.md` "Gone"\nwiki/page.md "Gone"\npage.md "Gone"',
    },
    want: ['AGENTS.md', 'AGENTS.md', 'AGENTS.md', 'AGENTS.md', 'docs/wiki/page.md', 'docs/wiki/page.md', 'docs/wiki/page.md'].map(
      (file, i) => `docs/a.md:${i + 1}: no section "Gone" in ${file}: name the section and file where it is now`,
    ),
  },
  {
    name: 'a named section that is there, and quotes that name none',
    files: {
      'docs/a.md': 'AGENTS.md "Agents" and `page.md` "The goal: `api_key` & v2", page.md "same."\nsaid in AGENTS.md. "Gone"\n[web](https://a.b/c.md) "Gone" and https://a.b/c.md "Gone"\nrun `rg -n AGENTS.md "TODO"` first\nread AGENTS.md, *then* stop\n```\nAGENTS.md "Gone"\n```\nAGENTS.md **Gone**',
    },
    want: [],
  },
  {
    name: 'a named section that cannot be looked up',
    files: { 'docs/a.md': 'old.md "Gone"\n`index.md` "Wiki"\n[page](wiki/page.md#same) "Gone"\nAGENTS.md “Gone”', 'docs/b/index.md': '# B' },
    want: [
      'docs/a.md:1: "Gone" is looked for in old.md, which is no file here or fits several: write its path from the top of the repository, or put the whole text in code when it names no section',
      'docs/a.md:2: "Wiki" is looked for in index.md, which is no file here or fits several: write its path from the top of the repository, or put the whole text in code when it names no section',
      'docs/a.md:3: no section "Gone" in docs/wiki/page.md: name the section and file where it is now',
      'docs/a.md:4: no section "Gone" in AGENTS.md: name the section and file where it is now',
    ],
  },
  {
    name: 'a verify entry without a list of numbers',
    files: { '.agents/skills/verify-legos/features/b.md': '# B\n## Features\n- `B-1` One', '.agents/skills/verify-legos/features/README.md': '# Entries' },
    want: ['.agents/skills/verify-legos/features/b.md:1: no list under "## Sub-features": the numbers cannot be checked'],
  },
  {
    name: 'every number of an item counts, and an indented detail is no item',
    files: { '.agents/skills/verify-legos/features/a.md': '# A\n## Sub-features\n- `A-1`, `A-2` and `A-3` One\n  - `A-1` holds here too\n- `A-4` and `A-3` Two\n- `A-2` Three' },
    want: [[5, 'A-3'], [6, 'A-2']].map(([line, number]) => `.agents/skills/verify-legos/features/a.md:${line}: ${number} is already used on line 3: give this one the next free number`),
  },
  {
    name: 'a number used twice in the list of a verify entry',
    files: {
      '.agents/skills/verify-legos/features/chat.md': '# Chat\n## Sub-features\n- `SES-1` One\n- `SES-2` Two, like `SES-1`\n- `SES-1` Three\n## Driving it by hand\n- `SES-2`: open it\n- `SES-2`: again',
    },
    want: ['.agents/skills/verify-legos/features/chat.md:5: SES-1 is already used on line 3: give this one the next free number'],
  },
  {
    name: 'a plan without a status line',
    files: { '.agents/adr-docs/plan-a.md': '# A\n\n**Status:** built', '.agents/adr-docs/plan-b.md': '# B\n\nStatus:' },
    want: ['a', 'b'].map((plan) => `.agents/adr-docs/plan-${plan}.md:1: no line that starts with "Status:" and says how far the plan is`),
  },
  {
    name: 'every problem at once',
    files: { 'AGENTS.md': '[a](a.md)\n[b](b.md)' },
    want: ['AGENTS.md:1: broken link: a.md', 'AGENTS.md:2: broken link: b.md'],
  },
];

for (const { name, files, deleted, want } of cases) {
  test(`docs: ${name}`, () => {
    const dir = mkdtempSync(join(tmpdir(), 'docs-'));
    for (const [file, text] of Object.entries({ ...good, ...files })) {
      mkdirSync(dirname(join(dir, file)), { recursive: true });
      writeFileSync(join(dir, file), text);
    }
    spawnSync('git', ['init', '-q'], { cwd: dir });
    spawnSync('git', ['add', '-A'], { cwd: dir });
    if (deleted) rmSync(join(dir, deleted));
    // From a folder inside the repo, to prove that the place it is started from does not matter.
    const { status, stdout, stderr } = spawnSync(process.execPath, [script], { cwd: join(dir, 'docs'), encoding: 'utf8' });
    rmSync(dir, { recursive: true });
    assert.deepEqual(stderr.split('\n').filter(Boolean), want);
    assert.equal(status, want.length ? 1 : 0);
    if (!want.length) assert.match(stdout, /^docs: \d+ files, \d+ links: ok\n$/);
  });
}

// One right way each, and everything else is reported: the cases try to get something past it.
function check(files) {
  const dir = mkdtempSync(join(tmpdir(), 'docs-'));
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    writeFileSync(join(dir, file), text);
  }
  spawnSync('git', ['init', '-q'], { cwd: dir });
  spawnSync('git', ['add', '-A'], { cwd: dir });
  const { stdout, stderr } = spawnSync(process.execPath, [script], { cwd: dir, encoding: 'utf8', maxBuffer: 1 << 24 });
  rmSync(dir, { recursive: true });
  assert.match(stdout + stderr, /^(docs: |\S+:\d+: )/, 'the script did not finish');
  return stderr;
}

const right = [
  '`A-1` Text', '`A-1` (G15) A text', '`A-1` **Forget** asks', '`A-1` *Test* hides', '`A-1` `GET /x` returns', '`A-1` Über uns', '`A-1` Names in UTF-8 stay',
  '`A-1` A text like `A-4`', '`A-1`, `A-4` Text', '`A-1` and `A-4` Text', '`A-1`, `A-2` and `A-4` Text',
];
const between = [
  ',', ' , ', ', ', ' and ', ' or ', ', and ', ', or ', ' & ', ' + ', '/', ' / ', '-', ' - ', '–', ' – ', '—', ' — ', '..', '...', '…', ' to ', ' through ', ' until ', ' up to ', ' plus ', ' as well as ',
  '; ', ': ', ' ', '  ', ' | ', ' ~ ', ' → ', ' (', ' [', ' **and** ',
];
const second = ['`A-4`', 'A-4', '4', '`4`', '**`A-4`**', '_A-4_'];
const wrong = [
  'A-1 Text', '**`A-1`** Text', '[`A-1`](x.md) Text', '[ ] `A-1` Text', '`a-1` Text', '`A1` Text', '`A-1`Text', '`A-1`: Text', '`A-1`', '`A-1` text', '`A-1` `studio doctor` runs', '``A-1`` Text',
  '`A-1, A-4` Text', '`A-1..4` Text', '`A-1` and `A-4` and `A-5` Text', '`A-1`, `A-4`, Text',
  ...between.flatMap((mark) => second.map((number) => `\`A-1\`${mark}${number} Text`)).filter((item) => !right.includes(item)),
];

test('docs: a verify item is written in the one right way, or it is reported', () => {
  const entry = (items) => ({ 'AGENTS.md': '# A', '.agents/skills/verify-legos/features/a.md': `# A\n## Sub-features\n${items.join('\n')}` });
  for (const item of right) assert.equal(check(entry([`- ${item}`])), '', item);
  const lines = [...wrong.map((item) => `- ${item}`), '* `A-1` Text', '+ `A-1` Text', '1. `A-1` Text', '1) `A-1` Text', ' - `A-1` Text'];
  const reported = check(entry(lines));
  assert.deepEqual(lines.filter((_, i) => !reported.includes(`a.md:${i + 3}: write the item as - `)), []);
  assert.match(reported, /where the text starts with a capital letter/);
});

test('docs: a plan says "in review" nowhere, except in quotes or code', () => {
  const plan = (text) => check({ 'AGENTS.md': '# A', '.agents/adr-docs/plan-a.md': `# A\n\n${text}\n` });
  for (const [line, text] of [
    [3, 'Status: step 1 is in review: PR 1'], [3, 'Status: _in review_'], [3, 'Status: __In review__'], [3, 'Status: **in** review'], [3, 'Status: in-review'], [3, 'Status: in  review'], [3, 'Status: in\u00a0review'],
    [3, 'Status: ~~in review~~ built'], [3, 'Status: in\nreview'], [5, 'Status: built\n\n**Status:** in review'], [7, 'Status: built\n\n| Step | Status |\n|---|---|\n| 1 | in review |'],
    [9, 'Status: built\n\n## Status\n\n### One\n\nIn review.'], [5, 'Status: built\n\n- [ ] step 2 (in review)'], [5, 'Status: built\n\n> in review'],
  ]) assert.match(plan(text), new RegExp(`^\\.agents/adr-docs/plan-a\\.md:${line}: a plan is written as it will be true after the merge: `), text);
  for (const text of ['A goal moves to "in review".', 'It shows `in review`.', 'Built in reviewed parts.', 'We begin review soon.', 'Checked in, review follows.', 'In reviews of others.', 'Within review time.'])
    assert.equal(plan(`Status: built\n\n${text}`), '', text);
});

test('docs: a section named right after its file is there, or it is reported', () => {
  const docs = (text) => check({ 'AGENTS.md': '# A\n## Here\n## The `api_key` & more', 'docs/x/one.md': '# One', 'docs/a.md': text });
  const files = [
    'AGENTS.md', '`AGENTS.md`', '**AGENTS.md**', '**`AGENTS.md`**', '(AGENTS.md)', '[r](../AGENTS.md)', '[r](../AGENTS.md#here)', '[r](<../AGENTS.md>)', '[r]( ../AGENTS.md )', '[r](../AGENTS.md "t")',
    '[`AGENTS.md`](../AGENTS.md)', '/AGENTS.md', '../AGENTS.md', 'AGENTS.md#here', './x/one.md', 'x/one.md', 'one.md', 'gone.md',
  ];
  const titles = ['"Gone"', '“Gone”', "'Gone'", '‘Gone’', '("Gone")', '*Gone*', '_Gone_', '(*Gone*)', '*"Gone"*', '"`Gone`"', '"*Gone*"'];
  const marks = [' ', '  ', ', ', ' section ', ', section ', ' § ', ' > ', ' → '];
  for (const text of [...files.map((file) => `${file} "Gone"`), ...titles.map((title) => `AGENTS.md ${title}`), ...marks.map((mark) => `AGENTS.md${mark}"Gone"`)])
    assert.match(docs(text), /^docs\/a\.md:1: .*"[`*]?Gone[`*]?" (in|is looked for)/, text);
  for (const text of [
    'AGENTS.md "Here"', 'AGENTS.md, section "The `api_key` & more"', '[r](../AGENTS.md "a title of the link")', 'run `rg AGENTS.md "x"`', 'AGENTS.md. "Gone"', 'AGENTS.md; "Gone"', 'AGENTS.md: "a quote"', 'AGENTS.md says "Gone"',
    'read AGENTS.md, *then* stop', '| AGENTS.md | "Gone" |', '"see AGENTS.md" and "more"', "AGENTS.md's rules and one.md's", 'https://a.b/c.md "Gone"', '[web](https://a.b/c.md) "Gone"', 'AGENTS.md **Gone**', 'AGENTS.md `Gone`',
  ]) assert.equal(docs(text), '', text);
});
