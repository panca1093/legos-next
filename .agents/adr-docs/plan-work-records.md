# Plan: Work records

Status: first part done, second part after PR #74 · Started 2026-12-23 · PRs: none yet

## Decisions

- Work records live in `.agents/adr-docs/`, named `spec-<feature>.md` and `plan-<feature>.md`. No code numbers in names (owner, 2026-12-23).
- One pair per feature, not per PR.
- `docs/` keeps what describes the whole product: PRD, architecture, API, code layout, design system.

## Part 1: done with this change

| Before | Now |
|---|---|
| `docs/v0.3.0/adr.md`, `spec.md` | In the spec of each feature |
| `docs/v0.2.0/07-spec.md` | Feature sections moved out; decisions for the whole app, words and rules stay |
| `docs/v0.3.0/g4`, `g5`, `g7`, `g11`, `g12`, `g15` plans | Files named after their feature |
| `ui-audit.md`, `brainstorm-any-work-and-checks.md` | `plan-ui-audit.md`, `spec-agents-for-any-work.md` |

The text was moved word for word. A script compared every line; only old titles and status headers were left out, and git still has them.

## Part 2: after PR #74 and its follow-up

That PR changes `docs/v0.3.0/plan.md` and adds the `g13` files, so these wait.

| Step | Work | Done when |
|---|---|---|
| 1 | Bring this branch up to date. Expect a small conflict in `plan.md`, where only links changed | No conflict left |
| 2 | `g13-design.md` becomes `spec-studio-settings.md`; `g13-plan.md` and `g13-phase-a.md` become `plan-studio-settings.md`; its example page moves along | Links work |
| 3 | Split `plan.md`: each row and "as merged" part goes to its feature, open items to a backlog in the README | Same line-by-line check |
| 4 | Point `AGENTS.md`, `README.md` and the skills to the new files, delete `plan.md` | No link to an old file |
| 5 | Remove the committed screenshots (527 files, 51 MB, plus those of PR #74), **if the owner agrees**. Test scripts save outside the repo. Change the screenshot rules in `AGENTS.md` and the `pr-review` skill. Keep images the app and docs use | No screenshot in git, all links work |
