# Plan: One device per client

Status: building · Started 2026-12-26 · Spec: [spec-devices-and-pairing.md](spec-devices-and-pairing.md) §3.14 · Step 3 of [plan-app-server-split.md](plan-app-server-split.md)

**Problem:** every pairing adds a device and nothing removes the old one. A browser tab forgets its pairing when it closes, *Forget paired node* deletes only the local copy, and the app then pairs itself again as a new device without terminal permission. With the only permitted device gone, nobody can change devices any more.

| Step | Work | Check |
|---|---|---|
| 1 | Server: the app on this machine replaces its device and may use terminals; last seen follows use | `the_app_on_this_machine_is_one_device_with_terminal_access`, `last_seen_follows_use_and_is_written_at_most_once_a_minute` |
| 2 | Web: pairing in `localStorage`, forgetting revokes, names and last seen | `device.test.ts`, journey `second-device`; forgetting by hand with `verify-legos` |

Steps 1 and 2 touch different files. The interface between them is `DELETE /devices/{id}`, which exists.

## Risks

| Risk | Answer |
|---|---|
| A process that reads `local.token` now gets terminal permission | It runs as the same user, so it has a shell already. The node switch `terminal.enabled` stays off until somebody turns it on |
| The token stays in the browser profile | It can be removed in Settings; no cookie, so no other site can use it |
| Devices from before are not marked as the app | They stay until removed. *Forget paired node* once gives the app its permission back |

## Progress

- Way: direct, because the owner approved these four repairs and the change of D23 in the chat on 2026-12-26
- [x] 1 Understand
- [x] 2 Prove: red in "test: one device per client"
- [ ] 3 Build
- [ ] 4 Review: results and merge are in the PR
