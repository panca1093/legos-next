# Plan: Updates that show up and reopen

Status: agreed by the owner 2026-12-23, not started · PRs: none yet

## Problem and repair

| Problem | Cause in the code |
|---|---|
| A new version only shows after "Check for updates" | The app checks **once, at launch**. An app left open for days never checks again. If that one check fails, nothing is shown |
| After updating, the app does not come back | It does restart, but **behind other windows**. Tauri 2.13 reopens it with `open -g`, which means "do not bring to front", and our code never asks for focus |

**Repair:**

1. Check at launch, every few hours, and when the app comes back to the front after a while.
2. After the update, bring the window to the front once it is ready.
3. After the [split](plan-app-server-split.md), update app and server together. A server from an older version is replaced, not silently reused as today.

Cause 2 comes from reading Tauri's source and ours. It still needs one real update to confirm the fix.

## Steps

| Step | Work | Done when |
|---|---|---|
| 1 | Check regularly and when the app comes back to the front | With a test feed, a new version appears without a click |
| 2 | A failed check is tried again and shown in Settings | Test with no network |
| 3 | Bring the window to the front after an update | One real update between two test builds |
