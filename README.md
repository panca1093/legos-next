# Legos · Workspace Agents Studio

Chat with the coding agents you already use (Claude, Codex, Antigravity, pi, more later) from one studio. Pick an engine and a model, or create custom agents with their own role, skills and memory. Work happens in **spaces** (a context with repos, docs and links); code-editing jobs run in their own **git worktrees**; **goals** are met only when the daemon has verified their checks, and code goals end in a pull request you review and merge on GitHub. Engines are reached over the Agent Client Protocol.

Every running daemon is a **node**. The desktop app (Tauri 2) and the phone app are clients that hold a list of nodes, so one client can work with your Mac and any number of VPSs. Agents coordinate inside one node, never across machines. MCP servers and skills you connect in Studio can be installed into each coding agent's own config, with the secrets kept in Studio.

**Stack:** Rust daemon on Laravel Rust (`laravel-rust` crate) (single binary) · SQLite + sqlite-vec · ACP v1 over stdio · Studio MCP server · React + TypeScript web client in a Tauri 2 shell.

## Repository

| Path | What |
|---|---|
| `daemon/` | The Rust daemon and its `studio` CLI |
| `web/`, `src-tauri/` | The client: React + TypeScript (Vite, Tailwind v4) in a Tauri 2 shell |
| `api/openapi.yaml` | The REST contract (source of truth) |
| `prototype/` | Visual spec with mock data, and the design tokens |
| `design/` | Copy of the Legos Studio Design System |
| `e2e/` | UI acceptance scripts per feature |

## Docs

| Doc | What it answers |
|---|---|
| [Work records](.agents/adr-docs/README.md) | Spec and plan of each feature: decisions, behaviour, acceptance, progress |
| [docs/v0.3.0/plan.md](docs/v0.3.0/plan.md) | Status of each row |
| [Wiki](docs/wiki/index.md) | Our standards: workflow, review and merge, Rust, testing |
| [docs/v0.2.0/01-prd.md](docs/v0.2.0/01-prd.md) | Problem, concepts, requirements, flows, risks |
| [docs/v0.2.0/02-architecture.md](docs/v0.2.0/02-architecture.md) | Decisions, components, state machines, engines and ACP, data model |
| [docs/v0.2.0/03-api-spec.md](docs/v0.2.0/03-api-spec.md) | Conventions, endpoints, message and card model, WebSocket events, Studio MCP tools |
| [docs/v0.2.0/04-skeleton.md](docs/v0.2.0/04-skeleton.md) | Repo layout, daemon and client patterns |
| [docs/v0.2.0/05-design-system.md](docs/v0.2.0/05-design-system.md) | Tokens, layout, components, chat cards |
| [docs/v0.2.0/07-spec.md](docs/v0.2.0/07-spec.md) | Decisions and words for the whole app |
| [AGENTS.md](AGENTS.md) | How coding agents work in this repo |
| [App diagram](docs/v0.2.0/legos-app.png) · [Editable Excalidraw](docs/v0.2.0/legos-app.excalidraw) | Desktop and phone, goal lifecycle, daemon boundaries |

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/panca1093/legos-next/main/install.sh | sh
studio
```

macOS (Apple Silicon only) and Linux (arm64 and x86_64). Linux needs glibc 2.39 or newer (Ubuntu 24.04+, Debian 13+, Fedora 40+; not Alpine/musl) because the bundled ONNX Runtime is built with a newer toolchain. The installer verifies the release checksum, puts `studio` in `~/.local/bin` and the web client in `~/.local/share/studio/web`. `studio` with no arguments creates `~/.legos` on the first run, prints a one-time pairing code and serves the node and the web client at `http://127.0.0.1:7420`; later runs just start the node (`studio pair` prints a new code). `studio --version` prints the version. Installer options (environment): `STUDIO_VERSION` (a tag such as `v0.1.0`, default latest), `STUDIO_PREFIX` (default `~/.local`), `STUDIO_BASE_URL`.

**Native app (macOS, Apple Silicon).** `Legos Studio.app` bundles its own `studio` node: opening it starts the node, pairs this Mac without a code and stops the node it started when you quit (a node that was already running is reused and left alone). Install it with `curl -fsSL https://raw.githubusercontent.com/panca1093/legos-next/main/install.sh | sh -s -- --app`, which puts it in `/Applications` (or `~/Applications`) and opens it, or download `legos-studio-aarch64-apple-darwin.dmg` from the release. The app is signed ad hoc, not notarized: a downloaded `.dmg` is quarantined and macOS asks you to approve it once (System Settings, Privacy & Security, Open Anyway), while the installer path is not quarantined. `scripts/build-app.sh` builds it locally, and `e2e/app-install.sh` installs the packaged app into a temp directory and checks it.

Checks: `scripts/check.sh`. A release is cut by pushing a tag `vX.Y.Z` that matches `version` in `daemon/Cargo.toml`: the `release` workflow builds the four targets and attaches `studio-<target>.tar.gz` and `SHA256SUMS`. `daemon/scripts/package.sh <target>` builds the same tarball locally, and `e2e/studio-start.sh` installs it into an empty HOME and starts it.

## Run

```bash
cd daemon && cargo run -- init && cargo run -- serve   # the node; prints a one-time pairing code
cd web && npm install && npm run dev                      # the client in a browser
cd web && npm run tauri dev                               # the client in the Tauri shell
cd prototype && npm install && npm run dev                # the prototype with mock data
```
