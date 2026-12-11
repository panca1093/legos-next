# ConfirmDialog

A small modal for an action that can't be undone: a title naming the thing, what will happen and what stays, then **Cancel** and the action.

- Props: `title`, `confirm` (the action label, e.g. "Delete session"), `onConfirm`, `onCancel`, children (the body).
- Focus starts on Cancel; Esc and a click on the scrim cancel. The action is an outlined `danger` button, never filled.
- The body says what is removed and what stays ("The branch and any pull request on GitHub stay"), and ends with "This can't be undone."
- Only for irreversible actions; reversible ones (Archive) act at once.
