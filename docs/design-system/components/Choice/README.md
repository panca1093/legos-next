# Choice

One choice out of a few that are all in view, each with an icon or a face: the agent of a task, what it may do, when it runs.

- Props: `label` (group name), `options` (`{id,label,note,icon,media,title,disabled}`), `value`, `onChange`, `look`, `disabled`. `media` takes the place of `icon`, for example an agent's face.
- `look`: `cards` (default) for two or three choices that need a line of explanation, `pills` for short words, days or names with a small face.
- Choices that cannot be taken now stay in view, `disabled`, and their `note` says why.
- It is a group of radio buttons: Tab enters it, the arrow keys move and choose.
- Two to four short words that switch a view: `Segmented`. Long lists, or where room is short: `Combobox`.
