# AGENTS.md — how to work in this repo

Legos Studio: a workspace studio where agents (Claude, Codex, Antigravity, pi over ACP) work on goals in spaces. A daemon runs on the user's machine or VPS; a desktop/web client talks to it.

## Read first

New here? `.agents/refs/` explains in short how to run the app (`quick-start.md`), where things are (`directory-structure.md`), how we test (`tdd.md`), how work gets to `main` (`development-workflow.md`) and what to write down where (`work-records.md`).

1. `.agents/adr-docs/README.md`: the list of features. Read `spec-<feature>.md` (decisions, behaviour, acceptance) and `plan-<feature>.md` (steps, results) of yours. Search tools skip folders that start with a dot, so open them by path.
2. `docs/wiki/decisions.md` (decisions for the whole app), `docs/wiki/standards/app-rules.md` (what every change must keep), `docs/wiki/product.md` (words), `api/openapi.yaml` and `docs/wiki/api.md` (contract and stream).
3. The rules of the part you change. They are not repeated here, so read them **before the first edit**:

| You change | Read |
|---|---|
| `server/` | `docs/wiki/standards/rust-style.md`, and `rust-testing.md` beside it for tests |
| `web/`, `src-tauri/` | `docs/wiki/standards/ui-style.md` |
| How something looks, or `docs/design-system/` | Also `docs/design-system/README.md`, and `docs/wiki/standards/ui-style.md`, "Design changes" |
| A check, CI or the app build | `docs/wiki/standards/checks.md` |

## State of the code

| Path | Status |
|---|---|
| `server/` | The Rust daemon (Laravel Rust), a Cargo workspace of layered crates: `domain` and `application` hold the rules and use cases, `infrastructure` and `api` what reaches the database and HTTP, `studio` wires them and starts it. All new daemon work goes here |
| `web/`, `src-tauri/` | The client: React + TypeScript (Vite, Tailwind v4) in a Tauri 2 shell. The only source for screens |
| `api/openapi.yaml` | The REST contract. Change it in the same PR as the code that implements it |
| `docs/design-system/` | The design system: rules, tokens and components the app is built from. The artifact *Legos Studio Design System* shows the same files. Changed only together with the artifact (`docs/wiki/standards/ui-style.md`) |
| `.agents/skills/verify-legos/` | Project verification skill (`SKILL.md`, isolated harness `scripts/verify-env.mjs`, and `features/` map). Kept in sync with user-facing features |

## How to work

- **Every change follows `.agents/refs/development-workflow.md`,** run with the `zone-dev` skill: prove (read, decide, red tests), build, review, learn.
- **One phase of a plan = one branch = one PR.** Branch `<agent>/<slug>`, e.g. `codex/auto-memory-capture`.
- **Own git worktree per feature.** Never work in another agent's checkout.
- Before opening or updating a PR: `git fetch origin && git rebase origin/main`, resolve every conflict yourself, rerun the checks. Conflicts are solved here, before merge, never left for later.
- The PR body has: the feature and phase, what you built, the plan's checks with their real output (pass or fail), and screenshots for UI.
- **Use only the skills in `.agents/skills/`.** Never invoke a skill from outside this repo (plugins, personal or built-in skills) unless the user asks for it. Subagents follow the same rule.
- **Verification skill is mandatory on feature PRs:** create or update the matching feature entry in `.agents/skills/verify-legos/features/` (or create a new verification skill under `.agents/skills/` if introducing a new surface), run it end to end (`launch` → `doctor` → drive → `cleanup` with surviving evidence), and include the real output in the PR body.
- Update every document the change affects in the same PR, before the merge: your spec, plan, `.agents/refs/`, `docs/wiki/`, and `.agents/adr-docs/backlog.md` for what stays open. If the spec is wrong, missing or contradicts itself, ask the owner and don't decide it yourself.
- Never push to `main`, never force-push someone else's branch. Merge a PR only when every condition of `.agents/refs/development-workflow.md`, "Who merges?", is met; otherwise the owner merges. Releases and tags are always the owner's.
- Commits are plain and authored by the owner's git identity: no `Co-Authored-By` or other AI attribution lines in commits or PRs.
- Checks before a PR: `scripts/check.sh`; `scripts/check.sh journeys` when the server or the app changed; `scripts/check.sh app` when `src-tauri/`, the packages of `web/` or the app build changed.
- Tests that call real engines spend real tokens: run them only when the plan or the owner asks. Use the fakeengine otherwise.

## Code layout and no redundancy

The code is organized by module as in `.agents/refs/directory-structure.md`, **not by feature**. A feature adds to the existing modules; it never gets its own folder, its own copy of a module, or its own split of the API file.

- Search before you write. If a helper, type, hook, component, query or error already exists, use or extend it. Two functions doing the same job is a bug.
- One source per concept: one API client (types generated from `api/openapi.yaml`), one stream client, one store per entity, one git/`gh` wrapper, one token stylesheet, one icon set.
- Delete the code you replace in the same PR. No dead code, no commented-out code, no "v2" copies.
- Files stay flat until about 500 lines; split by responsibility, not by feature.
- Match the surrounding style. No new dependency for something a few lines or an existing dependency can do.

## Kinds of problems

`pr-review` gives every finding above NIT one kind, and the PR body names the kinds that were real: `Kinds: restart, stale-doc`, or `Kinds: none`. `node scripts/repeats.mjs` counts them. A kind in a second PR gets a check before the next feature (`.agents/refs/development-workflow.md`, "Learn"). Only the owner adds a kind.

| Kind | What went wrong | Held by, since |
|---|---|---|
| `rule-gap` | A state, history or way in that the spec or the rule did not name | Standard: `.agents/refs/work-records.md`, "Writing them", 2026-12-29 |
| `caller` | A change or repair that reached only some of its callers or copies | `scripts/check-docs.mjs` for sections that moved. Standard for the rest: `docs/wiki/standards/app-rules.md`, "Data and events", 2026-12-29 |
| `restart` | State wrong after a restart, reload or reconnect | - |
| `race` | Two things at once: order, double run, late answer | Standard: `.agents/refs/tdd.md`, "Two things at once", 2026-12-31 |
| `lost-data` | Something the user made is dropped, cut or overwritten | - |
| `security` | Login, tokens, paths, input, or what an agent may do | - |
| `weak-test` | No test, or one that passes with the bug in it | Standard: `.agents/refs/tdd.md`, "Bugs that the reviewer plants", 2026-12-30 |
| `stale-doc` | Spec, plan, refs, wiki or verify entry that no longer fits the code | `scripts/check-docs.mjs`: moved sections, doubled verify numbers, plans "in review". Standard for the rest: `.agents/refs/work-records.md`, "When behaviour changes", 2026-12-31 |
| `pr-proof` | Output, screenshots or a list missing from the PR body | Standard: `docs/wiki/standards/review-and-merge.md`, "Results in the pull request", 2026-12-30 |
| `logic` | A wrong result for another reason | Standard: `.agents/refs/tdd.md`, "Habits", 2026-12-29 |

When a kind gets its check, write both the check and the day here, such as `scripts/<check>.mjs`, YYYY-MM-DD. The script then counts only pull requests opened after that day; without it, the old ones would keep the script red forever. Where no check is possible, or the owner decides that it costs more than it saves, write the standard and the day the owner agreed.

## Never

- Commit secrets, `.env` files or tokens.
- Merge code inside Legos' own logic (code goals end in a PR; Legos never merges).
- Change a decision in `docs/wiki/decisions.md` or a `spec-<feature>.md` in `.agents/adr-docs/` without the owner.
