# Composer

The message box: a context row on a `surface-2` tray (where the work runs: machine, space or repo, branch), and inside it a raised card with the text and one toolbar — attach and engine · model on the left, access level and the round send button on the right. Enter sends, Shift+Enter breaks a line.

- Props: `value`/`onChange` or uncontrolled `defaultValue`, `onSend(text)`, `placeholder`, `context` chips `{label, icon, menu}`, `onAttach` (`null` hides +), `model` `{label, detail, menu}`, `access` (label), `rows`, `autoGrow` (starts at one line and grows with the text up to eight lines; use it in a running conversation, not on a landing).
- `ComposerChip` is the quiet control every slot uses: icon, label, muted detail, a chevron only when it opens a menu. Chips shrink and truncate; the send button never does.
- Context shows only what is attached to this conversation. Access is the chat's level (Plan, Accept edits, Full access) or its guardrail.
- One composer for every chat: the orchestrator's home chat, agent chats and session chats.
- Slots take React nodes as well as config: `context`, `model` and `access` can be `ComposerMenu` (a chip that opens a menu of options: `options`, `value`, `onChange`) or a disabled `ComposerChip`. Extra props: `disabled`, `maxLength`, `autoFocus`, `ariaLabel`, `sendLabel`.
