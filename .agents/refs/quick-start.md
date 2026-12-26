# Quick start

All commands run from the repo root.

**Needed:** Rust (stable), Node.js 22, Go (builds the fake engine), git and `gh`.

## First time

```bash
npm ci --prefix web
cargo build --locked --manifest-path server/Cargo.toml
server/scripts/build-fakeengine.sh
```

"Cannot find module" after a pull or rebase means the packages changed: run `npm ci --prefix web` again.

## Run it safely

**Never develop against `~/.legos`.** That is the owner's real data, and it is the default folder. Use the isolated run: its own data, free ports and a fake engine, so it costs no tokens.

```bash
node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id my-run
node .agents/skills/verify-legos/scripts/verify-env.mjs doctor --run-id my-run
node .agents/skills/verify-legos/scripts/verify-env.mjs cleanup --run-id my-run
```

`launch` prints the address to open. More in the [verify-legos skill](../skills/verify-legos/SKILL.md).

To start the server by hand, give it a folder: `server/target/debug/studio init --data <folder>`.

## Check your work

While working, run only what you touch:

```bash
(cd server && cargo test --locked budget)
scripts/check.sh docs   # after you change a document: links and wiki headers
```

Before a PR, everything GitHub runs, plus the Keychain tests on a Mac:

```bash
scripts/check.sh
```

If the app window, its packages or its build changed, also a trial build of the app for your system. It is deleted afterwards:

```bash
scripts/check.sh app
```

Which check runs where: [checks](../../docs/wiki/standards/checks.md).

If the server or the app changed, also the browser journeys, about three minutes on a Mac: the new ones in `web/journeys/` and, until they are replaced, the old ones in `e2e/`:

```bash
scripts/check.sh journeys         # all of them; add a name, such as g4-ui, for one old journey
npm --prefix web run journeys -- chat    # one new journey, on what is already built
```

## Before you change something

1. Find the feature in the [work records](../adr-docs/README.md) and read its spec and plan.
2. Own branch and worktree.
3. Follow [tdd.md](tdd.md).
4. Changed the API? Edit `api/openapi.yaml`, then `npm --prefix web run api:types`.
