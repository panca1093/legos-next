# DiffView

Unified diff of one file with line numbers, syntax tint and inline review notes.

- Props: `path`, `lines` of `{n, t: '+'|'-'|undefined, code | html, note: {agent, role, text}}`. `html` may only contain `tk-kw|tk-str|tk-fn|tk-cm` spans.
- Additions and removals also differ by the +/− sign column, not colour alone.
