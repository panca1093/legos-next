# Plan: App and server apart

Status: step 3 is built, the others can start · Spec: [spec-app-server-split.md](spec-app-server-split.md) · PRs: none yet

| Step | Work | Done when |
|---|---|---|
| 1 | The app installs and starts the background service; closing the app leaves it running (S1, S2) | Acceptance 1 to 3 on a test account, not on the owner's running app |
| 2 | Update app and server together; an older server is replaced (S3) | Acceptance 6 |
| 3 | Device list: browser stays paired, real names and last seen (S5). Built apart: [plan-devices-and-pairing.md](plan-devices-and-pairing.md) | Acceptance 4 |
| 4 | List of open terminals; closing the view only detaches (S6) | Acceptance 5 |
| 5 | "This Mac" and "Other servers" in Settings (S4) | Switch between two test servers |

Steps 1 and 2 are one release: a server that keeps running must also be replaced correctly by an update.

It touches mostly the app shell and web, so it can run next to the server architecture work. The `security` and `spaces` areas, which steps 3 and 4 need, have moved.

## Risks

| Risk | Answer |
|---|---|
| Two servers use the same data | The app checks for a healthy server first; the service holds a lock |
| The service does not start | The app starts the server itself, as today, and says so |
| It runs forever unnoticed | A menu item stops it, and Settings shows that it runs |

## Results

None yet.
