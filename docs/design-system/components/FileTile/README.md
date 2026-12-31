# FileTile

A file as a named tile, or as the picture it holds: in a message, in the composer and on a task.

- Props: `name`, `size` (ready text, such as "3 KB"), `kind` (`file` | `image` | `folder`), `src` (picture source), `small`, `onOpen`, `onRemove`, `onBroken` (the picture could not be drawn), `children` (what it opens, such as a dialog).
- With `onOpen` the tile or picture is a button named “Preview <name>”; without it, plain text.
- `src` needs `onOpen`: a picture is always a button.
- `small` crops a picture to a square. A named tile looks the same.
- It renders a list item, so put it in a list.
- It only draws. Reading the file and showing what it holds belong to the app.
