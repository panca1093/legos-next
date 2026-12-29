import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

const script = join(import.meta.dirname, 'repeats.mjs');
const table = (held = '-') => `# Rules\n\n## Kinds of problems\n\n| Kind | What | Held by |\n|---|---|---|\n| \`race\` | Two at once | ${held} |\n| \`restart\` | Lost | - |\n\n## Next\n\n| \`other\` | not a kind | - |\n`;
const pr = (number, body, createdAt = '2027-01-10T08:00:00Z') => ({ number, body, createdAt });

// Runs the script with a fake gh that answers with these pull requests, or fails.
function run(prs, agents = table()) {
  const root = mkdtempSync(join(tmpdir(), 'repeats-'));
  writeFileSync(join(root, 'AGENTS.md'), agents);
  writeFileSync(join(root, 'prs.json'), JSON.stringify(prs ?? []));
  writeFileSync(join(root, 'gh'), prs ? `#!/bin/sh\ncat "${root}/prs.json"\n` : '#!/bin/sh\necho "not logged in" >&2\nexit 4\n', { mode: 0o755 });
  const { status, stdout, stderr } = spawnSync(process.execPath, [script, root], { encoding: 'utf8', env: { ...process.env, PATH: `${root}:${process.env.PATH}` } });
  rmSync(root, { recursive: true, force: true });
  return { status, output: stdout + stderr };
}

const cases = [
  { name: 'no pull request names a kind', prs: [pr(1, 'Text')], status: 0, says: /0 of 1 pull requests/ },
  { name: 'a kind seen once', prs: [pr(1, 'Kinds: race'), pr(2, 'Kinds: none')], status: 0, says: /2 of 2 pull requests/ },
  { name: 'twice in one pull request is one', prs: [pr(1, 'Kinds: race, race')], status: 0, says: /ok/ },
  { name: 'a kind seen in two pull requests', prs: [pr(1, 'Kinds: race'), pr(2, 'Kinds: restart, race')], status: 1, says: /race: #1, #2/ },
  { name: 'the line as people write it', prs: [pr(1, 'a\r\n**Kinds:** `race`\r\nb'), pr(2, '- Kinds: Race.')], status: 1, says: /race: #1, #2/ },
  ...['**Kinds**: race', '> Kinds: race', '## Kinds: race', '`Kinds: race`', '1. Kinds: race', '| Kinds: race |', '_Kinds_: race', '+ Kinds: race', 'kinds: race', '<b>Kinds:</b> race', '&nbsp;Kinds: race', '<b>Kinds</b>: <code>race</code>', '- [x] Kinds: race', '<p>Kinds: race</p>', '<!-- Kinds: race'].map((line) => ({ name: `also written as ${line}`, prs: [pr(1, line), pr(2, line)], status: 1, says: /^race: #1, #2/m })),
  { name: 'a line without a kind', prs: [pr(1, 'Kinds:'), pr(2, 'Kinds:\n- race')], status: 1, says: /#1, #2: .*same line/ },
  { name: 'a sentence about the line is not the line', prs: [pr(1, 'The body gets `Kinds: race`.'), pr(2, 'All kinds: race'), pr(3, '<p>The body gets <code>Kinds: race</code></p>'), pr(4, '- [x] the Kinds: race')], status: 0, says: /0 of 4/ },
  { name: 'a held kind starts to count again after the date', agents: table('`scripts/x.mjs`, 2027-01-10'), prs: [pr(1, 'Kinds: race'), pr(2, 'Kinds: race'), pr(3, 'Kinds: race', '2027-01-11T08:00:00Z')], status: 0, says: /ok/ },
  { name: 'a held kind that comes back twice', agents: table('`scripts/x.mjs`, 2027-01-09'), prs: [pr(1, 'Kinds: race'), pr(2, 'Kinds: race')], status: 1, says: /race: #1, #2 .*scripts\/x\.mjs/ },
  { name: 'a check without a date', agents: table('`scripts/x.mjs`'), prs: [], status: 1, says: /race: .*date/ },
  { name: 'a kind that is not in the table', prs: [pr(7, 'Kinds: other')], status: 1, says: /other: #7 .*not in AGENTS\.md/ },
  { name: 'no table', agents: '# Rules\n', prs: [], status: 1, says: /no table/ },
  { name: 'GitHub does not answer', prs: null, status: 1, says: /not logged in/ },
];

for (const { name, prs, agents, status, says } of cases) {
  test(name, () => {
    const result = run(prs, agents);
    assert.equal(result.status, status, result.output);
    assert.match(result.output, says);
  });
}

test('the table in AGENTS.md can be read', () => {
  const later = '2999-01-01T00:00:00Z';
  const { output } = run([pr(1, 'Kinds: stale-doc', later), pr(2, 'Kinds: stale-doc', later)], readFileSync(join(import.meta.dirname, '..', 'AGENTS.md'), 'utf8'));
  assert.match(output, /^stale-doc: #1, #2 came back/m);
});
