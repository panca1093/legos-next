# Plan: One web source

Status: planned; removing `prototype/` waits for the owner's decision · PRs: none yet

**Goal:** `web/` is the only source for screens. New screens are designed there with sample data.

| Step | Work | Done when |
|---|---|---|
| 1 | Demo mode: `web/` runs with sample data and no server | Every screen that stays opens in demo mode |
| 2 | Port or drop the three screens that exist only in the prototype | Owner's choice is written here |
| 3 | Move the tools that read `prototype/`: design checks, design-system card | They run on `web/` |
| 4 | Change the design rules in `AGENTS.md`, delete `prototype/` | No path to it is left |
| 5 | Sort `web/src/components` into folders: app, chat, work, agents, connections, spaces, settings, onboarding, ui | Moves only |
| 6 | Split the largest screens, one PR each: `App`, Settings, Agents | e2e unchanged |

Sizes for step 6 are measured again after PR #74, which rewrites Settings and Agents.

## Results

None yet.
