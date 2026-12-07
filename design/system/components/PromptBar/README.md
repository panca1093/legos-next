# PromptBar

The shell prompt shown in terminal panes, in the style of powerlevel10k: an OS cap, the directory and the git state, joined by arrow-shaped segments. It stands in for the user's own zsh theme in the prototype; the real terminal renders the user's actual prompt from a PTY.

- Props: `dir` (repo and path, shown bold), `branch`, `modified` (count; 0 or absent is clean), `prefix` (default `~/`).
- Clean tree uses `term-clean`, a modified one `term-dirty`. The colours are the same in both themes, like a real terminal, and each pair holds 4.5:1.
- Never reuse the segment shapes for navigation or status elsewhere in the app.
