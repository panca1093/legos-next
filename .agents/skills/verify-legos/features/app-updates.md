# App updates

Desktop users see a floating update card whenever a newer release is available, can dismiss it per version without hiding the update in Settings, can check for updates on demand, and see the real error message if checking or installing fails.

## Sub-features

- `UPD-1` Floating `UpdateCard` renders over Home and survives navigation to Sessions and Settings.
- `UPD-2` Dismissing the card hides it and persists `legos.update.skipped` in `localStorage`; Settings `UpdateRow` still shows the installed version and `Update and restart`.
- `UPD-3` A newer available version re-shows the floating card.
- `UPD-4` Install failures show the real invoke error under the Retry card and in Settings; check failures stay in Settings and never show on the floating card as an install failure.
- `UPD-5` The app checks at launch, every 4 hours, and on window `focus` 30 minutes or more after the last check (`web/src/lib/updateSchedule.ts`).
- `UPD-6` A failed check, also one at launch, shows in Settings and is tried again after 5 minutes. A check that runs by itself never hides an update already found, and keeps an install error until a newer version.
- `UPD-8` Before an update is installed the server stops. An idle one without a question; with running work the dialog offers *Update when finished* and *Stop and update* (rules in `web/src/lib/stopServer.test.ts`). While it waits the card says so; its *Stop work and update* asks again with what runs by then, and its close button cancels the update.
- `UPD-9` *Quit and Stop Background Work* in the app menu asks the same way; plain *Quit* leaves the server running (native only).
- `UPD-10` Settings says whether background work goes on after quitting.
- `UPD-11` A card at the top right says why the server on this Mac does not run, does not start, or came back with another version than the app, also during onboarding. *Start the server* tries again and shows the new reason when that fails.
- `UPD-7` After `Update and restart` the new app comes to the front (native only).

## How to get to it (user POV)

- Launch the desktop app when a newer GitHub release exists (floating card appears bottom-right).
- Open `Settings` → `General & Guardrails` to inspect the installed version, click `Check for updates`, or click `Update and restart` / `Retry`.

## Driving it with Playwright (Tauri IPC boundary mock)

`UPD-5` and `UPD-6`: the rules are in `web/src/lib/updateSchedule.test.ts` (`npm --prefix web test`). The screen is checked by hand, in the app.

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `verify-env.mjs doctor --run-id "$RUN_ID"` returned `"ok": true`.

- **Exercise floating card, dismiss, Settings row, newer version, and failure states (`UPD-1`–`UPD-4`)**: launch Playwright Chromium against `web_url` with `page.addInitScript` providing `window.__TAURI_INTERNALS__` (`current_version` → `"0.2.6"`, `check_update` → `"0.2.7"`, then `"0.2.8"`, plus rejecting `check_update` / `download_update` to verify `UPD-4`), verify ARIA `role="status"` (`App update`), `role="alert"` error text, and `localStorage.getItem('legos.update.skipped')`, and save light/dark screenshots to `/tmp/legos-verify-evidence-$RUN_ID/app-updates/`.

## Native check (`UPD-5`, `UPD-7`)

Needed when the updater, the restart or the timers change. The browser mock cannot show either macOS behaviour.

- Work in a copy of the repo. Give the test build its own `productName`, `identifier`, deep-link scheme, updater key (`tauri signer generate`) and a local `http` feed (`dangerousInsecureTransportProtocol`).
- Hard-code `data_dir()` to a temporary folder, skip `take_keychain_pairing()` (it moves the real keychain pairing), use another port than 7420 and an empty program as the sidecar. Shorten the timings in `updateSchedule.ts`, and install automatically when an update is found, so nothing has to be clicked.
- Build the next version too, serve it, and watch the front app with `lsappinfo info -only name "$(lsappinfo front)"`. Note the idle time (`ioreg -c IOHIDSystem`): a click by the user changes the answer.
- Stop only the processes you started, then `lsregister -u` the test apps.

- **Exercise the server card (`UPD-11`)**: the same stubs, with `server_state` → `{version: null}` and `start_server` rejecting with a text; then `server_state` staying on an old version while `start_server` succeeds. The page loads again only when the version matches.

## Native check of the background server (`UPD-9`)

Needed when `src-tauri/src/main.rs` or `server/crates/studio/src/service.rs` changes.

- Build with another `productName`, `identifier` and deep-link scheme (`tauri build --debug --bundles app --config <file>`), so that macOS keeps its permissions apart from the installed app.
- Start the program inside the bundle with `STUDIO_DATA`, `STUDIO_PORT` and `STUDIO_SERVICE` set to your own values. Put an `app-pairing.json` with `{}` into the data folder first, or the app takes the pairing of the real one from the keychain.
- Check with `launchctl print gui/$(id -u)/$STUDIO_SERVICE`: the same pid after the app is gone, a new pid after `kill -9`, none after a clean stop.
- Remove the service (`launchctl bootout`) and its file in `~/Library/LaunchAgents`.

## Gotchas
- macOS freezes a covered window's timers unless `backgroundThrottling` is set; a browser test will not show it.
- A restarted app opened with `open -g` cannot bring itself to the front.

- `window.__TAURI_INTERNALS__` mocks the desktop IPC boundary in Chromium; it does **not** exercise the real Tauri updater signature check or bundle swap (`update-progress` / `update-restarting`). Report the real local-feed `.app` update test separately as owner-run.
- In a plain browser (`!isTauri()`), the floating card never renders and Settings shows the browser-only message.
