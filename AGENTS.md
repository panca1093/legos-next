# AGENTS.md — how to work in this repo

Legos Studio: a workspace studio where agents (Claude, Codex, Antigravity, pi over ACP) work on goals in spaces. A daemon runs on the user's machine or VPS; a desktop/web client talks to it.

## Read first

New here? `.agents/refs/` explains in short how to run the app (`quick-start.md`), where things are (`directory-structure.md`), how we test (`tdd.md`), how work gets to `main` (`development-workflow.md`) and what to write down where (`work-records.md`).

1. `.agents/adr-docs/README.md`: the list of features. Read `spec-<feature>.md` (decisions, behaviour, acceptance) and `plan-<feature>.md` (steps, results) of yours. Search tools skip folders that start with a dot, so open them by path.
2. `docs/wiki/decisions.md` (decisions for the whole app), `docs/wiki/standards/app-rules.md` (what every change must keep), `docs/wiki/product.md` (words), `api/openapi.yaml` and `docs/wiki/api.md` (contract and stream).
3. For UI work: `docs/design-system/README.md` (visual rules) and the app itself with sample data (see UI rules).

## State of the code

| Path | Status |
|---|---|
| `server/` | The Rust daemon (Laravel Rust), a Cargo workspace of layered crates: `domain` and `application` hold the rules and use cases, `infrastructure` and `api` what reaches the database and HTTP, `studio` wires them and starts it. All new daemon work goes here |
| `web/`, `src-tauri/` | The client: React + TypeScript (Vite, Tailwind v4) in a Tauri 2 shell. The only source for screens |
| `api/openapi.yaml` | The REST contract. Change it in the same PR as the code that implements it |
| `docs/design-system/` | The design system: rules, tokens and components the app is built from. The artifact *Legos Studio Design System* shows the same files. Changed only together with the artifact (see Design changes) |
| `.agents/skills/verify-legos/` | Project verification skill (`SKILL.md`, isolated harness `scripts/verify-env.mjs`, and `features/` map). Kept in sync with user-facing features |

## How to work

- **Every change follows `.agents/refs/development-workflow.md`,** run with the `zone-dev` skill: understand, prove with red tests, build, review, learn.
- **One phase of a plan = one branch = one PR.** Branch `<agent>/<slug>`, e.g. `codex/auto-memory-capture`.
- **Own git worktree per feature.** Never work in another agent's checkout.
- Before opening or updating a PR: `git fetch origin && git rebase origin/main`, resolve every conflict yourself, rerun the checks. Conflicts are solved here, before merge, never left for later.
- The PR body has: the feature and phase, what you built, the plan's checks with their real output (pass or fail), and screenshots for UI.
- **Use only the skills in `.agents/skills/`.** Never invoke a skill from outside this repo (plugins, personal or built-in skills) unless the user asks for it. Subagents follow the same rule.
- **Verification skill is mandatory on feature PRs:** create or update the matching feature entry in `.agents/skills/verify-legos/features/` (or create a new verification skill under `.agents/skills/` if introducing a new surface), run it end to end (`launch` → `doctor` → drive → `cleanup` with surviving evidence), and include the real output in the PR body.
- Update every document the change affects in the same PR, before the merge: your spec, plan, `.agents/refs/`, `docs/wiki/`, and `.agents/adr-docs/backlog.md` for what stays open. If the spec is wrong, missing or contradicts itself, ask the owner and don't decide it yourself.
- Never push to `main`, never force-push someone else's branch. Merge a PR only when every condition under "Who merges?" in `.agents/refs/development-workflow.md` is met; otherwise the owner merges. Releases and tags are always the owner's.
- Commits are plain and authored by the owner's git identity: no `Co-Authored-By` or other AI attribution lines in commits or PRs.
- Tests that call real engines spend real tokens: run them only when the plan or the owner asks. Use the fakeengine otherwise.

## Code layout and no redundancy

The code is organized by module as in `.agents/refs/directory-structure.md`, **not by feature**. A feature adds to the existing modules; it never gets its own folder, its own copy of a module, or its own split of the API file.

- Search before you write. If a helper, type, hook, component, query or error already exists, use or extend it. Two functions doing the same job is a bug.
- One source per concept: one API client (types generated from `api/openapi.yaml`), one stream client, one store per entity, one git/`gh` wrapper, one token stylesheet, one icon set.
- Delete the code you replace in the same PR. No dead code, no commented-out code, no "v2" copies.
- Files stay flat until about 500 lines; split by responsibility, not by feature.
- Match the surrounding style. No new dependency for something a few lines or an existing dependency can do.

## Rust rules (`server/`)

How we write and test Rust: `docs/wiki/standards/rust.md` and `rust-testing.md`. In addition, from `server/SPIKE.md`:

- Background work uses `laravel::task::spawn` (or `Context::scope` for third-party spawners). Raw `tokio::spawn` panics on the first DB call and is banned by clippy `disallowed_methods`.
- ACP engines use raw `tokio::process` (Laravel's process wrapper has no interactive stdin). Engine environments drop `GH_TOKEN`, `GITHUB_TOKEN` and gh config.
- Start every program through `infrastructure::process`. A new route goes into `private` in `crates/studio/src/lib.rs`, which checks the login.
- Between the crates, an area may use only areas before it (`scripts/check-layers.mjs`).
- WebSockets via axum's `ws` feature. `sqlite-vec` pinned to `=0.1.9`.
- Stream tickets and tokens are never logged at any level; access logs redact the query on stream URLs.
- Checks before a PR: `scripts/check.sh`, and `scripts/check.sh journeys` when the server or the app changed.

## UI rules (`web/`)

- **`web/` is the only source for screens.** Don't redesign what you were not asked to change. See every screen filled, on a throw-away server with sample data: `node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id look --sample`, then open `web_url` and pair with `daemon_url` and `pairing_code`; `cleanup --run-id look` afterwards.
- **Visual style follows the design system**: colours, type, spacing, radii, shadows and motion come only from the tokens (`tokens.css`, generated from `tokens.json`). No hex colours or pixel values written directly in components.
- Every UI PR includes screenshots of the changed screens before and after, in light and dark.
- Accessibility: text contrast 4.5:1 in both themes, keyboard reachable, visible focus.
- Checks before a PR: `scripts/check.sh`, `scripts/check.sh journeys`, and `scripts/check.sh app` when `src-tauri/`, the packages of `web/` or the app build changed.
- UI audit before a UI PR (from the repo root): `node scripts/ui-inventory.mjs` (components rebuilt by hand instead of using the design system). Fix what you caused and paste the output in the PR.

### Design-system enforcement

`npm run lint` runs `scripts/check-ds.mjs`, which fails on anything below. Fix the code, never the checker; a real gap goes to the design system first (Design changes).

- **Components:** every design-system component is imported from `virtual:legos-design-system` in `web/` (Button, IconButton, Field, Segmented, GoalCard, Status, AgentMark, Meter, ...). A filled `<button>` is `Button`; a text `<input>` is `Field`. A raw element with no matching component carries `data-ds-raw="<reason>"`.
- **Use only these:**

| | Allowed | Replace |
|---|---|---|
| Type | `text-display` `title` `heading` `body` `body-sm` `label` `overline` `mono` `mono-sm`; CSS `var(--type-<style>-size)` | `text-xs` `text-[11px]` `[11.5px]` → `label` · `text-[12px]` `[12.5px]` → `body-sm` · `text-sm` `[13px]` `[13.5px]` `[14px]` → `body` · `text-[10px]` `[10.5px]` → `overline` when uppercase, else `label` · `text-base` `lg` → `title` · `xl` and up → `display` · monospace: `mono` (12px), `mono-sm` (11px) |
| Spacing | `0 1 2 3 4 5 6 8 px auto` (4-32px); whole steps above `8` (`10`, `12`, `16`, ...) are layout offsets; CSS `var(--space-<n>)`, `0`, `1px` | half steps round up: `0.5`→`1`, `1.5`→`2`, `2.5`→`3`, `3.5`→`4`; `7` → `8` |
| Radius | `rounded-ds-xs` `sm` `md` `lg` `pill`, `rounded-full`; CSS `var(--ds-radius-<size>)` | `rounded` `rounded-sm` → `ds-xs` · `rounded-md` → `ds-sm` · `rounded-lg` `xl` → `ds-md` · `rounded-2xl` and up → `ds-lg` |
| Colour | `[var(--token)]` with a token or alias defined in `tokens.css` / `index.css` | `teal-500` `700` → `--accent` · `teal-600` `400` → `--accent-bright` · `teal-950` → `--deep` · `slate-900` `800` → `--primary` · `slate-950` → `--on-accent` · `white` → the `--on-*` of its background |
| Shadow | `shadow-[var(--shadow-frame)]`, `shadow-[var(--shadow-pop)]`, `shadow-none` | `shadow-2xs` `xs` `sm` → frame · `shadow-md` and up → pop |
| Weight | `font-normal` `medium` `semibold` | `font-bold` → `semibold` |

No hex, `rgb()` or pixel literal for type, spacing, radius, colour or shadow, in a class or in `index.css`; sizes (`w-`, `h-`, `max-w-`, `grid-cols-`, offsets) may stay literal. A hover on a filled background is `hover:opacity-90`, never the same colour.

## Design changes (`web/`, `docs/design-system/`)

The design system is the one standard; every new look goes into it, not only into a screen.

1. **Build it in `web/` on a branch**, with sample data and with tokens only, and show it to the owner before you build the rest. Reuse what exists (`Composer`, `AgentFigure`, the decision card, `BTN`, menus). A pattern used in two places becomes one component.
2. **Put it in the design system in the same change**, in `docs/design-system/`: the component's `README.md` (first sentence is the summary, then props and rules), `preview.html`, its code in `components/bundle.js`, `bundle.css` and `index.d.ts`. After a change of `tokens.json` run `npm --prefix web run tokens`. A component that `web/` no longer uses is deleted, not kept.
3. **Send the same files to the artifact**, under `project/`. Three things exist only there: images as uploads, `tokens.css`, and the index `design-system.json`, which goes last with `lastChange`. Agent characters are made by `docs/design-system/agent-lineup` (see its README), never edited by hand.
4. **Retake the screenshots** of every changed screen in light and dark and put them in the PR. No screenshot goes into git; test scripts save to `/tmp/legos-shots`.
5. **Keep third-party images out of the repo.** Reference photos of other brands' products stay local; the repo is public.

## Kinds of problems

`pr-review` gives every finding above NIT one kind, and the PR body names the kinds that were real: `Kinds: restart, stale-doc`, or `Kinds: none`. `node scripts/repeats.mjs` counts them. A kind in a second PR gets a check before the next feature (`.agents/refs/development-workflow.md`, "Learn"). Only the owner adds a kind.

| Kind | What went wrong | Held by, since |
|---|---|---|
| `rule-gap` | A state, history or way in that the spec or the rule did not name | - |
| `caller` | A change or repair that reached only some of its callers or copies | - |
| `restart` | State wrong after a restart, reload or reconnect | - |
| `race` | Two things at once: order, double run, late answer | - |
| `lost-data` | Something the user made is dropped, cut or overwritten | - |
| `security` | Login, tokens, paths, input, or what an agent may do | - |
| `weak-test` | No test, or one that passes with the bug in it | - |
| `stale-doc` | Spec, plan, refs, wiki or verify entry that no longer fits the code | - |
| `pr-proof` | Output, screenshots or a list missing from the PR body | - |
| `logic` | A wrong result for another reason | - |

"Held by" names the check and its date, such as `scripts/x.mjs`, 2027-01-31; where no check is possible, the standard and the date the owner agreed. Problems from before that day no longer count.

## Never

- Commit secrets, `.env` files or tokens.
- Merge code inside Legos' own logic (code goals end in a PR; Legos never merges).
- Change a decision in `docs/wiki/decisions.md` or a `spec-<feature>.md` in `.agents/adr-docs/` without the owner.
