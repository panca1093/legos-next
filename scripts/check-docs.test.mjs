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
      'docs/a.md': 'AGENTS.md "Agents" and `page.md` "The goal: `api_key` & v2", page.md "same."\nsaid in AGENTS.md. "Gone"\nunknown.md "Gone"\n```\nAGENTS.md "Gone"\n```\nAGENTS.md **Gone**',
    },
    want: [],
  },
  {
    name: 'a number used twice in the list of a verify entry',
    files: {
      '.agents/skills/verify-legos/features/chat.md': '# Chat\n## Sub-features\n- `SES-1` One\n- `SES-2` Two, like `SES-1`\n- `SES-1` Three\n## Driving it by hand\n- `SES-2`: open it\n- `SES-2`: again',
    },
    want: ['.agents/skills/verify-legos/features/chat.md:5: SES-1 is already used on line 3: give this one the next free number'],
  },
  {
    name: 'a plan that says it is in review',
    files: {
      '.agents/adr-docs/plan-a.md': '# A\n\nStatus: step 1 is in review: PR 1\n\nWhat was in review is told here.',
      '.agents/adr-docs/plan-b.md': '# B\n\nStatus: building, step 1 is built',
      '.agents/adr-docs/spec-c.md': '# C\n\nStatus: in review by the owner',
    },
    want: ['.agents/adr-docs/plan-a.md:3: a plan is written as it will be true after the merge: say what is built and what is left, not "in review"'],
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
