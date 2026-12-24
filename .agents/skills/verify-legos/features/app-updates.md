# App updates

Desktop users see a floating update card whenever a newer release is available, can dismiss it per version without hiding the update in Settings, can check for updates on demand, and see the real error message if checking or installing fails.

## Sub-features

- `UPD-1` Floating `UpdateCard` renders over Home and survives navigation to Sessions and Settings.
- `UPD-2` Dismissing the card hides it and persists `legos.update.skipped` in `localStorage`; Settings `UpdateRow` still shows the installed version and `Update and restart`.
- `UPD-3` A newer available version re-shows the floating card.
- `UPD-4` Install failures show the real invoke error under the Retry card and in Settings; check failures stay in Settings and never show on the floating card as an install failure.
- `UPD-5` The app checks at launch, every 4 hours, and on window `focus` 30 minutes or more after the last check (`web/src/lib/updateSchedule.ts`).
- `UPD-6` A failed check, also one at launch, shows in Settings and is tried again after 5 minutes. A check that runs by itself never hides an update already found, and keeps an install error until a newer version.
- `UPD-7` After `Update and restart` the new app comes to the front (native only).

## How to get to it (user POV)

- Launch the desktop app when a newer GitHub release exists (floating card appears bottom-right).
- Open `Settings` → `General & Guardrails` to inspect the installed version, click `Check for updates`, or click `Update and restart` / `Retry`.

## Driving it with Playwright (Tauri IPC boundary mock)

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `verify-env.mjs doctor --run-id "$RUN_ID"` returned `"ok": true`.

- **Exercise floating card, dismiss, Settings row, newer version, and failure states (`UPD-1`–`UPD-4`)**: launch Playwright Chromium against `web_url` with `page.addInitScript` providing `window.__TAURI_INTERNALS__` (`current_version` → `"0.2.6"`, `check_update` → `"0.2.7"`, then `"0.2.8"`, plus rejecting `check_update` / `install_update` to verify `UPD-4`), verify ARIA `role="status"` (`App update`), `role="alert"` error text, and `localStorage.getItem('legos.update.skipped')`, and save light/dark screenshots to `/tmp/legos-verify-evidence-$RUN_ID/app-updates/`.

- **`UPD-5`/`UPD-6`**: call `page.clock.install()` before loading, then drive with `page.clock.runFor`; keep a counter in the `check_update` mock and assert it does not move before the time is up. Set `window.isTauri = true`. To reach the card while it covers the Settings button, click the card's own `Update and restart`.

## Native check (`UPD-5`, `UPD-7`)

Needed when the updater, the restart or the timers change. The browser mock cannot show either macOS behaviour.

- Work in a copy of the repo. Give the test build its own `productName`, `identifier`, deep-link scheme, updater key (`tauri signer generate`) and a local `http` feed (`dangerousInsecureTransportProtocol`).
- Hard-code `data_dir()` to a temporary folder, skip `take_keychain_pairing()` (it moves the real keychain pairing), use another port than 7420 and an empty program as the sidecar. Shorten the timings in `updateSchedule.ts`, and install automatically when an update is found, so nothing has to be clicked.
- Build the next version too, serve it, and watch the front app with `lsappinfo info -only name "$(lsappinfo front)"`. Note the idle time (`ioreg -c IOHIDSystem`): a click by the user changes the answer.
- Stop only the processes you started, then `lsregister -u` the test apps.

## Gotchas
- macOS freezes a covered window's timers unless `backgroundThrottling` is set; a browser test will not show it.
- A restarted app opened with `open -g` cannot bring itself to the front.

- `window.__TAURI_INTERNALS__` mocks the desktop IPC boundary in Chromium; it does **not** exercise the real Tauri updater signature check or bundle swap (`update-progress` / `update-restarting`). Report the real local-feed `.app` update test separately as owner-run.
- In a plain browser (`!isTauri()`), the floating card never renders and Settings shows the browser-only message.
