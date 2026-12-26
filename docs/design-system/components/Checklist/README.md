# Checklist

The “done when” list of a goal: each check is pending, running, met or failed, with who verifies it.

- Props: `items` of `{text, state: pending|running|met|failed, by}`.
- Write checks as verifiable facts (“tests pass”, “returns 409”), never tasks (“write tests”).
- A goal is done only when every check is met.
