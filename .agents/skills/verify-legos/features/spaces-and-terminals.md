# Spaces, repositories and terminals

Users make spaces and agents, attach repositories and folders, read the files and changes of a worktree, and open terminals in them.

## Sub-features

- `SPC-1` Agents and spaces are created, changed, archived, restored and deleted, and each knows the other; a space has a lead when a member may lead.
- `SPC-2` A source is attached from a folder, a repository, a clone or a new repository; an address never shows its password.
- `SPC-3` A worktree's files and diff are read only inside it; a worktree in use is not removed.
- `SPC-4` A terminal opens only with the switch on and the device permitted, and shows nothing of it after it is closed or revoked.
- `SPC-5` In the Mac app a terminal lives in a host of its own (`server/crates/infrastructure/src/spaces/host/`): its command goes on while the server restarts, is updated or crashes, and its output is there afterwards. A device that was removed meanwhile loses it. *Quit and Stop Background Work* ends terminals and host.
- `SPC-6` Closing a pane, a reload or closing the app leaves a terminal with a running command open. It is in the list beside the panes with command, folder, time and the other device that opened it, and the status bar counts it while the screen is closed. An idle shell ends with its pane.
- `SPC-7` A repo whose `origin` names a user is delivered and checked by `studio doctor` as that user; a clone keeps the ssh user and no password: `NO_PROXY=127.0.0.1,localhost cargo test --manifest-path server/Cargo.toml -p infrastructure names_a_user`, `NO_PROXY=127.0.0.1,localhost cargo test --manifest-path server/Cargo.toml -p infrastructure a_clone_keeps_the_ssh_user`, `NO_PROXY=127.0.0.1,localhost cargo test --manifest-path server/Cargo.toml -p studio doctor_checks_a_remote`.

## How to get to it (user POV)

- `Sessions & code` in the navigation rail, then a space: its settings, its repositories, the Files panel of a session, and `Terminal`.
- `Add space or repository`, and the agents screen.

## Driving it with cargo test and the journeys

Preconditions: `server/target/fakeengine` is built.

- **Answers, errors, records and events (`SPC-1` to `SPC-4`)**: `cargo test --locked --manifest-path server/Cargo.toml -p studio --lib -- tests::spaces:: tests::sources:: tests::terminal::` -> all pass.
- **Files and diff of a worktree (`SPC-3`)**: `npm --prefix web run journeys -- goal` opens the diff of a goal; the file tree and search by hand.
- **Terminal screen (`SPC-4`, `SPC-6`)**: `npm --prefix web run journeys -- terminal` -> passes.

- **Terminals across a restart, and what runs in them (`SPC-5`, `SPC-6`)**: `cargo test --locked --manifest-path server/Cargo.toml -p studio --test background` -> all pass. It runs the real server and the real host (`STUDIO_HOST` names the program).
- **Terminal colours, by hand**: run `printf '\e[47;30m on white \e[40;37m on black \e[0m\n'` in light and dark, and change the theme in the account menu while it is open -> white stays light, black stays dark. The palette has a unit test, `web/src/lib/theme.test.ts`.

## Gotchas

- A terminal that still ends counts against the limit of 16; wait for it before counting.
- A test that clones needs a server of its own; `git` hides a password in its own messages, so look at its trace to prove that Studio hides it.
