# Combobox

A field to assign one of many by typing its name: the agent of a task, or the space and repository it works in.

- Props: `label` (accessible name), `options` (`{id,label,text,note,group,icon,media,disabled}`), `value`, `onChange`, `placeholder`, `empty`, `quiet`, `disabled`.
- `quiet`: no outline until it is pointed at or used, for a field in every row of a list.
- `text` is shown in the closed field when `label` alone is not clear there, for example `Payments · payments-api`. Options with the same `group` stand together under its name.
- A click or a letter opens the list, arrows move, Enter chooses, Escape closes only the list.
- A few choices that fit in view: `Choice`. A few without a search: `Select`. The agent of a chat, in the composer: `AgentPicker`.
