# Engine install

Choosing an engine that is not installed makes Studio install it invisibly: `POST /engines/{id}/prepare` resolves the engine (managed `~/.legos/engines/<key>`, then `PATH`), installs the pinned npm packages or the checksum-verified Antigravity tarball when missing, stops after ACP `initialize` (no login, no tokens), and reports only states through `engine.prepare` node events.

## Sub-features

- `INS-1` `POST /engines/{id}/prepare` returns `202 {"state":"preparing"}`; an unknown engine is `404`; a second call while the same engine prepares starts nothing new.
- `INS-2` The node events `engine.prepare` carry `{engine_id, state, cause}`: `preparing`, then `ready` or `failed` with a cause code. Never output lines.
- `INS-3` With nothing installed, Codex ends with `codex-acp` under `~/.legos/engines/codex/node_modules/.bin`, Antigravity with `agy` under `~/.legos/engines/antigravity`; nothing else is written outside `~/.legos`.
- `INS-4` A checksum mismatch on the Antigravity tarball is refused with cause `checksum_mismatch` and leaves no files (`cargo test checksum_mismatch_leaves_no_files`).
- `INS-5` An engine already on `PATH` is used as is; no install runs.
- `INS-6` The command `studio doctor` prints a `node` line and a warning per missing npm engine when Node or npm is absent or older than the engine's minimum (Claude 22, Pi 20, Codex 16).

## How to get to it (user POV)

- Today there is no panel for it: the engine detail panel (G4) calls `prepare`. Until then drive the endpoint.

## Driving it with the daemon API

Preconditions: an isolated run, not the user's `~/.legos`. `launch` seeds engines on `fakeengine`, so for `INS-3` use a throwaway `HOME`, `SHELL=/usr/bin/false`, and a `PATH` holding only `node` and `npm` symlinks, then `studio init`, `studio serve`, pair, and call the API.

- **Prepare (`INS-1`, `INS-2`)**: `curl -XPOST -H "authorization: Bearer $TOKEN" $URL/api/v1/engines/eng_codex/prepare` → `202`; read `select data from events where type='engine.prepare'` from `legos-rs.db` → `preparing` then `ready`.
- **Managed files (`INS-3`)**: `ls ~/.legos/engines/codex/node_modules/.bin/codex-acp ~/.legos/engines/antigravity/agy`.
- **Doctor (`INS-6`)**: run `studio doctor` with `PATH=/usr/bin:/bin` and read the `node` line.
- **Unit proof**: `cd server && NO_PROXY=127.0.0.1,localhost cargo test install::` and `cargo test prepare_engine`.

## Gotchas

- Real installs download about 385 MB (Codex) and 50 MB+ (Antigravity); they spend bandwidth, not tokens. Never run an engine turn to verify.
- Engines under `/opt/homebrew/bin` or the login shell's `PATH` count as already installed; hide them (`SHELL=/usr/bin/false`, a minimal `PATH`) or the install is skipped by design.
- Stage directories `~/.legos/engines/.tmp*` exist while an install runs and must be gone afterwards.
