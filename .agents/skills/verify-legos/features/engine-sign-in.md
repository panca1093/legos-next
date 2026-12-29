# Engine sign-in

Studio checks whether Claude Code, Codex and Antigravity are signed in (real home, shared with the terminal), and signs them in through a hidden PTY: it shows only the sign-in link, the device code or a paste-code field, never provider output.

## Sub-features

- `LGN-1` `GET /engines/{id}/login` reports `signed_in`, `signed_out`, `unknown` (timeout, network error, no recipe) or `in_progress`, with `account` when known.
- `LGN-2` `POST .../login` returns `200` when already signed in (no `force`), else `202 {state:"starting", kind}`; `force:true` is "Use a different account".
- `LGN-3` The `engine.login` events on the `node` topic carry `starting`, `waiting` (`url`, `code`), `finishing`, `signed_in`, `failed` (`cause`) or `cancelled`; `POST .../login/code` feeds a pasted code (`kind` browser_code only).
- `LGN-4` A new start cancels the old PTY; `DELETE .../login` cancels; a login ends after 15 minutes (`cause: timeout`).
- `LGN-5` The login PTY never appears in `GET /terminals`, never emits `terminal.*`, and provider output never reaches the event stream or log, and the sign-in `url`/`code` reach live `node` subscribers and `GET /engines/{id}/login` only: the `events` table holds the `waiting` event without them.

## How to get to it (user POV)

- Onboarding and the engine detail panel (G4) call these routes; until then the API is the entry point.

## Driving it with curl and cargo test

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `doctor` returned `"ok": true`; `B=$daemon_url/api/v1`, `H="authorization: Bearer $token"`.

- **Check and unsupported (`LGN-1`)**: `curl -s -H "$H" $B/engines/eng_pi/login` -> `{"signed_in":false,"state":"unknown"}`; `curl -s -X POST -H "$H" -H 'content-type: application/json' -d '{}' $B/engines/eng_pi/login` -> `422 engine_unsupported`.
- **Idle cancel and stray code (`LGN-4`)**: `curl -s -X DELETE -H "$H" $B/engines/eng_codex/login` -> `204`; `POST .../eng_claude/login/code` with `{"code":"x"}` -> `409`.
- **No terminal leak (`LGN-5`)**: `curl -s -H "$H" $B/terminals` -> `{"items":[]}`.
- **Every outcome with fake CLIs (`LGN-1`–`LGN-5`)**: `NO_PROXY=127.0.0.1,localhost cargo test --manifest-path server/Cargo.toml login` runs signed in, signed out, network error, URL/code parsing, wrong and right code, force re-login, cancel, replace and timeout against fake `claude`, `codex` and `agy` scripts.

## Gotchas

- The harness engines are all `fakeengine`, so `claude`, `codex` and `agy` resolve from `PATH`; a missing CLI reports `unknown`, never `signed_out`.
- Never run `POST .../login` against real accounts in a verification run: it changes the real home and the terminal's login. The real-account check is owner-run (back up and byte-verify `~/.claude`, `~/.codex`, `~/.gemini` first).
- Tests set `logins.no_open` so the OS browser does not open on the dev machine; the auto-open is owner-run.
