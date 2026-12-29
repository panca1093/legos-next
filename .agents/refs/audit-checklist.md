# Shared audit checklist (Build and Review)

One rubric used by both the builder (`zone-dev` step 2) and every reviewer (`pr-review`), in the same order. Every applicable item must receive an explicit answer (`OK <path:line>` or `FINDING <F#>`); silent skips are not allowed.

## Mechanical gate (run, never eyeball)

Run and record the exact exit status and last line on the head commit:

- `scripts/check.sh` (server, web, docs)
- `scripts/check.sh journeys` when `server/` or `web/` changed
- `scripts/check.sh app` when `git diff --name-only --no-renames origin/main... | node scripts/ci-scope.mjs` reports `app=true`
- `scripts/check.sh server` on macOS when a changed file in `server/` uses `target_os = "macos"`

Do not duplicate by hand what a green mechanical check already proves.

## Pass A — Contract Matrix

Check every atomic case `C1..Cn` in the spec or plan (`State / Input | History | Entry | Expected | Proof`):

- `HELD` — code enforces it and a named test fails without it
- `BROKEN` — reachable input/state produces a wrong result (`BLOCKER`)
- `UNPROVEN` — code exists, but no test pins it (`TEST`)

If a valid state, history (`new`, `repeat`, `restart`, `reconnect`) or entry point (`screen`, `API`, `agent`, `CLI`) is missing from the matrix, report it as `CONTRACT_GAP` at its true severity and add the row so later rounds lock the same list.

## Pass B — Caller and boundary closure

List every changed function signature, route, event, schema, DB column, CLI flag or config/doc format. For each item:

1. Grep across `server/`, `web/`, `api/openapi.yaml`, `scripts/`, `.agents/` and `docs/`.
2. Record `Target | Callers found | Callers inspected | Result`.
3. Confirm old/replaced code paths and callers were updated or deleted, not left half-migrated.

## Pass C — Domain trigger checklists (forced-answer)

Trigger every section whose files appear in the diff. Emit one line per bullet (`OK <path:line>`, `N/A <reason>`, or `FINDING <F#>`):

### C1. Database and state store (`sqlite`, `migrations`, `store`, `db`)
- Write transactions start with `BEGIN IMMEDIATE`, stay short, and run no git, engine or network work inside a lock.
- State change and its emitted event are saved in one transaction.
- State survives daemon restart, reload and replay without duplication or loss.

### C2. Async, streams, processes and concurrency (`application/`, `engines/`, `stream`, `process`, `copy.mjs`)
- Empty input, single/last item, duplicate/retry and idempotency handled explicitly.
- Mid-turn cancel, `Ctrl-C`/signal, timeout/hang and reconnect leave no stuck state or orphaned child process.
- No check-then-write race, swallowed error or unbounded growth.

### C3. Security, git, shell and paths (`http/`, `lib.rs`, `node.rs`, `hub.rs`, `security`, `terminals`, `worktrees`, `git`, `gh`, `engines/`, `process.rs`, `scripts/`)
- Every new private route sits behind auth; no token or stream ticket in logs or URLs.
- Paths stay inside space, worktree or agent folder; no argument or shell injection into `git`, `gh` or terminal.
- `GH_TOKEN`, `GITHUB_TOKEN` and `gh` credentials dropped from engine/check/local-git env.
- Git edge cases handled: detached HEAD, missing/non-standard default remote branch, deleted folder, dirty tree.

### C4. Scripts and static checks (`scripts/`)
- Defines one clear valid form (or explicitly lists what it cannot judge) rather than a partial denylist that silently misses valid/invalid variants.
- Reports unparseable or out-of-scope inputs instead of silently treating them as green.
- Tests assert the exact reported error/item, not only non-zero exit; signal/timeout cleanup verified.

### C5. Web UI (`web/`)
- `node scripts/ui-inventory.mjs` shows no unapproved hand-built components.
- Loading, empty, error, narrow/phone width and light/dark screenshots checked; new look approved before build.
- Contrast >= 4.5:1 when tokens/pairs changed; interactive elements are keyboard-reachable buttons or links.

## Deterministic severity rules

Assign the first level that matches:

| Level | Rule | Blocks merge? |
|---|---|---|
| `BLOCKER` | Wrong result on reachable input/state, crash/hang/leak, security/auth/path/token hole, data loss/corruption, broken numbered rule (`R#`/`C#`), broken repo rule (`AGENTS.md`, `app-rules.md`), or a check script that silently passes broken input | Yes |
| `FIX` | Real bug or edge-case risk with narrow impact (rare input, workaround exists, no data/security loss), or an incomplete repair of a prior finding | Yes |
| `TEST` | Changed behaviour or contract row (`C#`) not pinned by a test that fails without it; or missing required doc, `verify-legos` entry or PR proof | Yes |
| `NIT` | Lean, naming, minor duplication or uncitable style preference | No |
