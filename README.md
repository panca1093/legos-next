# Legos · Workspace Agents Studio

Chat with a team of agents you shape. Each agent has a role, skills and memory, and runs on a swappable engine (Claude, Codex, Antigravity, pi) reached over the Agent Client Protocol. Work happens in **spaces** (a context with repos, docs and links); code-editing jobs run in their own **git worktrees**; **goals** are met only when the daemon has verified their checks. A Go daemon runs next to your code; native clients on macOS, Windows, Android and iOS connect to it locally or remotely.

**UI prototype:** live on the [canvas](https://claude.ai/artifact/B8ev4Qekjk79oQjLJVy9QK) (light and dark pages, Play frame + moments); source snapshot in [prototype/](prototype/README.md).

| Doc | What it answers |
|---|---|
| [docs/01-prd.md](docs/01-prd.md) | Problem, concepts (space, source, worktree, agent, engine, session and agent chat, goal, check, issue, wake, skill, memory), requirements, flows, NFRs, risks, milestones |
| [docs/02-architecture.md](docs/02-architecture.md) | Decisions, components, goal, issue and run state machines, wakes, chat → merge sequence, engines + ACP + factory MCP, prompt composition, data model |
| [docs/03-api-spec.md](docs/03-api-spec.md) | Conventions, endpoints, message and card model, WebSocket events, factory MCP tools, ACP mapping |
| [api/openapi.yaml](api/openapi.yaml) | REST contract (source of truth) |
| [docs/04-skeleton.md](docs/04-skeleton.md) | Repo layout, spikes, daemon and client patterns, build order with pass/fail gates |
| [docs/05-design-system.md](docs/05-design-system.md) | Tokens (light Teal Ocean, dark neutral graphite) with measured contrast, layout, components, chat cards, patterns |
| [Alignment audit](docs/06-alignment-audit.md) | Cross-document review and decisions before implementation |
| [docs/07-spec.md](docs/07-spec.md) | Feature contracts (rules + acceptance) and the v0.3 decisions drawn from Paperclip |
| [docs/08-plan.md](docs/08-plan.md) | Milestones from M2 close-out to P2, with verify gates and parallel slices |
| [App diagram](docs/legos-app.png) · [Editable Excalidraw](docs/legos-app.excalidraw) | Desktop and phone, goal lifecycle, and daemon boundaries |

**Stack:** Go + [Laravel Go](https://github.com/laravel/go) daemon · SQLite (WAL) + sqlite-vec · ACP v1 over stdio · factory MCP server · Kotlin Multiplatform + Compose Multiplatform.

**Implementation:** [Repository layout](docs/04-skeleton.md#1-repository-layout) · [M1 headless daemon](daemon/README.md) · [M0 evidence](spikes/README.md).

### Run the macOS client

Start the daemon with `go run . serve` from `daemon`. From `client`, run `gradle run` with JDK 25 or newer and Gradle 9.3. Enter the one-time code printed by the daemon to pair the app. Run `gradle packageUberJarForCurrentOS` to build a runnable JAR in `client/build/compose/jars`. Run `client/scripts/build-macos-app.sh` to build `client/build/macos/Legos Studio.app`, ad-hoc signed for this Mac.
