# Select

A dropdown for one choice out of a few, each with an optional line that says what it does: chat access, memory scope, app access.

- Props: `label` (accessible name), `options` (`{id,label,note,disabled}`), `value`, `onChange`, `placeholder`, `align` left|right (menu edge, default right), `disabled`.
- Put the explanation of an option in its `note`, not on the page.
- Arrow keys, Home and End move, Escape closes only the menu and returns focus. Never use a native select in the app.
- Two to four short options without notes: `Segmented`. In the composer: `ComposerMenu`.
