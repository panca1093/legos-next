# Choice

One choice out of a few that are all in view, each with an icon or a face: the agent of a task, what it may do, when it runs.

- Props: `label` (group name), `options` (`{id,label,note,icon,media,title,disabled}`), `value`, `onChange`, `look`, `disabled`. `media` takes the place of `icon`, for example an agent's face.
- `look`: `cards` (default) for two or three choices that need a line of explanation, `tiles` for up to five faces, `pills` for short words such as days. More than five: four faces and `more`.
- Choices that cannot be taken now stay in view, `disabled`, and their `note` says why.
- `more` (`{label,note,title,media,on,expanded,onClick}`) is a last, dashed tile that opens a `Combobox` for the rest. What was found there takes its place, chosen; a click on it searches again.
- It is a group of radio buttons: Tab enters it, the arrow keys move and choose.
- Two to four short words that switch a view: `Segmented`. Long lists, or where room is short: `Combobox`.
