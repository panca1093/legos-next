# Composer

The Studio composer keeps attachment, message and send controls in a single growing card, with scope, agent, engine and permissions below.

- Use `studio` for ongoing conversations and first messages. Supply the supported context, engine/model and permission controls as separate slots. Supply `onAttach` where attachment selection is available.
- Represent current permissions with a shield and an accessible name and tooltip that identify the current level. Pass a React control when it opens a real permission picker.
- Enter sends, Shift+Enter adds a line, and text composition events keep their normal behavior.
- The default composer layout continues to support `value`/`onChange` or uncontrolled `defaultValue`, `onSend(text)`, `placeholder`, `context` chips, `onAttach`, `model`, `access`, `rows`, and `autoGrow`.

- `ComposerChip` is the quiet control every slot uses: icon, label, muted detail, a chevron only when it opens a menu. Chips shrink and truncate; the send button never does.
- Context shows only what is attached to this conversation. Access is the chat's level (Plan, Accept edits, Full access) or its guardrail.
- One composer for every chat: the orchestrator's home chat, agent chats and session chats.
- Slots take React nodes as well as config: `context`, `model` and `access` can be `ComposerMenu` (a chip that opens a menu of options: `options`, `value`, `onChange`) or a disabled `ComposerChip`. Extra props: `disabled`, `maxLength`, `autoFocus`, `ariaLabel`, `sendLabel`.
- `AgentPicker` is the one place to say who does the work: the agent's name, which opens a combobox: a plain "Change agent…" line over rows of small avatar and name (type to filter, arrows and Enter pick). The model is not chosen here; it lives in the agent's settings. `EffortPicker` sits on the right: one word that opens sideways into the levels the model offers (low, medium, high, max, ultra) and closes again on a pick. Pass `spaceName` before a session exists: agents marked `outside` are listed apart and join the space when it starts. It has no engine list, handoff or settings rows.
- `WorkContext` shows where the work runs (repository and branch) as quiet text beside the agent. It is not a control.
