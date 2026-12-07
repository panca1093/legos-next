# Status

The five run states with fixed icon, colour and word: working, needs, done, failed, queued.

- Props: `state` working|needs|done|failed|queued, optional children to replace the word (“Merged”, “2 approvals”), `compact` for icon only (dense rows; the word becomes the tooltip).
- The meaning never changes: `accent` working, `warn` needs you, `ok` done, `danger` failed, `muted` queued.
- Done and failed are told apart by icon (check vs x), not hue alone.
