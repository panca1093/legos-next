# ApprovalCard

Inline gate where an agent waits for you: shows the exact command, why, and where it runs; one decision ends it.

- Props: `command`, `title`, `reason`, `cwd`, `agent` `{name, role}`, `decision` once|always|deny, `onDecide(decision)`, `alwaysLabel`.
- Undecided cards carry the warn border and sit where the agent stopped in the chat; the Inbox lists the same card.
- Shortcuts: A allow once, Shift+A always, D deny.
