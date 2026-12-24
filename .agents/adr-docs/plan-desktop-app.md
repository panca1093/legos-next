# Plan: Desktop app, installer and releases

Status: everything below is built. Open points are in the [backlog](backlog.md). · Moved from the v0.3.0 plan on 2026-12-24

## Built

### Ship the app fix (old row G0)

**Status:** built and released in v0.2.6

~~Commit the ATS fix and the install hints; release a patch with the rebuilt app~~ **Done (`v0.2.6`)**

- **Verify:** Shipped in `v0.2.6` (`src-tauri/Info.plist` + `server/crates/infrastructure/src/engines/acp.rs`)

### Native app "Load failed"

Fixed and released in `v0.2.6`: `NSAllowsLocalNetworking` added in `src-tauri/Info.plist`, merged by Tauri into the bundle

### In-app update

**Status:** built and released in v0.2.4 ([#32](https://github.com/panca1093/legos-next/pull/32))

The app checks the latest GitHub release at launch (and since [Updates that show up and reopen](plan-update-reopen.md) also while it runs) and shows "Legos Studio X is available · Update and restart"; it downloads the signed `.app.tar.gz`, swaps the bundle, stops the node it started and relaunches. Release CI signs the tarball (`TAURI_SIGNING_PRIVATE_KEY` secret) and publishes `latest.json`. Verified locally 2026-12-10 (a 0.2.3 build updated itself to 0.2.4 from a local feed). The desktop pairing moved from the keychain to `~/.legos/app-pairing.json` (mode 600; owner's call 2026-12-10, replaces the keychain in 07-spec §3) because every ad-hoc-signed build asked for keychain access again; the first launch moves an existing keychain pairing into the file. Merged (#32) and released: v0.2.4 carries the updater, v0.2.5 was offered to it through the banner (2026-12-11). Owner feedback on the banner: it sits oddly above the conversation; see G9

### Update card and Settings update (old row G9)

**Status:** built and released in v0.3.0 ([#39](https://github.com/panca1093/legos-next/pull/39), [#43](https://github.com/panca1093/legos-next/pull/43))

Owner feedback 2026-12-11 on the in-app update banner. Replace it with a sticky card that floats beside the app content (not a bar inside the conversation), stays when the user changes page, and can be closed for that version. The version, "Check for updates" and "Update and restart" also live in Settings, so a closed card never hides the update. **Merged (#43)** (`AppUpdate.tsx` using design-system `UpdateCard`, `App.tsx`, `SettingsView.tsx`, `src-tauri/src/main.rs` `current_version` + progress events; `web` lint/typecheck/build, `ui-inventory.mjs`, `src-tauri` `cargo check`, and Playwright E2E with light/dark screenshots pass)

- **Depends on:** G0
- **Verify:** The card shows over every view, survives navigation, closing it hides it until the next version, Settings shows the installed version and updates from there, light and dark screenshots next to the prototype

### Native window

**Status:** built and released in v0.2.5 ([#37](https://github.com/panca1093/legos-next/pull/37))

The macOS app is edge to edge: overlay title bar with the traffic lights inside the workbench header, no outer frame, rail below the lights, drag and double-click zoom on the header (`titleBarStyle: Overlay`, `data-tauri-drag-region`). Browser client is edge to edge too

### Releases

| Release | What is in it |
|---|---|
| v0.2.0 | Released (`v0.2.0` tag). Rows F0–F13, R0, access level per chat (#29), installer and the native macOS app (#30) are merged; details and evidence are in git: `git show 474004d:docs/v0.2.0/08-plan.md` |
| v0.3.0 | Released on 2026-12-14. Version 0.3.0 in `server/`, `src-tauri/` and `tauri.conf.json`; the `v0.3.0` tag makes `release.yml` publish the build and `latest.json`. Rows G0–G7, G9 and G10 are in it; G8 is not built and is not in v0.3.0. Audit on `main` (55410fd), 2026-12-14: `cargo fmt`, `clippy -D warnings`, `cargo test` 215 passed; web lint, `api:lint`, type check and build, prototype lint clean; e2e `g4` 29, `g5` 30, `g10` 9, `f13` 4, `f9` 7 PASS on the fakeengine; one verify-legos launch, doctor and cleanup. `g5` needed a fake signed-in `codex` CLI because the first-agent screen checks `codex login status` since G7. The app and its `studio` sidecar are signed with a fixed self-signed identity (`MACOS_CODESIGN_P12` secret, `LEGOS_CODESIGN_IDENTITY` in `scripts/build-app.sh`) instead of ad hoc, so macOS keeps the Documents, Desktop and Downloads grants across builds and updates; users on 0.2.x are asked once more after updating |

Later releases: [GitHub Releases](https://github.com/panca1093/legos-next/releases).
