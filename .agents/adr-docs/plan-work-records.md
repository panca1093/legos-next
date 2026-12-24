# Plan: Work records

Status: parts 1 and 2 done, part 3 open · Started 2026-12-23 · PRs: [#78](https://github.com/panca1093/legos-next/pull/78) (part 1), [#80](https://github.com/panca1093/legos-next/pull/80) (part 2), [#81](https://github.com/panca1093/legos-next/pull/81) (part 3, step 1)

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

## Part 2: no version folders

Owner, 2026-12-24: from `docs/v0.2.0/`, keep only what is important, was a first decision and has not been replaced. Everything was compared with the code before it moved.

**From `docs/v0.3.0/`:** the text of every row moved word for word to the plan of its feature, open points to the [backlog](backlog.md). Statuses such as "in review" were replaced by the release a feature is in. Dropped: the mirror of the Studio V2 design (the design system has been published again since) and the full-width approval card (the card was redrawn with the agent handoff).

**From `docs/v0.2.0/`:**

| Old file | Kept | Dropped, because |
|---|---|---|
| `01-prd.md` | Problem, idea, users and words in [product.md](../../docs/wiki/product.md); limits in [decisions.md](../../docs/wiki/decisions.md) | Requirements with numbers: the specs have them. Flows, targets and milestones: done, or never measured |
| `02-architecture.md` | Decisions in [decisions.md](../../docs/wiki/decisions.md); security and data rules in [app-rules.md](../../docs/wiki/standards/app-rules.md); candidate rules in [spec-goals.md](spec-goals.md) | State diagrams and tables of the database: the code has moved on, and the planned refactor changes them again. Telemetry with spans and frames: never built |
| `03-api-spec.md` | Conventions, stream, tools and turn endings in [api.md](../../docs/wiki/api.md) | Routes: `openapi.yaml` has them. Events: the list no longer matched the code |
| `04-skeleton.md` | Rules in [app-rules.md](../../docs/wiki/standards/app-rules.md) | Code examples from before the build, build order, first experiments |
| `05-design-system.md` | What the design system does not say, in [design.md](../../docs/wiki/standards/design.md) | Values, sizes and components: `design/system/` is newer |
| `06-alignment-audit.md` | One open question, in the backlog | A record of changes that are done |
| `07-spec.md` | D8, D9, the list about Paperclip and the words | D17, the old navigation |
| `08-plan.md` | Open points came along earlier through the v0.3.0 plan | Finished rows |
| `laravel-rust-notes.md` | Five rules in [app-rules.md](../../docs/wiki/standards/app-rules.md) | Notes about parts of the framework we do not use. The proof is in `daemon/SPIKE.md` |
| `legos-app.png` and `.excalidraw` | Nothing | They show the Go server, local merging and a Metrics page. All are gone |

The old files stay in git: `git show 474004d:docs/v0.2.0/<file>`. The screenshots of the v0.2.0 audit moved to `prototype/screenshots/v0.2.0-ui-audit/`, and left the repo with all other screenshots; `git show 0b61984:<path>` still shows them.

## Part 3: what is left

| Step | Work | Done when |
|---|---|---|
| 1 | A small check in CI: each wiki page has a header with `type`, and no link in `docs/` or `.agents/` is broken. It must also run for a PR with only documents | Done 2026-12-24: `scripts/check-docs.mjs`, job `docs` in CI. A broken test link turns it red |
| 2 | Move `spec-agents-for-any-work.md` to `docs/architecture/`, because it is a brainstorm | Done 2026-12-24: [agents for any work](../../docs/architecture/agents-for-any-work.md) |
| 3 | Remove the committed screenshots (633 files, 61 MB, and the 52 of the old audit), **if the owner agrees**. Test scripts save outside the repo. Change the screenshot rules in `AGENTS.md` and the `pr-review` skill. Keep images the app and docs use | Done 2026-12-24: 685 files removed. Images the app, the design system and the documents use are still here |
