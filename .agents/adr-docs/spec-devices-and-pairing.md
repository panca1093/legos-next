# Spec: Devices, pairing and stream tickets

Plan for one device per client: [plan-devices-and-pairing.md](plan-devices-and-pairing.md)

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D14 | Stream tickets | Browser WebSocket auth uses a short-lived, single-use ticket from `POST /stream-tickets`. No bearer token in URLs | — | One code path for web, PWA and Tauri |
| D22 | Nodes and clients | Every running daemon is a **node** and a server. The desktop app and the phone app are **clients** holding a list of nodes, with one device token per node (switching never mixes events or tokens). A pairing is always client to node: the node shows a one-time code and QR (`studio pair`, over SSH for a VPS), the client scans or types it. Local proof, not a code, covers a client on the node's own machine (D23). A2A packets, delegation and every other coordination stay inside one node; there is no federation between nodes. The phone connects directly to each node (for example over Tailscale), not through the desktop; an already-paired device may approve a new one | — | Many VPSs and a Mac, one client, no node-to-node trust to design |
| D23 | Local pairing | A client on the same machine pairs without a code. The node writes `<data>/local.token` (mode 0600); the Tauri app reads it and exchanges it for a device token, and the node checks the `Host` and `Origin` headers. No unauthenticated loopback pairing exists. **Since 2026-12-26 (owner):** this client is one device. It always gets the `terminal` permission, and pairing again revokes the device it had before | — | A shell is behind the pairing; "no code" must still prove the local user |

### 3.12 Stream tickets (D14) — PRD CL-6

Browser WebSockets cannot send an `Authorization` header, so clients exchange the device bearer token for a ticket over REST. The web client, the PWA and Tauri use the same path.

| Rule | Decision |
|---|---|
| Issue | `POST /stream-tickets` with the device bearer token returns `{ticket, expires_at}` |
| Lifetime | 30 seconds from issue |
| Single use | A ticket upgrades exactly one WebSocket; a second use is refused |
| Binding | Bound to the issuing device and to one target: `stream` (the event stream) or `terminal:<id>`. A ticket for one target is refused for another |
| Upgrade | The client passes `?ticket=` on the WebSocket upgrade; no bearer token in any URL |
| Storage | Tickets are stored hashed and never logged at any level; access logs redact the query string on `/stream` and `/terminals/*/stream` |
| Revocation | A revoked device's unexpired tickets are refused |

**Accept:** a ticket works once, then is refused; an expired ticket (after 30 s) is refused; a ticket for the event stream is refused on a terminal upgrade and the reverse; a ticket issued to device A is refused for device B; a grep of the database and logs after a run (including access logs for `/stream` and `/terminals/*/stream` requests) finds no raw ticket and no bearer token in any URL.

### 3.14 Nodes, clients and pairing (D22, D23) — PRD CL-3, CL-6

| Rule | Decision |
|---|---|
| Node | Every running daemon (a Mac, a VPS, a home server) is a node and a server. A node is independent: its own spaces, agents, memory, budgets and devices |
| Client | The desktop app and the phone app are clients. Each holds a list of nodes with one device token per node in the keychain, and an active node. Switching reloads that node's spaces, sessions and streams and never mixes events or tokens (§3.9) |
| Pairing | Client to node only. `studio pair` on the node prints a one-time code (10 minutes) and a QR that encodes the node address and the code. A phone scans it; a desktop types the address and code. Codes are stored hashed and single use |
| Local client | A client on the node's own machine uses no code. The Tauri app reads `<data>/local.token` (mode 0600) and exchanges it for a device token; the node also requires an allowed `Host` and `Origin`. A browser tab on the same machine has no access to the file and pairs with a code |
| One app per node | A device paired with `local.token` is the app on the node's machine. It always gets the `terminal` permission: who can read the file already has a shell as that user. Pairing again revokes the one before, with its terminals and tickets. Devices paired with a code or an approval are left alone (owner, 2026-12-26) |
| Browser | Keeps its pairing in `localStorage`, so new tabs and restarts use the same device. The token stays in that browser profile until the device is forgotten or removed. All tabs share one list of nodes: switching, adding and forgetting work on the list as it is kept now, not as the tab read it |
| Forgetting | *Forget* in the node switch also revokes the device on the node. When the node cannot be reached the client forgets it anyway, and the entry stays in the list until it is removed there. Pairing again with a node the client already knows revokes its old device the same way |
| Name and last seen | The app is listed as *Legos Studio on Mac*, a browser by its own name, such as *Chrome on Mac*. "Last seen" is the last request of the device, written at most once a minute |
| Phone | Connects directly to each node over the network the node is bound to (for example Tailscale). It does not go through the desktop, so it works while the desktop sleeps |
| Approving a device | A device that already holds the `terminal` permission may approve a new device from a prompt instead of an SSH session. The new device still receives its own token for that node |
| Revoking | A device holding the `terminal` permission may revoke another device; any device may revoke itself; the node's `studio` CLI may revoke any device. Revoking closes the device's terminals and refuses its tickets (§3.8, §3.12) |
| No federation | Nodes do not pair with each other. A2A packets, delegation and escalation never cross nodes (D22) |

**Accept:** a local Tauri client reaches a working workspace without typing a code, and a process without read access to `local.token` cannot obtain a device token; a second node can be added from the same client with its own code and keeps its own token; a code works once and expires after 10 minutes; a request with a foreign `Origin` is refused; a phone paired to two nodes shows each node's data separately; revoking a device on one node leaves its other nodes unaffected.

**Accept, one device per client (2026-12-26):**

| # | Criterion |
|---|---|
| 1 | The app pairs again: its old device is revoked with its terminals, the new one may use terminals, other devices stay |
| 2 | *Forget* in the node switch revokes the device on the node, and still forgets when the node is away |
| 3 | A new tab of a paired browser opens without pairing and adds no device |
| 4 | The app and each browser have their own name, and "last seen" follows use |
