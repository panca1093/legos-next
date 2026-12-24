# External session history

The History panel also lists sessions that Claude and Codex wrote to their own transcript folders (`~/.claude/projects/*/*.jsonl`, `~/.codex/sessions/**/*.jsonl`) without Legos. The daemon indexes metadata only (title, snippet, working folder, message count) in the `external_sessions` SQLite table, keyed by file path with mtime and size, rescanned in the background. Rows carry an **Imported** badge and a **Copy resume command** action.

## Sub-features

- `HX-1` `GET /api/v1/history/external` returns only metadata (no message bodies, no tool output), skips subagent and sidechain transcripts, tolerates malformed lines, leaves out sessions whose engine session id Legos started, and filters by `space_id` / `worktree_id` using the transcript's `cwd` inside a source or worktree path.
- `HX-2` Session history, scope **All**, lists imported rows with agent icon and an `Imported` badge next to Legos' own closed sessions, grouped per space with a count (`Payments 1`; a session outside every space is under `No space 1`).
- `HX-3` Scope **Space** keeps only imported sessions whose cwd is inside that space's repos or worktrees.
- `HX-4` **Copy resume command** copies `cd '<cwd>' && claude --resume '<id>'` or `... codex resume '<id>'`.
- `HX-5` A paired device without terminal access gets `403` from `GET /history/external`; sessions run in a `.legos` folder or the daemon data dir are never listed.
- `HX-6` With more than 200 imported sessions the panel shows 200, then **Load more imported sessions** follows `next_cursor`; the panel polls while `indexing` is true.
- `HX-7` On a device without terminal access the panel says the Claude and Codex sessions are hidden and **Open General** opens Settings. Any other failure shows its reason and **Retry**.
- Out of scope: opening an imported session as a Legos chat.

## How to get to it (user POV)

- Inspector tab **Session history** → scope **Worktree / Space / All**; imported rows sit among closed sessions, newest first.

## Driving it with verify-env.mjs and e2e/external-history-ui.mjs

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `doctor` returned `"ok": true`.

- **All of HX-1..HX-7**: `node e2e/external-history-ui.mjs "$RUN_ID"` → plants one Claude and one Codex transcript under `state_dir/home`, attaches a temp git repo to `Payments`, waits for the index, then prints 7 `PASS` lines (HX-1..HX-7) and writes `external-history-{all,space}-{light,dark}.png` and `external-history-no-access-light.png` to the evidence dir.

## Gotchas

- The daemon scans at start and every 2 minutes; the script polls `/history/external` for up to 4 minutes (each call also kicks a rescan when the last one is older than 10 s) until the planted files appear. Plant fixtures only under the isolated `HOME`, never the real `~/.claude`.
- Clipboard read needs Chrome clipboard permission, which the script grants for the web origin.
- Resuming inside Legos is unverified: ACP `session/load` is only used for sessions Legos created.
