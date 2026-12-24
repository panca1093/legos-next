# ApprovalCard

Inline gate where an agent waits for you: shows the exact command, why, and where it runs; one decision ends it.

- Props: `command`, `title`, `reason`, `cwd`, `agent` `{name, role}`, `decision` once|always|deny, `onDecide(decision)`, `alwaysLabel`.
- One `surface-2` block, at most 480px wide, with no outline; a hairline separates the title from the body, the footer has none; only the status chip says it needs you. Undecided cards sit where the agent stopped in the chat; the Inbox lists the same card.
- Shortcuts: A allow once, Shift+A always, D deny.
