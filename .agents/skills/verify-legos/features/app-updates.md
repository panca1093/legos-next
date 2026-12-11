# App updates

Desktop users see a floating update card whenever a newer release is available, can dismiss it per version without hiding the update in Settings, can check for updates on demand, and see the real error message if checking or installing fails.

## Sub-features

- `UPD-1` Floating `UpdateCard` renders over Home and survives navigation to Sessions and Settings.
- `UPD-2` Dismissing the card hides it and persists `legos.update.skipped` in `localStorage`; Settings `UpdateRow` still shows the installed version and `Update and restart`.
- `UPD-3` A newer available version re-shows the floating card.
- `UPD-4` Install failures show the real invoke error under the Retry card and in Settings; check failures stay in Settings and never show on the floating card as an install failure.

## How to get to it (user POV)

- Launch the desktop app when a newer GitHub release exists (floating card appears bottom-right).
- Open `Settings` → `General & Guardrails` to inspect the installed version, click `Check for updates`, or click `Update and restart` / `Retry`.

## Driving it with Playwright (Tauri IPC boundary mock)

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `verify-env.mjs doctor --run-id "$RUN_ID"` returned `"ok": true`.

- **Exercise floating card, dismiss, Settings row, newer version, and failure states (`UPD-1`–`UPD-4`)**: launch Playwright Chromium against `web_url` with `page.addInitScript` providing `window.__TAURI_INTERNALS__` (`current_version` → `"0.2.6"`, `check_update` → `"0.2.7"`, then `"0.2.8"`, plus rejecting `check_update` / `install_update` to verify `UPD-4`), verify ARIA `role="status"` (`App update`), `role="alert"` error text, and `localStorage.getItem('legos.update.skipped')`, and save light/dark screenshots to `/tmp/legos-verify-evidence-$RUN_ID/app-updates/`.

## Gotchas

- `window.__TAURI_INTERNALS__` mocks the desktop IPC boundary in Chromium; it does **not** exercise the real Tauri updater signature check or bundle swap (`update-progress` / `update-restarting`). Report the real local-feed `.app` update test separately as owner-run.
- In a plain browser (`!isTauri()`), the floating card never renders and Settings shows the browser-only message.
