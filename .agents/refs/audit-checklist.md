# Shared audit checklist (Build and Review)

One rubric used by both the builder (`zone-dev` step 2) and every reviewer (`pr-review`), in the same order. Every applicable item must receive an explicit answer (`OK <path:line>`, `N/A <reason>`, or `FINDING <F#>`); silent skips are not allowed.

## Mechanical gate (run, never eyeball)

Run and record the exact exit status and last line on the head commit (in `pr-review`, a green GitHub `ci` check on the head SHA satisfies the `scripts/check.sh` portion):

- Docs-only diff (`git diff --name-only --no-renames origin/main... | node scripts/ci-scope.mjs` reports `server=false`, `web=false`, `app=false`): `scripts/check.sh docs`
- Otherwise: `scripts/check.sh` (server, web, docs)
- `scripts/check.sh journeys` when `server/` or `web/` changed
- `scripts/check.sh app` when `scripts/ci-scope.mjs` reports `app=true`
- `scripts/check.sh server` on macOS when a changed file in `server/` uses `target_os = "macos"`

Do not duplicate by hand what a green mechanical check already proves.

## Pass A — Contract Matrix

Check every atomic case `C1..Cn` in the spec or plan (`State / Input | History | Entry | Expected | Proof`):

- `HELD` — code enforces it and a named test fails without it (or documented verification passes for docs-only PRs per `zone-dev` step 1)
- `DEFERRED` — openly deferred in the plan; does not create a blocking `TEST` finding, and the owner confirms the merge (`development-workflow.md`, "Who merges?")
- `BROKEN` — the case's input or state is reachable and gives a wrong result (`BLOCKER`)
- `UNPROVEN` — code exists, not openly deferred, and no test pins it (`TEST`)
- `CONTRACT_GAP` — a case that the matrix does not have, see below

If a valid state, history (`new`, `repeat`, `restart`, `reconnect`, `race`) or entry point (`screen`, `API`, `agent`, `CLI`) is missing from the matrix, report it as `CONTRACT_GAP` at its true level; whether it blocks is in "Deterministic severity rules". Reviewers record the missing row in Pass A output and the Review Ledger (read-only); builders add the row to the spec/plan before repairing so later rounds lock the same list. For one that stays `BACKLOG`, the row waits in its backlog line.

## Pass B — Caller and boundary closure

List every changed function signature, route, event, schema, DB column, CLI flag or config/doc format. For each item:

1. Grep across `server/`, `web/`, `src-tauri/`, `api/openapi.yaml`, `scripts/`, `.agents/`, `docs/`, `AGENTS.md`, `CLAUDE.md`, and `README.md`.
2. Record `Target | Callers found | Callers inspected | Result`.
3. Confirm old/replaced code paths and callers were updated or deleted, not left half-migrated.

## Pass C — Domain trigger checklists (forced-answer)

Trigger every section (`D1..D5`) whose files appear in the diff. Emit one line per bullet (`OK <path:line>`, `N/A <reason>`, or `FINDING <F#>`):

### D1. Database and state store (`sqlite`, `migrations`, `store`, `db`)
- Write transactions start with `BEGIN IMMEDIATE`, stay short, and run no git, engine or network work inside a lock.
- State change and its emitted event are saved in one transaction.
- State survives daemon restart, reload and replay without duplication or loss.

### D2. Async, streams, processes and concurrency (`application/`, `engines/`, `stream`, `process`, `turn.rs`, `goal/`, `exec.rs`, `pty.rs`, `terminals.rs`, `hub.rs`, `scripts/`)
- Empty input, single/last item, duplicate/retry and idempotency handled explicitly.
- Mid-turn cancel, `Ctrl-C`/signal, timeout/hang and reconnect leave no stuck state or orphaned child process.
- No check-then-write race, swallowed error or unbounded growth.

### D3. Security, git, shell and paths (`http/`, `lib.rs`, `node.rs`, `hub.rs`, `security`, `terminals.rs`, `stream.rs`, `network.rs`, `worktrees`, `git`, `gh`, `engines/`, `access.rs`, `permission.rs`, `mcp_proxy.rs`, `exec.rs`, `pty.rs`, `process.rs`, engine env, `scripts/`)
- Every new private route sits behind auth; no token or stream ticket in logs or URLs.
- Paths stay inside space, worktree or agent folder; no argument or shell injection into `git`, `gh` or terminal.
- `GH_TOKEN`, `GITHUB_TOKEN` and `gh` credentials dropped from engine/check/local-git env; engines stay within the chat's access level.
- Git edge cases handled: detached HEAD, missing/non-standard default remote branch, deleted folder, dirty tree.

### D4. Scripts and static checks (`scripts/`)
- Defines one clear valid form (or explicitly lists what it cannot judge) rather than a partial denylist that silently misses valid/invalid variants.
- Reports unparseable or out-of-scope inputs instead of silently treating them as green.
- Tests assert the exact reported error/item, not only non-zero exit; signal/timeout cleanup verified.

### D5. Web UI (`web/`)
- `node scripts/ui-inventory.mjs` shows no unapproved hand-built components.
- Loading, empty, error, narrow/phone width and light/dark screenshots checked; new look approved before build.
- Contrast >= 4.5:1 when tokens/pairs changed; interactive elements are keyboard-reachable buttons or links.

## Deterministic severity rules

Assign the first level that matches:

| Level | Rule | Blocks merge? |
|---|---|---|
| `BLOCKER` | Wrong result on reachable input/state, crash/hang/leak, security/auth/path/token/access-level hole, data loss/corruption, broken numbered rule (`R#`/`C#`), broken repo rule (`AGENTS.md`, `app-rules.md`), or a check script that silently passes broken input | If it reaches, see below |
| `FIX` | Real bug or edge-case risk with narrow impact (rare input, workaround exists, no data/security loss), or an incomplete repair of a prior finding | If it reaches, see below |
| `TEST` | Changed behaviour or non-deferred contract row (`C#`) not pinned by a test that fails without it (excluding docs-only PRs where verification is documented); or missing required doc, `verify-legos` entry or PR proof | If it reaches, see below |
| `NIT` | Lean, naming, minor duplication or uncitable style preference | No |

The level says how bad a finding is. Whether it blocks is a second question. A finding of level `BLOCKER`, `FIX` or `TEST` blocks only when at least one is true, and the finding says which:

1. It breaks a case (`C#`) of the Contract Matrix as it was agreed before the build, or a repo rule (`AGENTS.md`, `app-rules.md`).
2. It can happen in this repo today, and the finding shows how: who does what, with which file, setting or command that exists now.
3. It is a security hole or loses data.

Everything else keeps its true level, gets the status `BACKLOG`, goes to `.agents/adr-docs/backlog.md` with one line, and does not block. A case that a review adds counts from the next change on, not for this one. The same holds in every round.

**For point 1:**

- An agreed case without its proof counts as broken.
- No Contract Matrix: the numbered rules (`R#`) of the spec and plan count, as they are written there. No numbered rules either: the acceptance points. A case that the reviewer works out from them counts only when the rule or point names it.

**A missing or weak test outside the agreed cases** is judged by the bug it lets through, as if that bug were in the code. It blocks when the bug itself would meet point 1, 2 or 3. So a planted bug that opens an access check blocks, and one that nobody can meet in this repo today is `BACKLOG`.

The reviewer sets `BACKLOG`; the builder writes the backlog line.
