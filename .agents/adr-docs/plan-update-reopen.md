# Plan: Updates that show up and reopen

Status: built 2026-12-24 (steps 1 to 3) · PRs: [#85](https://github.com/panca1093/legos-next/pull/85) · repair 3 waits for the split

## Problem and repair

| Problem | Cause in the code |
|---|---|
| A new version only shows after "Check for updates" | The app checks **once, at launch**. An app left open for days never checks again. If that one check fails, nothing is shown |
| After updating, the app does not come back | It does restart, but **behind other windows**. Tauri 2.13 reopens it with `open -g`, which means "do not bring to front", and our code never asks for focus |

**Repair:**

1. Check at launch, every few hours, and when the app comes back to the front after a while.
2. After the update, bring the window to the front once it is ready.
3. After the [split](plan-app-server-split.md), update app and server together. A server from an older version is replaced, not silently reused as today.

Cause 2 was confirmed with a real update on macOS 27 (2026-12-24), with one correction: the cause is `open -g`, and asking for focus is **not** a repair. A small test app opened with `open -g` that asked to be activated stayed behind, with `activate(ignoringOtherApps:)`, `activate()` and `NSRunningApplication.activate`. So the app now reopens itself with `open -n`, without `-g`, instead of Tauri's `app.restart()`.

A third cause showed up in the first test build: while the window is covered, macOS freezes the page's timers, so a periodic check never ran. The window now has `backgroundThrottling: "throttle"`.

## Steps

| Step | Work | Done when |
|---|---|---|
| 1 | Check regularly and when the app comes back to the front | With a test feed, a new version appears without a click |
| 2 | A failed check is tried again and shown in Settings | Test with no network |
| 3 | Bring the window to the front after an update | One real update between two test builds |

## Progress

- Way: direct, because the owner asked to build the agreed plan on 2026-12-24 and the look does not change
- [x] 1 Understand
- [x] 2 Prove: red in "test: when to check for updates, and reopening in front after one"
- [x] 3 Build: [#85](https://github.com/panca1093/legos-next/pull/85)
- [ ] 4 Review: results and merge are in the PR

## Results (2026-12-24)

Rules: check at launch, every 4 hours, and on coming to the front 30 minutes or more after the last check; a failed check is tried again after 5 minutes. A check gives up after 30 seconds. A check that runs by itself never hides an update already found, and keeps the reason an install failed until there is a newer version.

| Step | Proof |
|---|---|
| 1 | Two test builds with their own identifier and a local feed: the app found the new version with no click (timings shortened in the test copy) and installed it. Journey `e2e/app-update-ui.mjs` (mocked app calls, controlled clock): hours and return to the front |
| 2 | Same journey: a check that fails at launch shows in Settings with its reason and is tried again. Not tried on a Mac with its network off |
| 3 | Old restart: the new app stayed behind another app. New restart: it came to the front when its window showed, with no input on the Mac |

Left open:

- The version that installs an update does the restart. So updating **to** the first version with this repair still opens behind; from the next update on it comes to the front.
- Not tried: a signed release build, macOS older than 27, and a Mac asleep for hours.
