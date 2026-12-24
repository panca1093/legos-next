# M0 spike evidence

These fixtures run independently of the planned daemon and clients. They answered the first questions before the build; the plan of that time is in git (`git show 474004d:docs/v0.2.0/04-skeleton.md`).

| Spike | Status | Evidence |
|---|---|---|
| S1 · Storage | Verified for M1 | Re-ran the daemon schema migration twice on the same file and queried sqlite-vec v0.1.6. The storage spike also verified WAL and two simultaneous connections. The stock Laravel SQLite driver opens SQLite but has no `vec_version()` registration. The selected fallback is a `database/sql` vector-capable pool. |
| S2 · ACP | Verified on macOS | Claude, Codex, Antigravity and Pi negotiated ACP v1. The daemon CLI probes Pi via its pinned adapter executable. Gemini CLI is outside P0. |
| S3 · Compose | Partial | The [macOS screenshot](compose/macos.png) is verified. Windows, Android and iOS native captures remain pending. This workspace has no Windows runner or Android SDK. Xcode has an iOS SDK, but no bootable iOS simulator runtime was available. |
| S4 · Git | Verified on macOS | The race-enabled fixture verifies diff, candidate-tree identity after squash and cleanup. It excludes the in-repo worktree root in the fixture's local Git ignore file. |
| S5 · Factory MCP | Verified | Claude, Codex and Antigravity called the authenticated HTTP `ping` in live turns. Antigravity required `--process-per-session` and a one-shot approval for the fixture tool. The real Pi SDK and `@openma/pi-acp@0.1.9` called `ping` through tool discovery with a deterministic loopback model. A subscription-backed Pi model was outside this transport test. [Antigravity ACP flags](https://antigravity.google/docs/ide/extensions/acp/#flags) |
| S6 · Memory | Verified for the spike | Chose local `all-minilm:22m` for P0. Warm embedding plus scoped top-8 search across 5,000 synthetic 384-dimensional vectors measured **13.03–22.74 ms p95** across three runs of 100 queries on Apple M3 Pro. The separate relevance sanity check ranked a related note above an unrelated note. |

## Run the probes

From the project root:

```sh
go test -race -count=1 -v ./spikes/worktree/worktree_test.go
(cd spikes/storage && go test -mod=readonly -race -count=1 -v)
(cd spikes/storage && go test -mod=readonly -run '^$' -bench BenchmarkScopedTopEight -benchtime=100x -count=3)
python3 spikes/acp/probe.py claude
python3 spikes/acp/probe.py codex
python3 spikes/acp/probe.py antigravity
```

The ACP probe uses temporary profiles by default. `--mode ping --use-profile` uses the selected adapter's configured login and sends one synthetic model turn. It passes only when the loopback server receives an authenticated `tools/call` for `ping`. It approves only the exact Antigravity fixture tool.

```sh
npm install --ignore-scripts --prefix /tmp/legos-s5-pi @openma/pi-acp@0.1.9 @earendil-works/pi-coding-agent@1.5.2
python3 -B spikes/acp/pi_fixture.py \
  /tmp/legos-s5-pi/node_modules/.bin/openma-pi-acp \
  /tmp/legos-s5-pi/node_modules/@earendil-works/pi-coding-agent
```

For the S6 combined measurement, start a local Ollama instance on port `19434`, load `all-minilm:22m`, and set `LEGOS_BENCH_LOCAL_EMBEDDING=1` when running `BenchmarkLocalEmbeddingAndTopEight` from `spikes/storage`.

Build the Compose desktop shell from `client` with JDK 25 and Gradle 9.3.0. Use `gradle desktopJar` to compile it or `gradle run` to open the desktop window. Use `gradle run --args='--snapshot ../spikes/compose/macos.png'` to render the screenshot without opening a window.
