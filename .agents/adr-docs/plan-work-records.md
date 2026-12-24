# Plan: Work records

Status: part 1 done, wiki started with the standards, parts 2 and 3 can start now that PR #74 and PR #77 are merged · Started 2026-12-23 · PRs: [#78](https://github.com/panca1093/legos-next/pull/78) (part 1)

## Decisions

- Work records live in `.agents/adr-docs/`, named `spec-<feature>.md` and `plan-<feature>.md`. No code numbers in names (owner, 2026-12-23).
- One pair per feature, not per PR.
- `docs/` has two folders, `architecture/` and `wiki/`, and no version folders. Git keeps the old versions (owner, 2026-12-23).
- One architecture page leads to one or more pairs of spec and plan (owner, 2026-12-23).
- The guide is its own page, [work-records.md](../refs/work-records.md). The development workflow gets three documents: a short page in `refs/`, the knowledge and history behind it in `docs/wiki/`, and the skill `zone-dev` that agents run (owner, 2026-12-23).

## Part 1: done with this change

| Before | Now |
|---|---|
| `docs/v0.3.0/adr.md`, `spec.md` | In the spec of each feature |
| `docs/v0.2.0/07-spec.md` | Feature sections moved out; decisions for the whole app, words and rules stay |
| `docs/v0.3.0/g4`, `g5`, `g7`, `g11`, `g12`, `g15` plans | Files named after their feature |
| `ui-audit.md`, `brainstorm-any-work-and-checks.md` | `plan-ui-audit.md`, `spec-agents-for-any-work.md` |

The text was moved word for word. A script compared every line; only old titles and status headers were left out, and git still has them.

## Part 2: after PR #74 and PR #77

That PR changes `docs/v0.3.0/plan.md` and adds the `g13` files, so these wait.

| Step | Work | Done when |
|---|---|---|
| 1 | Bring this branch up to date. Expect a small conflict in `plan.md`, where only links changed | No conflict left |
| 2 | `g13-design.md` becomes `spec-studio-settings.md`; `g13-plan.md` and `g13-phase-a.md` become `plan-studio-settings.md`; its example page moves along | Links work |
| 3 | Split `plan.md`: each row and "as merged" part goes to its feature, open items to a backlog in the README | Same line-by-line check |
| 4 | Point `AGENTS.md`, `README.md` and the skills to the new files, delete `plan.md` | No link to an old file |
| 5 | Remove the committed screenshots (527 files, 51 MB, plus those of PR #74), **if the owner agrees**. Test scripts save outside the repo. Change the screenshot rules in `AGENTS.md` and the `pr-review` skill. Keep images the app and docs use | No screenshot in git, all links work |

## Part 3: `docs/` without versions

After part 2, in its own PR with only documentation. The targets below come from the headings of the old files; read each file before moving it.

| Now | Goes to |
|---|---|
| `01-prd.md` | `wiki/product.md`; milestones only if still open, then to the backlog |
| `02-architecture.md` | `wiki/architecture/`, one page per topic; §1 becomes `wiki/decisions.md` |
| `03-api-spec.md` | `wiki/api.md` with the conventions, stream and MCP tools. The list of routes is dropped where `api/openapi.yaml` already has it |
| `04-skeleton.md` | `wiki/standards/server.md` and `client.md` |
| `05-design-system.md` | `wiki/standards/design-system.md`, without what `design/system/` already says |
| `07-spec.md` | Decisions to `wiki/decisions.md`, words to `wiki/vocabulary.md` |
| `06-alignment-audit.md`, `08-plan.md` | Open items to the backlog, then deleted |
| `rust-spike/laravel-rust-notes.md` | `wiki/standards/server.md` |
| `legos-app.excalidraw` | Next to the wiki page that uses it, or deleted if none does |
| `spec-agents-for-any-work.md` | `architecture/agents-for-any-work.md`, because it is a brainstorm |

| Step | Work | Done when |
|---|---|---|
| 1 | Create `architecture/` with an index. `wiki/` exists since 2026-12-24, with the standards | Both open from `README.md` |
| 2 | Move the files as in the table. Compare each statement with the code; what is no longer true is corrected or left out | Every old section is listed in the PR as moved, merged or dropped, with the reason |
| 3 | A small check in CI: each wiki page has a header with `type`, and no link in `docs/` or `.agents/` is broken | A broken test link turns CI red |
| 4 | Change every link to the old folders: `AGENTS.md`, `README.md`, `design/`, `prototype/`, `spikes/`, `api/openapi.yaml` (then regenerate `schema.ts`), the `verify-legos` skill, `e2e/` and the work records | A search for `docs/v0.2.0` and `docs/v0.3.0` finds only the history in this file |
| 5 | Remove "Until the move" from [work-records.md](../refs/work-records.md), and delete both version folders | The folders are gone |

`AGENTS.md` protects the decisions in `02-architecture.md` §1. They move without a change in meaning, and the rule then names `wiki/decisions.md`.
