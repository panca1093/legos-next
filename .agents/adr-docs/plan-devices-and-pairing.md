# Plan: One device per client

Status: built and released in v0.5.5 · Started 2026-12-26 · Spec: [spec-devices-and-pairing.md](spec-devices-and-pairing.md) §3.14 · Step 3 of [plan-app-server-split.md](plan-app-server-split.md)

**Problem:** every pairing adds a device and nothing removes the old one. A browser tab forgets its pairing when it closes, *Forget paired node* deletes only the local copy, and the app then pairs itself again as a new device without terminal permission. With the only permitted device gone, nobody can change devices any more.

| Step | Work | Check |
|---|---|---|
| 1 | Server: the app on this machine replaces its device and may use terminals; last seen follows use | `the_app_on_this_machine_is_one_device_with_terminal_access`, `last_seen_follows_use_and_is_written_at_most_once_a_minute` |
| 2 | Web: pairing in `localStorage`, forgetting revokes, names and last seen | `device.test.ts`, journey `second-device`; forgetting by hand with `verify-legos` |

Steps 1 and 2 touch different files. The interface between them is `DELETE /devices/{id}`, which exists.

## Results

| # | Acceptance | Proof |
|---|---|---|
| 1 | The app that pairs again is one device with terminal access | Test `the_app_on_this_machine_is_one_device_with_terminal_access`; by hand with the app's own calls stubbed in Chrome |
| 2 | *Forget* in the node switch revokes, also forgets when the node is away | `pairing.test.ts`, journey `second-device`; by hand with the server frozen |
| 3 | A new tab adds no device | Journey `second-device` opens a tab; by hand the count stayed the same |
| 4 | Own names, last seen follows use | `device.test.ts`, test `last_seen_follows_use_and_is_written_at_most_once_a_minute` |

Not checked: the built app itself; the desktop calls were stubbed.

The review measured the write of "last seen": while another program held the database, one request waited 5 s and 30 at once up to 20 s; all were answered. Studio itself was not seen to hold it that long.

## Risks

| Risk | Answer |
|---|---|
| A process that reads `local.token` now gets terminal permission | It runs as the same user, so it has a shell already. On a local node the switch `terminal.enabled` is on by default, and this device may change it, change other devices and let new ones in. So the file's mode (0600) is the only protection |
| The token stays in the browser profile | It can be removed in Settings; no cookie, so no other site can use it |
| Devices from before are not marked as the app | They stay until removed. *Forget* in the node switch once gives the app its permission back |

## Progress

- Way: direct, because the owner approved these four repairs and the change of D23 in the chat on 2026-12-26
- [x] 1 Understand
- [x] 2 Prove: red in "test: one device per client"
- [x] 3 Build: [#120](https://github.com/panca1093/legos-next/pull/120)
- Screenshots: the owner accepted the ones in the chat on 2026-12-26
- [x] 4 Review: merged in [#120](https://github.com/panca1093/legos-next/pull/120)
